use choscordb_sql_language::{
    Completion, CompletionCatalog, CompletionKind, ExecutionScope, FormatOptions, FormatStyle,
    HighlightKind, MongoStatement, MongoValue, Safety, SqlDialect, TemplateKind, apply_row_limit,
    bounded_completions, classify, completion_context, execution_range, format_sql, highlight,
    navigator_template, parameters, parse_mongo, reads_only, split_script, statement_plan,
    statement_ranges, toggle_line_comment,
};

const MONGO: SqlDialect = SqlDialect::MongoShell;
const PRETTY: FormatOptions = FormatOptions {
    indent: 2,
    uppercase_keywords: false,
};

fn statements(text: &str) -> Vec<&str> {
    statement_ranges(text, MONGO)
        .into_iter()
        .map(|range| &text[range])
        .collect()
}

#[test]
fn parses_the_command_path_and_shell_values() {
    let text = "db.getSiblingDB('shop').orders.items.find({_id: ObjectId(\"65f\"), n: -1, d: 1.5, \
                tags: [true, null, /a\\/b/i], \"x.y\": NumberLong('9')}, ).limit(5);";
    let MongoStatement::Command(command) = parse_mongo(text).unwrap() else {
        panic!("not a command");
    };
    assert_eq!(command.database.as_deref(), Some("shop"));
    assert_eq!(command.collection.as_deref(), Some("orders.items"));
    let names: Vec<_> = command.calls.iter().map(|call| &call.name).collect();
    assert_eq!(names, ["find", "limit"]);
    let MongoValue::Document(filter) = &command.calls[0].arguments[0].value else {
        panic!("not a document");
    };
    assert_eq!(filter[1], ("n".into(), MongoValue::Integer(-1)));
    assert_eq!(filter[2], ("d".into(), MongoValue::Double(1.5)));
    assert_eq!(
        filter[3].1,
        MongoValue::Array(vec![
            MongoValue::Bool(true),
            MongoValue::Null,
            MongoValue::Regex {
                pattern: "a/b".into(),
                options: "i".into()
            }
        ])
    );
    let MongoStatement::Command(command) =
        parse_mongo("db.getCollection('a-b').countDocuments()").unwrap()
    else {
        panic!("not a command");
    };
    assert_eq!(command.collection.as_deref(), Some("a-b"));
    assert_eq!(
        parse_mongo("use shop;"),
        Ok(MongoStatement::Use("shop".into()))
    );
    assert_eq!(
        parse_mongo("show dbs"),
        Ok(MongoStatement::Show("dbs".into()))
    );
}

#[test]
fn reports_the_position_of_a_syntax_error() {
    for (text, offset, message) in [
        (
            "db.a.find({a: x})",
            14,
            "Put quotes around x to use it as text.",
        ),
        ("SELECT 1", 0, "Start the statement with db, use or show."),
        ("db.a.find({a: 'x)", 14, "The text has no closing quote."),
        ("db.a", 4, "Write a method here, for example .find({})."),
        ("db.a.find(1) db", 13, "Write one statement at a time here."),
        ("db.a.find(/* x", 10, "The comment has no end."),
        ("db.a.find(/*/)", 10, "The comment has no end."),
    ] {
        let error = parse_mongo(text).unwrap_err();
        assert_eq!((error.offset, error.message.as_str()), (offset, message));
    }
    let deep = format!("db.a.find({})", "[".repeat(5_000));
    assert!(parse_mongo(&deep).is_err());
}

#[test]
fn splits_statements_at_semicolons_and_complete_lines() {
    let text = "// name: Users\ndb.users.find({ a: ';' }) // first\n  .sort({ a: 1 })\n// second\ndb.b.drop(); use x\nshow dbs;;";
    assert_eq!(
        statements(text),
        [
            "// name: Users\ndb.users.find({ a: ';' }) // first\n  .sort({ a: 1 })",
            "// second\ndb.b.drop();",
            "use x",
            "show dbs;",
        ]
    );
    assert_eq!(statements("  // only a comment\n"), Vec::<&str>::new());
    assert_eq!(statements("db.a.find({ a: 'x"), ["db.a.find({ a: 'x"]);
    let cursor = text.find("drop").unwrap();
    let range = execution_range(text, cursor, None, ExecutionScope::Current, MONGO).unwrap();
    assert_eq!(&text[range], "// second\ndb.b.drop();");
    let plan = statement_plan(text, 0..text.len(), MONGO).unwrap();
    assert_eq!(plan[0].label, "Users");
    assert_eq!(plan[1].label, "Query 2");
}

#[test]
fn a_script_keeps_the_open_statement_for_the_next_part() {
    let text = "db.a.drop()\ndb.b.find({";
    let chunk = split_script(text, MONGO, ";", false).unwrap();
    assert_eq!(chunk.statements, vec![0..11]);
    assert_eq!(chunk.consumed, 12);
    let chunk = split_script(text, MONGO, ";", true).unwrap();
    assert_eq!(chunk.statements.len(), 2);
    assert_eq!(chunk.consumed, text.len());
}

#[test]
fn confirms_statements_that_can_remove_data() {
    for text in [
        "db.users.drop()",
        "db.dropDatabase()",
        "db.users.deleteMany({})",
        "db.users.deleteMany()",
        "db.users.updateMany({}, { $set: { a: 1 } })",
        "db.users.aggregate([{ $match: {} }, { $out: 'copy' }])",
        "db.runCommand({ drop: 'users' })",
        "db.runCommand({ aggregate: 'a', pipeline: [{ $merge: 'b' }] })",
        "db.users.unknownMethod()",
        "db.users.find({}).drop()",
        "db.users.find({ a: 1 }); db.users.drop()",
        "nonsense",
    ] {
        assert_eq!(
            classify(text, MONGO),
            Safety::ConfirmationRequired,
            "{text}"
        );
        assert!(!reads_only(text, MONGO), "{text}");
    }
    for text in [
        "db.users.deleteOne({ _id: 1 })",
        "db.users.insertOne({ a: 1 })",
        "db.users.createIndex({ a: 1 })",
    ] {
        assert_eq!(classify(text, MONGO), Safety::Ordinary, "{text}");
        assert!(!reads_only(text, MONGO), "{text}");
    }
    for text in [
        "db.users.find({}).sort({ a: 1 }).limit(2)",
        "db.users.aggregate([{ $match: {} }])",
        "db.runCommand({ ping: 1 })",
        "show collections",
        "use shop\ndb.users.find()",
    ] {
        assert_eq!(classify(text, MONGO), Safety::Ordinary, "{text}");
        assert!(reads_only(text, MONGO), "{text}");
    }
    assert!(!reads_only("", MONGO));
}

#[test]
fn limits_find_and_aggregate_results() {
    for (text, limited) in [
        ("db.a.find({});", "db.a.find({}).limit(100);"),
        (
            "db.a.find().sort({ b: 1 })",
            "db.a.find().limit(100).sort({ b: 1 })",
        ),
        ("db.a.find().limit(5000)", "db.a.find().limit(100)"),
        ("db.a.find().limit(0)", "db.a.find().limit(100)"),
        (
            "db.a.aggregate([{ $match: {} }])",
            "db.a.aggregate([{ $match: {} }, { $limit: 100 }])",
        ),
        ("db.a.aggregate([])", "db.a.aggregate([ { $limit: 100 }])"),
        (
            "db.a.aggregate([{ $match: {} }, // all\n])",
            "db.a.aggregate([{ $match: {} }, { $limit: 100 } // all\n])",
        ),
    ] {
        let result = apply_row_limit(text, 100, MONGO);
        assert_eq!(result.sql, limited);
        assert_eq!(result.applied, Some(100));
        assert!(parse_mongo(limited).is_ok());
    }
    for text in [
        "db.a.find().limit(5)",
        "db.a.find().count()",
        "db.a.find().explain()",
        "db.a.countDocuments({})",
        "db.a.aggregate([{ $limit: 10 }])",
        "db.a.aggregate([{ $out: 'b' }])",
        "db.a.find(); db.b.find()",
    ] {
        let result = apply_row_limit(text, 100, MONGO);
        assert_eq!((result.sql.as_str(), result.applied), (text, None));
    }
    assert_eq!(apply_row_limit("db.a.find()", 0, MONGO).applied, None);
}

#[test]
fn formats_without_a_change_to_the_statement() {
    let source = "db.users.updateMany({active:true,age:{$gte:18}},{$set:{status:\"member\",updated:ISODate(\"2026-01-01T00:00:00Z\")}})\n.explain( ) // done";
    let pretty = format_sql(source, MONGO, PRETTY, FormatStyle::Pretty).unwrap();
    assert_eq!(
        pretty,
        "db.users.updateMany({ active: true, age: { $gte: 18 } }, {\n  $set: { status: \"member\", updated: ISODate(\"2026-01-01T00:00:00Z\") }\n})\n  .explain() // done"
    );
    assert_eq!(
        format_sql(&pretty, MONGO, PRETTY, FormatStyle::Pretty).unwrap(),
        pretty
    );
    let minified = format_sql(&pretty, MONGO, PRETTY, FormatStyle::Minify).unwrap();
    assert!(minified.starts_with("db.users.updateMany({active:true,age:{$gte:18}},{$set:"));
    let lines = "db.a.find()\ndb.b.find({ // keep\n a: -1 })";
    for style in [FormatStyle::Pretty, FormatStyle::Minify] {
        let formatted = format_sql(lines, MONGO, PRETTY, style).unwrap();
        assert_eq!(statements(&formatted).len(), 2, "{formatted}");
        assert!(
            parse_mongo(statements(&formatted)[1]).is_ok(),
            "{formatted}"
        );
    }
    assert!(format_sql("db.a.find('x", MONGO, PRETTY, FormatStyle::Pretty).is_err());
}

#[test]
fn highlights_comments_text_numbers_and_operators() {
    let text = "db.a.find({ $gt: 5, b: 'x' }) // c";
    let spans: Vec<_> = highlight(text, MONGO)
        .into_iter()
        .map(|span| (&text[span.range], span.kind))
        .collect();
    assert_eq!(
        spans,
        [
            ("db", HighlightKind::Keyword),
            ("find", HighlightKind::Keyword),
            ("$gt", HighlightKind::Keyword),
            ("5", HighlightKind::Number),
            ("'x'", HighlightKind::String),
            ("// c", HighlightKind::Comment),
        ]
    );
    let open = highlight("db.a.find('x", MONGO);
    assert_eq!(open.last().unwrap().range, 10..12);
}

#[test]
fn completes_methods_and_operators() {
    let text = "db.users.find({ $ma";
    let range = completion_context(text, text.len(), MONGO).unwrap();
    assert_eq!(&text[range], "$ma");
    let page = bounded_completions("$ma", &[], 10, MONGO).unwrap();
    let labels: Vec<_> = page.items.iter().map(|item| item.label.as_str()).collect();
    assert_eq!(labels, ["$match", "$max"]);
    assert_eq!(completion_context("db.a // x", 9, MONGO), None);
    assert_eq!(completion_context("db.a.find('x", 12, MONGO), None);
}

#[test]
fn the_catalog_offers_collections_and_no_sql_parameters() {
    let users = Completion {
        label: "users".into(),
        insert_text: "\"shop\".\"users\"".into(),
        kind: CompletionKind::Table,
    };
    let catalog = CompletionCatalog::new(vec![users], Vec::new(), Vec::new(), MONGO, false);
    let offered = |text: &str, requested| {
        let reply = catalog.complete(text, text.len(), requested).unwrap();
        let texts = reply.items.into_iter().map(|item| item.insert_text);
        (reply.shown, texts.collect::<Vec<_>>())
    };
    assert_eq!(offered("db.user", false), (true, vec!["users".to_owned()]));
    assert_eq!(offered("db.u", false), (false, Vec::new()));
    assert_eq!(
        parameters("db.a.find({ at :ISODate('2026-01-01') })", MONGO),
        []
    );
}

#[test]
fn comments_and_templates_use_the_shell_syntax() {
    let edit = toggle_line_comment("db.a.find()", 0..0, MONGO).unwrap();
    assert_eq!(edit.text, "// db.a.find()");
    let edit = toggle_line_comment(&edit.text, 0..0, MONGO).unwrap();
    assert_eq!(edit.text, "db.a.find()");
    let template = |kind, columns: &[&str]| {
        navigator_template(kind, "\"shop\".\"a\"\"b\"", columns, true, MONGO).unwrap()
    };
    assert_eq!(
        template(TemplateKind::Select, &[]),
        "db.getSiblingDB(\"shop\").getCollection(\"a\\\"b\").find({});"
    );
    assert_eq!(
        template(TemplateKind::Insert, &["name", "x-y"]),
        "// Replace each null with a value before running.\ndb.getSiblingDB(\"shop\").getCollection(\"a\\\"b\").insertOne({ name: null, \"x-y\": null });"
    );
    assert!(
        template(TemplateKind::Update, &["_id", "name"])
            .ends_with(".updateOne({ _id: /* value */ }, { $set: { name: null } });")
    );
    assert_eq!(
        classify(&template(TemplateKind::Delete, &[]), MONGO),
        Safety::ConfirmationRequired
    );
}
