use choscordb_driver_api::*;
use choscordb_sql_language::*;

const MONGO: NosqlEngine = NosqlEngine::MongoDb;

fn column(name: &str, kind: &str) -> GridEditColumn {
    GridEditColumn {
        name: name.into(),
        result_name: name.into(),
        database_type: kind.into(),
        key: name == "_id",
        generated: kind == "mixed",
        enum_source_column: String::new(),
        enum_choices: Vec::new(),
    }
}

fn request(columns: &[(&str, &str)], original: Vec<Value>) -> GridEditRequest<NosqlEngine> {
    let columns: Vec<_> = columns
        .iter()
        .map(|(name, kind)| column(name, kind))
        .collect();
    GridEditRequest {
        driver: MONGO,
        qualified_name: "\"shop\".\"a.b\"".into(),
        parameter_style: String::new(),
        reason: String::new(),
        object_read_only: false,
        rows: vec![GridEditRow {
            current: original.clone(),
            touched: vec![false; columns.len()],
            expressions: Vec::new(),
            original,
            inserted: false,
            deleted: false,
        }],
        columns,
    }
}

fn sample() -> GridEditRequest<NosqlEngine> {
    request(
        &[
            ("_id", "objectId"),
            ("n", "long"),
            ("o", "object"),
            ("at", "date"),
            ("x", "mixed"),
        ],
        vec![
            Value::Text("65f0c0a0b1c2d3e4f5061728".into()),
            Value::Integer(1),
            Value::Json("{\"a\":{\"$numberLong\":\"2\"}}".into()),
            Value::Null,
            Value::Text("y".into()),
        ],
    )
}

fn plan(request: &GridEditRequest<NosqlEngine>) -> std::result::Result<String, GridEditError> {
    plan_nosql_edits(request).map(|plan| {
        assert_eq!(plan.statements.len(), 1);
        let statement = &plan.statements[0].statement;
        assert_eq!(statement.expected_rows, Some(1));
        assert!(statement.params.is_empty());
        assert!(parse_mongo(&statement.sql).is_ok(), "{}", statement.sql);
        statement.sql.clone()
    })
}

const FILTER: &str = "{ _id: ObjectId(\"65f0c0a0b1c2d3e4f5061728\"), n: NumberLong(\"1\"), o: { a: NumberLong(\"2\") }, at: null }";

#[test]
fn an_update_keeps_types_and_checks_the_original_document() {
    let mut request = sample();
    let row = &mut request.rows[0];
    row.touched = vec![false, true, true, true, false];
    row.current[1] = Value::Integer(5);
    row.current[2] = Value::Null;
    row.expressions = vec![None, None, Some(GridCellExpression::Default), None, None];
    row.current[3] = Value::Timestamp("2024-01-31 15:30:00".into());
    assert_eq!(
        plan(&request).unwrap(),
        format!(
            "db.getSiblingDB(\"shop\").getCollection(\"a.b\").updateOne({FILTER}, {{ $set: {{ n: NumberLong(\"5\"), at: ISODate(\"2024-01-31 15:30:00\") }}, $unset: {{ o: \"\" }} }})"
        )
    );
}

#[test]
fn an_insert_writes_only_the_touched_fields_and_a_delete_checks_the_document() {
    let mut request = sample();
    request.rows[0].deleted = true;
    assert_eq!(
        plan(&request).unwrap(),
        format!("db.getSiblingDB(\"shop\").getCollection(\"a.b\").deleteOne({FILTER})")
    );
    let row = &mut request.rows[0];
    (row.deleted, row.inserted) = (false, true);
    row.touched[1] = true;
    assert!(
        plan(&request)
            .unwrap()
            .ends_with(".insertOne({ n: NumberLong(\"1\") })")
    );
    request.rows[0].touched[1] = false;
    assert!(plan(&request).unwrap().ends_with(".insertOne({})"));
}

#[test]
fn unsafe_edits_are_refused() {
    let mut mixed = sample();
    mixed.rows[0].touched[4] = true;
    assert_eq!(plan(&mixed), Err(GridEditError::ColumnNotEditable));
    let mut key = sample();
    key.rows[0].touched[0] = true;
    assert_eq!(plan(&key), Err(GridEditError::ColumnNotEditable));
    assert_eq!(plan(&sample()), Err(GridEditError::NoStatements));
    let mut path = request(
        &[("_id", "int"), ("a.b", "int")],
        vec![Value::Integer(1), Value::Integer(1)],
    );
    path.rows[0].touched[1] = true;
    assert_eq!(plan(&path), Err(GridEditError::ColumnNotEditable));
    path.rows[0].touched[1] = false;
    path.rows[0].deleted = true;
    assert!(plan(&path).unwrap().ends_with("deleteOne({ _id: 1 })"));
    let mut unkeyed = request(&[("n", "int")], vec![Value::Integer(1)]);
    unkeyed.rows[0].deleted = true;
    assert_eq!(plan(&unkeyed), Err(GridEditError::UnsupportedTarget));
    let mut view = sample();
    view.reason = "A view cannot be edited.".into();
    assert_eq!(
        nosql_editability(&view).reason.as_deref(),
        Some("A view cannot be edited.")
    );
}

#[test]
fn typed_text_is_checked_before_it_is_staged() {
    let parse = |kind, text| parse_nosql_value(MONGO, kind, text);
    assert_eq!(parse("int", " 7 "), Ok(Value::Integer(7)));
    assert_eq!(parse("double", "2"), Ok(Value::Real(2.0)));
    assert_eq!(parse("object", "{}"), Ok(Value::Json("{}".into())));
    assert_eq!(parse("string", " x"), Ok(Value::Text(" x".into())));
    for (kind, text) in [
        ("int", "3000000000"),
        ("long", "1.5"),
        ("objectId", "12"),
        ("uuid", "x"),
        ("date", "tomorrow"),
        ("object", "[]"),
        ("array", "[1,"),
        ("bool", "maybe"),
    ] {
        assert!(parse(kind, text).is_err(), "{kind} {text}");
    }
    assert_eq!(
        nosql_temporal_kind(MONGO, "date"),
        Some(GridTemporalKind::Timestamp)
    );
    let set = |kind, database_type| nosql_set_value(kind, MONGO, database_type, false, None);
    assert_eq!(
        set(SetValueKind::Empty, "string"),
        Ok(SetValueOutcome::Text(String::new()))
    );
    assert!(set(SetValueKind::Empty, "int").is_err());
    assert_eq!(
        set(SetValueKind::Now, "date"),
        Ok(SetValueOutcome::Expression(
            GridCellExpression::CurrentTimestamp
        ))
    );
    assert!(set(SetValueKind::Now, "string").is_err());
}

#[test]
fn a_value_that_the_grid_holds_as_text_is_written_with_the_type_of_its_column() {
    let cases = [
        (NosqlEngine::MongoDb, "object", "{\"a\":1}"),
        (NosqlEngine::Cassandra, "set<text>", "[\"a\", \"b\"]"),
        (NosqlEngine::Elasticsearch, "array", "[\"a\",1]"),
        (NosqlEngine::DynamoDb, "string set", "[\"a\",\"b\"]"),
        (NosqlEngine::DynamoDb, "map", "{\"a\":[1,null]}"),
    ];
    for (engine, kind, text) in cases {
        let planned = |held: Value| {
            let key = Value::Text("65f0c0a0b1c2d3e4f5061728".into());
            let mut request = request(&[("_id", "string"), ("v", kind)], vec![key, held.clone()]);
            request.driver = engine;
            request.rows[0].touched[1] = true;
            request.rows[0].expressions = vec![None; 2];
            let plan = plan_nosql_edits(&request).unwrap();
            plan.statements[0].statement.sql.clone()
        };
        let typed = planned(Value::Json(text.into()));
        assert_eq!(planned(Value::Text(text.into())), typed, "{engine:?}");
    }
}
