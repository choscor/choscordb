use choscordb_driver_api::*;
use choscordb_driver_mongodb::MongoDbDriver;
use std::time::{Duration, Instant};
#[path = "../../nosql/tests/support/live.rs"]
mod server;
use server::{BUDGET, Fixture, drain, failure, ok, text};

fn fixture() -> Fixture {
    server::fixture(NosqlEngine::MongoDb, "CHOSCORDB_TEST_MONGODB")
}

async fn connect() -> Box<dyn Connection> {
    MongoDbDriver::default()
        .connect(fixture().options())
        .await
        .unwrap()
}

const SLOW: &str = "[{ $match: { $expr: { $function: { body: \"function() { sleep(20000); return true }\", args: [], lang: \"js\" } } } }]";

struct Database(String);

async fn database(connection: &mut dyn Connection, name: &str) -> Database {
    let name = server::unique(&format!("choscordb_{name}"));
    ok(connection, &format!("use {name}")).await;
    Database(name)
}

impl Database {
    fn id(&self, kind: &str, name: &str) -> ObjectId {
        ObjectId(format!("mongodb:{kind}:{}:{name}", self.0))
    }
    async fn drop(self, connection: &mut dyn Connection) {
        ok(connection, "db.dropDatabase()").await;
        connection.close().await.unwrap();
    }
}

fn names(objects: &[SchemaObject]) -> Vec<&str> {
    objects.iter().map(|object| object.name.as_str()).collect()
}

fn property<'a>(object: &'a SchemaObject, name: &str) -> Option<&'a str> {
    object
        .properties
        .iter()
        .find(|property| property.name == name)
        .map(|property| property.value.as_str())
}

async fn browse(connection: &mut dyn Connection, object: &ObjectId) -> (Vec<String>, Vec<Row>) {
    let mut cursor = connection
        .open_object(object, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap();
    let rows = drain(&mut *cursor).await.unwrap();
    let columns = cursor
        .columns()
        .iter()
        .map(|column| column.name.clone())
        .collect();
    cursor.close().await.unwrap();
    (columns, rows)
}

fn edits(statements: &[&str]) -> EditStream {
    EditStream::from(EditBatch {
        statements: statements
            .iter()
            .map(|sql| EditStatement {
                sql: (*sql).into(),
                params: Vec::new(),
                expected_rows: Some(1),
            })
            .collect(),
    })
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn values_keep_their_types() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "values").await;
    ok(
        &mut *connection,
        "db.a.insertOne({ _id: ObjectId('65f0c0a0b1c2d3e4f5061728'), i: 1, l: NumberLong('9007199254740993'), d: 1.25, m: NumberDecimal('12.340'), s: 'x\\ty', b: true, n: null, at: ISODate('2024-02-29T01:02:03.004Z'), u: UUID('61f0c404-5cb3-11e7-907b-a6006ad3dba0'), raw: BinData(0, '/wA='), o: { z: 1, a: [NumberLong(2)] }, r: /a.b/i })",
    )
    .await;
    let found = ok(&mut *connection, "db.a.find({ l: { $gt: 5 } })").await;
    let kinds: Vec<_> = found
        .columns
        .iter()
        .map(|(_, kind)| kind.as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "objectId", "int", "long", "double", "decimal", "string", "bool", "null", "date",
            "uuid", "binData", "object", "regex"
        ]
    );
    let row = &found.rows[0];
    assert!(row[0] == text("65f0c0a0b1c2d3e4f5061728"));
    assert!(row[2] == Value::Integer(9_007_199_254_740_993));
    assert!(row[4] == Value::Decimal("12.340".into()));
    assert!(row[8] == Value::Timestamp("2024-02-29T01:02:03.004Z".into()));
    assert!(row[9] == Value::Uuid("61f0c404-5cb3-11e7-907b-a6006ad3dba0".into()));
    assert!(row[10] == Value::Binary(vec![255, 0]));
    assert!(row[11] == Value::Json("{\"z\":1,\"a\":[{\"$numberLong\":\"2\"}]}".into()));
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn scripts_share_one_session_and_report_changes() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "script").await;
    let mut cursor = connection
        .execute_bounded(
            "db.t.insertMany([{ a: 1 }, { a: 2 }, { a: 3 }]); db.t.updateMany({}, { $set: { a: 3 } }); db.t.countDocuments({ a: 3 }); db.t.distinct('a')\nshow collections",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let mut sets = Vec::new();
    loop {
        let rows = drain(&mut *cursor).await.unwrap();
        sets.push((rows, cursor.summary()));
        if !cursor.next_result_set().await.unwrap() {
            break;
        }
    }
    assert_eq!(sets.len(), 5);
    assert_eq!(sets[0].1.affected_rows, Some(3));
    assert_eq!(sets[1].1.affected_rows, Some(2));
    assert_eq!(
        sets[1].1.warnings,
        ["3 documents matched the filter and 2 changed."]
    );
    assert!(sets[2].0 == vec![vec![Value::Integer(3)]]);
    assert!(sets[3].0 == vec![vec![Value::Integer(3)]]);
    assert!(sets[4].0[0][0] == text("t"));
    let list = connection.list_databases().await.unwrap();
    assert_eq!(list.current, database.0);
    assert_eq!(list.choices.last().unwrap().target, "local");
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn a_plan_names_the_index_and_changes_nothing() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "plans").await;
    ok(&mut *connection, "db.t.insertOne({ _id: 1, a: 1 })").await;
    ok(&mut *connection, "db.t.createIndex({ a: 1 })").await;
    for (statement, stage) in [
        ("db.t.find({ a: 1 }).sort({ b: 1 })", "IXSCAN"),
        ("db.t.deleteMany({ a: 1 })", "IXSCAN"),
        (
            "db.t.aggregate([{ $match: { a: { $gt: 0 } } }, { $facet: { n: [{ $group: { _id: '$b' } }] } }])",
            "IXSCAN",
        ),
        ("db.t.countDocuments({ b: 1 })", "COLLSCAN"),
    ] {
        let rows = connection.explain_plan_rows(statement).await.unwrap();
        let found = rows.unwrap().iter().any(|row| {
            row[1] == text(stage) && matches!(&row[2], Value::Text(name) if name.starts_with('t'))
        });
        assert!(found, "{statement}");
    }
    for refused in ["show databases", "db.t.find({}).explain()"] {
        let error = connection.explain_plan_rows(refused).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{refused}");
    }
    let left = ok(&mut *connection, "db.t.countDocuments({})").await;
    assert_eq!(left.rows, [[Value::Integer(1)]]);
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn every_shell_method_reaches_the_server() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "methods").await;
    for statement in [
        "db.createCollection('c', { capped: true, size: 4096 })",
        "db.t.insertOne({ _id: 1, a: 1, tags: ['x'] })",
        "db.t.createIndex({ a: 1 }, { unique: true })",
        "db.t.getIndexes()",
        "db.t.find({ a: 1 }).sort({ a: -1 }).limit(5).skip(0).hint({ a: 1 }).toArray()",
        "db.t.find({}).explain()",
        "db.t.aggregate([{ $group: { _id: '$a', n: { $sum: 1 } } }]).toArray()",
        "db.t.findOne({ _id: 1 })",
        "db.t.estimatedDocumentCount()",
        "db.t.replaceOne({ _id: 1 }, { a: 2 })",
        "db.t.findOneAndUpdate({ _id: 1 }, { $inc: { a: 1 } }, { returnDocument: 'after' })",
        "db.t.findOneAndDelete({ _id: 99 })",
        "db.t.stats()",
        "db.t.dropIndex('a_1')",
        "db.t.dropIndexes()",
        "db.createView('v', 't', [{ $match: {} }])",
        "db.getCollectionNames()",
        "db.getCollectionInfos()",
        "db.t.deleteOne({ _id: 1 })",
        "db.t.renameCollection('t2')",
        "db.v.drop()",
        "db.stats()",
        "db.version()",
        "db.runCommand({ ping: 1 })",
        "db.adminCommand('ping')",
        "show dbs",
        "show users",
        "show roles",
        "show profile",
    ] {
        ok(&mut *connection, statement).await;
    }
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn failures_name_their_cause_and_keep_the_session() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "failures").await;
    let error = failure(&mut *connection, "db.t.find({ a: { $nope: 1 } })").await;
    assert_eq!(error.kind, ErrorKind::Query);
    assert!(error.message.contains("$nope"), "{}", error.message);
    assert_eq!(error.vendor_code.as_deref(), Some("2"));
    let error = failure(&mut *connection, "db.t.find({\n a: })").await;
    assert!(
        error.message.starts_with("Line 2, column 5:"),
        "{}",
        error.message
    );
    ok(&mut *connection, "db.t.insertOne({ _id: 1 })").await;
    let error = failure(&mut *connection, "db.t.insertOne({ _id: 1 })").await;
    assert_eq!(error.vendor_code.as_deref(), Some("11000"));
    let error = failure(
        &mut *connection,
        &format!(
            "db.t.aggregate({}, {{ maxTimeMS: 100 }})",
            SLOW.replace("20000", "1000")
        ),
    )
    .await;
    assert_eq!(error.kind, ErrorKind::Timeout, "{}", error.message);
    assert_eq!(ok(&mut *connection, "db.t.find({})").await.rows.len(), 1);
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn the_tree_shows_collections_views_fields_and_indexes() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "tree").await;
    ok(
        &mut *connection,
        "db['b.c:d'].insertMany([{ _id: 1, a: 1 }, { _id: 2, a: 'x', o: { p: 1 } }]); db['b.c:d'].createIndex({ a: 1, 'o.p': -1 }, { unique: true, sparse: true }); db.createView('v', 'b.c:d', [{ $match: { a: 1 } }]); db.createCollection('times', { timeseries: { timeField: 't' } })",
    )
    .await;
    let root = ObjectId(format!("mongodb:schema:{}", database.0));
    let groups = connection.load_metadata(Some(root)).await.unwrap();
    assert_eq!(names(&groups), ["Collections", "Views"]);
    let collections = connection
        .load_metadata(Some(groups[0].id.clone()))
        .await
        .unwrap();
    assert_eq!(names(&collections), ["b.c:d", "times"]);
    assert_eq!(property(&collections[1], "Type"), Some("Time series"));
    let views = connection
        .load_metadata(Some(groups[1].id.clone()))
        .await
        .unwrap();
    assert_eq!(names(&views), ["v"]);
    assert_eq!(property(&views[0], "Source"), Some("b.c:d"));
    let children = connection
        .load_metadata(Some(collections[0].id.clone()))
        .await
        .unwrap();
    assert_eq!(names(&children), ["_id", "a", "o", "_id_", "a_1_o.p_-1"]);
    assert_eq!(property(&children[2], "Found in"), Some("1 of 2 documents"));
    assert_eq!(property(&children[4], "Unique"), Some("Yes"));
    let ddl = connection.object_ddl(&collections[0].id).await.unwrap();
    assert!(ddl.contains("createIndex"), "{ddl}");
    let ddl_view = connection.object_ddl(&views[0].id).await.unwrap();
    assert!(ddl_view.contains("createView"), "{ddl_view}");
    let other = server::unique("choscordb_copy");
    for text in [&ddl, &ddl_view] {
        ok(&mut *connection, &text.replace(&database.0, &other)).await;
    }
    ok(
        &mut *connection,
        &format!("db.getSiblingDB('{other}').dropDatabase()"),
    )
    .await;
    let gone = connection
        .load_metadata(Some(database.id("table", "gone")))
        .await
        .unwrap_err();
    assert_eq!(gone.kind, ErrorKind::StaleHandle);
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn browsing_reads_each_document_once() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "browse").await;
    let documents: Vec<_> = (0..1500)
        .map(|index| match index % 3 {
            0 => format!("{{ _id: {index}, v: {index} }}"),
            1 => format!("{{ _id: 'k{index:05}', v: {index} }}"),
            _ => format!("{{ v: {index}, wide: '{}' }}", "w".repeat(500)),
        })
        .collect();
    ok(
        &mut *connection,
        &format!(
            "db.t.insertMany([{}]); db.createView('v', 't', []); db.createCollection('empty')",
            documents.join(", ")
        ),
    )
    .await;
    for (kind, name) in [("table", "t"), ("view", "v")] {
        let (columns, rows) = browse(&mut *connection, &database.id(kind, name)).await;
        assert_eq!(columns[..2], ["_id", "v"]);
        let mut seen: Vec<_> = rows
            .iter()
            .map(|row| match row[1] {
                Value::Integer(value) => value,
                _ => panic!("v must be a number"),
            })
            .collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..1500).collect::<Vec<_>>());
    }
    let (columns, rows) = browse(&mut *connection, &database.id("table", "empty")).await;
    assert_eq!((columns.len(), rows.len()), (1, 0));
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn paging_continues_after_the_last_document_is_deleted() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "deleted").await;
    let documents: Vec<_> = (0..250)
        .map(|index| format!("{{ _id: {index} }}"))
        .collect();
    ok(
        &mut *connection,
        &format!("db.t.insertMany([{}])", documents.join(", ")),
    )
    .await;
    let mut cursor = connection
        .open_object(
            &database.id("table", "t"),
            &ObjectDataTime::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let size = PageSize::new(100).unwrap();
    let first = cursor.fetch_page_bounded(size, BUDGET).await.unwrap();
    assert!(first.rows.last().unwrap()[0] == Value::Integer(99));
    ok(&mut *connection, "db.t.deleteOne({ _id: 99 })").await;
    let second = cursor.fetch_page_bounded(size, BUDGET).await.unwrap();
    assert!(second.rows[0][0] == Value::Integer(100));
    cursor.close().await.unwrap();
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn edits_change_one_document_or_stop() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "edit").await;
    ok(
        &mut *connection,
        "db.t.insertMany([{ _id: 1, a: 1 }, { _id: 2, a: 'x' }])",
    )
    .await;
    let target = connection
        .inspect_edit_target(&database.id("table", "t"))
        .await
        .unwrap();
    assert_eq!(target.key_columns, ["_id"]);
    assert!(target.columns[1].generated);
    let collection = format!("db.getSiblingDB(\"{}\").t", database.0);
    let applied = connection
        .apply_edit_stream(edits(&[
            &format!("{collection}.updateOne({{ _id: 1, a: 1 }}, {{ $set: {{ a: 1 }} }})"),
            &format!("{collection}.insertOne({{ _id: 3 }})"),
            &format!("{collection}.deleteOne({{ _id: 2 }})"),
        ]))
        .await
        .unwrap();
    assert_eq!(applied.affected_rows, [1, 1, 1]);
    let error = connection
        .apply_edit_stream(edits(&[
            &format!("{collection}.updateOne({{ _id: 1 }}, {{ $set: {{ a: 5 }} }})"),
            &format!("{collection}.updateOne({{ _id: 1, a: 1 }}, {{ $set: {{ a: 2 }} }})"),
        ]))
        .await
        .unwrap_err();
    assert_eq!(error.saved_statements, 1);
    assert!(
        error.message.contains("so the first change is saved."),
        "{}",
        error.message
    );
    let query = connection
        .inspect_edit_query("db.t.find({ _id: 1 })", vec!["_id".into(), "a".into()])
        .await
        .unwrap();
    assert!(query.reason.is_empty(), "{}", query.reason);
    for text in ["db.t.find({}, { a: 1 })", "db.t.aggregate([])", "show dbs"] {
        let query = connection
            .inspect_edit_query(text, vec!["_id".into(), "a".into()])
            .await
            .unwrap();
        assert!(!query.reason.is_empty(), "{text}");
    }
    database.drop(&mut *connection).await;
}

async fn sleeping(connection: &mut dyn Connection, database: &Database) -> usize {
    let found = ok(
        connection,
        &format!(
            "db.getSiblingDB('admin').aggregate([{{ $currentOp: {{}} }}, {{ $match: {{ 'command.$db': '{}' }} }}])",
            database.0
        ),
    )
    .await;
    found.rows.len()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires a disposable MongoDB server"]
async fn cancel_and_timeout_stop_the_server_and_keep_the_session() {
    let mut connection = connect().await;
    let mut watcher = connect().await;
    let database = database(&mut *connection, "cancel").await;
    ok(&mut *connection, "db.t.insertOne({ _id: 1 })").await;
    for by_timeout in [false, true] {
        let stale = connection.cancellation_handle();
        let started = Instant::now();
        let options = QueryOptions {
            timeout: by_timeout.then(|| Duration::from_millis(500)),
            ..Default::default()
        };
        let slow = format!("db.t.aggregate({SLOW})");
        let run = async {
            match connection.execute_bounded(&slow, options, BUDGET).await {
                Ok(mut cursor) => drain(&mut *cursor).await.unwrap_err(),
                Err(error) => error,
            }
        };
        let cancel = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(sleeping(&mut *watcher, &database).await, 1);
            if !by_timeout {
                stale.cancel().await.unwrap();
            }
        };
        let (error, ()) = tokio::join!(run, cancel);
        let expected = if by_timeout {
            ErrorKind::Timeout
        } else {
            ErrorKind::Cancelled
        };
        assert_eq!(error.kind, expected, "{}", error.message);
        assert_eq!(ok(&mut *connection, "db.t.find({})").await.rows.len(), 1);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(sleeping(&mut *watcher, &database).await, 0);
    }
    watcher.close().await.unwrap();
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn a_large_result_streams_within_the_budget() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "large").await;
    ok(
        &mut *connection,
        "db.n.insertOne({ _id: 1 }); db.n.aggregate([{ $project: { i: { $range: [0, 50000] } } }, { $unwind: '$i' }, { $project: { _id: '$i', pad: { $literal: 'some text to fill the page' } } }, { $out: 't' }])",
    )
    .await;
    let found = ok(&mut *connection, "db.t.find({}).batchSize(5000)").await;
    assert_eq!(found.rows.len(), 50_000);
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn sign_in_failures_are_clear() {
    let mut wrong = fixture();
    wrong.password = "wrong".into();
    let error = MongoDbDriver::default()
        .connect(wrong.options())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Authentication, "{}", error.message);
    let mut anonymous = fixture();
    (anonymous.user, anonymous.password) = (String::new(), String::new());
    let error = MongoDbDriver::default()
        .connect(anonymous.options())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Authentication, "{}", error.message);
    let mut encrypted = fixture();
    encrypted.tls = TlsMode::Require;
    let error = MongoDbDriver::default().connect(encrypted.options()).await;
    assert!(error.is_err());
}

#[tokio::test]
#[ignore = "requires a disposable MongoDB server"]
async fn a_user_of_one_database_can_sign_in() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "users").await;
    for mechanism in ["SCRAM-SHA-1", "SCRAM-SHA-256"] {
        ok(
            &mut *connection,
            &format!(
                "db.runCommand({{ createUser: 'local-{mechanism}', pwd: 'pass,=word', roles: ['readWrite'], mechanisms: ['{mechanism}'] }})"
            ),
        )
        .await;
        let mut local = fixture();
        local.user = format!("local-{mechanism}");
        local.password = "pass,=word".into();
        local.database = database.0.clone();
        let mut own = MongoDbDriver::default()
            .connect(local.options())
            .await
            .unwrap();
        ok(&mut *own, "db.t.insertOne({ a: 1 })").await;
        own.close().await.unwrap();
        ok(
            &mut *connection,
            &format!("db.runCommand({{ dropUser: 'local-{mechanism}' }})"),
        )
        .await;
    }
    database.drop(&mut *connection).await;
}
