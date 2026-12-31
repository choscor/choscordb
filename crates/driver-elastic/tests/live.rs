use choscordb_driver_api::*;
use choscordb_driver_elastic::ElasticDriver;
use choscordb_sql_language::{NosqlAction, nosql_action, parse_nosql_value};
use std::time::{Duration, Instant};
#[path = "../../nosql/tests/support/live.rs"]
mod server;
use server::{BUDGET, drain, failure, grid, ok, save, text, unchanged};

const VARIABLE: &str = "CHOSCORDB_TEST_ELASTICSEARCH";
const ENGINE: NosqlEngine = NosqlEngine::Elasticsearch;

struct Target {
    connection: Box<dyn Connection>,
    cluster: String,
    index: String,
}

impl Target {
    async fn open(prefix: &str) -> Self {
        let fixture = server::fixture(ENGINE, VARIABLE);
        let mut connection = ElasticDriver::default()
            .connect(fixture.options())
            .await
            .unwrap_or_else(|error| panic!("{}", error.message));
        let cluster = connection.load_metadata(None).await.unwrap()[0]
            .name
            .clone();
        Self {
            connection,
            cluster,
            index: server::unique(prefix),
        }
    }
    fn id(&self) -> ObjectId {
        ObjectId(format!(
            "elasticsearch:index:{}:{}",
            self.cluster, self.index
        ))
    }
    async fn put(&mut self, id: &str, body: &str) {
        let statement = format!("PUT /{}/_doc/{id}?refresh=true\n{body}", self.index);
        ok(&mut *self.connection, &statement).await;
    }
    async fn browse(&mut self) -> (Vec<String>, Vec<Row>) {
        let id = self.id();
        let mut cursor = self
            .connection
            .open_object(&id, &ObjectDataTime::default(), BUDGET)
            .await
            .unwrap_or_else(|error| panic!("{}", error.message));
        let names = cursor.columns().iter().map(|c| c.name.clone()).collect();
        (names, drain(&mut *cursor).await.unwrap())
    }
    async fn end(mut self) {
        let statement = format!("DELETE /{}", self.index);
        ok(&mut *self.connection, &statement).await;
    }
}

async fn change(target: &mut Target, row: GridEditRow) -> Result<Vec<u64>> {
    let id = target.id();
    let edits = target.connection.inspect_edit_target(&id).await?;
    let request = grid(ENGINE, &edits, row);
    save(&mut *target.connection, &request)
        .await
        .map(|done| done.affected_rows)
}

#[tokio::test]
#[ignore = "requires a disposable Elasticsearch server"]
async fn documents_are_shown_edited_and_a_stale_edit_is_refused() {
    let mut target = Target::open("cdb_edits").await;
    target
        .put(
            "a%20b%2F1",
            r#"{"name":"An","n":3,"price":2.5,"ok":true,"tags":["x"],"o":{"deep":1.0}}"#,
        )
        .await;
    let (names, rows) = target.browse().await;
    assert_eq!(names, ["_id", "name", "n", "price", "ok", "tags", "o"]);
    assert_eq!(rows[0][..3], [text("a b/1"), text("An"), Value::Integer(3)]);
    let mut edit = unchanged(&rows[0]);
    edit.current[1] = text("It's \"new\"");
    edit.touched[1] = true;
    edit.current[5] = parse_nosql_value(ENGINE, "array", "[\"y\", null]").unwrap();
    edit.touched[5] = true;
    edit.current[4] = Value::Null;
    edit.touched[4] = true;
    edit.expressions[4] = Some(GridCellExpression::Default);
    let shown = target.id();
    let edits = target.connection.inspect_edit_target(&shown).await.unwrap();
    let request = grid(ENGINE, &edits, edit);
    let saved = save(&mut *target.connection, &request).await.unwrap();
    assert_eq!(saved.affected_rows, [1]);
    let refused = save(&mut *target.connection, &request).await.unwrap_err();
    assert!(!refused.message.is_empty());
    let (names, rows) = target.browse().await;
    assert!(!names.contains(&"ok".to_owned()));
    assert_eq!(rows[0][1], text("It's \"new\""));
    let mut added = unchanged(&vec![Value::Null; rows[0].len()]);
    added.inserted = true;
    added.current[1] = text("Binh");
    added.touched[1] = true;
    assert_eq!(change(&mut target, added.clone()).await.unwrap(), [1]);
    added.current[0] = text("a b/1");
    added.touched[0] = true;
    assert!(change(&mut target, added).await.is_err());
    let mut delete = unchanged(&rows[0]);
    delete.deleted = true;
    assert_eq!(change(&mut target, delete).await.unwrap(), [1]);
    assert_eq!(target.browse().await.1.len(), 1);
    target.end().await;
}

#[tokio::test]
#[ignore = "requires a disposable Elasticsearch server"]
async fn every_document_is_read_one_time_by_pages_and_by_scroll() {
    let mut target = Target::open("cdb_pages").await;
    let body = "x".repeat(200);
    let lines: String = (0..3000)
        .map(|n| format!("{{\"index\":{{\"_id\":\"{n}\"}}}}\n{{\"n\":{n},\"body\":\"{body}\"}}\n"))
        .collect();
    let index = target.index.clone();
    let written = ok(
        &mut *target.connection,
        &format!("POST /{index}/_bulk?refresh=true\n{lines}"),
    )
    .await;
    assert_eq!(written.summary.affected_rows, Some(3000));
    let read = nosql_action(
        ENGINE,
        NosqlAction::Read { limit: None },
        false,
        &[target.cluster.clone(), index],
    )
    .unwrap();
    let scrolled = ok(&mut *target.connection, &read).await.rows;
    let browsed = target.browse().await.1;
    for rows in [scrolled, browsed] {
        let mut found: Vec<_> = rows
            .iter()
            .map(|row| match row[1] {
                Value::Integer(n) => n,
                ref other => panic!("{other:?}"),
            })
            .collect();
        found.sort_unstable();
        assert_eq!(found, (0..3000).collect::<Vec<_>>());
    }
    target.end().await;
}

#[tokio::test]
#[ignore = "requires a disposable Elasticsearch server"]
async fn answers_of_each_kind_become_tables() {
    let mut target = Target::open("cdb_answers").await;
    for (id, city, total) in [(1, "Hue", 2), (2, "Hue", 5), (3, "Da Nang", 7)] {
        target
            .put(
                &id.to_string(),
                &format!(r#"{{"city":"{city}","total":{total}}}"#),
            )
            .await;
    }
    let index = target.index.clone();
    let connection = &mut *target.connection;
    let found = ok(connection, &format!("GET {index}/_search\n{{\"size\":0,\"aggs\":{{\"cities\":{{\"terms\":{{\"field\":\"city.keyword\"}},\"aggs\":{{\"sum\":{{\"sum\":{{\"field\":\"total\"}}}}}}}}}}}}")).await;
    assert_eq!(
        found.rows[0],
        [text("Hue"), Value::Integer(2), Value::Real(7.0)]
    );
    let sql = ok(connection, &format!("POST /_sql?format=json\n{{\"query\":\"SELECT city, total FROM \\\"{index}\\\" WHERE total > 4 ORDER BY total\"}}")).await;
    assert_eq!(sql.columns[0], ("city".into(), "text".into()));
    assert_eq!(sql.rows.len(), 2);
    let cat = ok(connection, &format!("GET /_cat/indices/{index}")).await;
    assert_eq!(cat.rows.len(), 1);
    let count = ok(connection, &format!("GET /{index}/_count")).await;
    assert_eq!(count.rows[0][0], Value::Integer(3));
    let missing = failure(connection, "GET /no-such-index/_search").await;
    assert!(
        missing.message.contains("no such index"),
        "{}",
        missing.message
    );
    let wrong = failure(
        connection,
        &format!("GET /{index}/_search\n{{\"query\":{{\"nope\":{{}}}}}}"),
    )
    .await;
    assert!(wrong.message.contains("nope"), "{}", wrong.message);
    let broken = failure(
        connection,
        &format!("POST /{index}/_bulk?refresh=true\n{{\"index\":{{}}}}\n{{\"total\":\"text\"}}"),
    )
    .await;
    assert!(
        broken.message.starts_with("1 of the documents failed"),
        "{}",
        broken.message
    );
    target.end().await;
}

#[tokio::test]
#[ignore = "requires a disposable Elasticsearch server"]
async fn the_tree_and_the_definition_describe_an_index() {
    let mut target = Target::open("cdb_tree").await;
    let index = target.index.clone();
    ok(
        &mut *target.connection,
        &format!(
            "PUT /{index}\n{{\"mappings\":{{\"properties\":{{\"day\":{{\"type\":\"date\"}}}}}}}}"
        ),
    )
    .await;
    target.put("1", r#"{"day":"2024-01-31"}"#).await;
    let connection = &mut *target.connection;
    let clusters = connection.load_metadata(None).await.unwrap();
    let groups = connection
        .load_metadata(Some(clusters[0].id.clone()))
        .await
        .unwrap();
    let names: Vec<_> = groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(names, ["Indices", "Data streams"]);
    let indices = connection
        .load_metadata(Some(groups[0].id.clone()))
        .await
        .unwrap();
    let id = indices
        .iter()
        .find(|one| one.name == index)
        .unwrap()
        .id
        .clone();
    let fields = connection.load_metadata(Some(id.clone())).await.unwrap();
    let names: Vec<_> = fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["_id", "day"]);
    let definition = connection.object_ddl(&id).await.unwrap();
    ok(connection, &format!("DELETE /{index}")).await;
    ok(connection, &definition).await;
    assert_eq!(connection.object_ddl(&id).await.unwrap(), definition);
    target.end().await;
}

#[tokio::test]
#[ignore = "requires a disposable Elasticsearch server"]
async fn a_stopped_search_ends_at_once_and_a_wrong_password_is_refused() {
    let mut target = Target::open("cdb_stop").await;
    let index = target.index.clone();
    let lines = "{\"index\":{}}\n{\"n\":1}\n".repeat(500);
    let bulk = format!("POST /{index}/_bulk?refresh=true\n{lines}");
    ok(&mut *target.connection, &bulk).await;
    let cancel = target.connection.cancellation_handle();
    let started = Instant::now();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancel.cancel().await
    });
    let slow = format!(
        "GET /{index}/_search\n{{\"query\":{{\"script_score\":{{\"query\":{{\"match_all\":{{}}}},\"script\":{{\"source\":\"double s = 0; for (int a = 0; a < 900000; ++a) {{ s += Math.sin(a) * Math.cos(a) }} return Math.abs(s);\"}}}}}}}}"
    );
    let stopped = failure(&mut *target.connection, &slow).await;
    assert_eq!(stopped.kind, ErrorKind::Cancelled, "{}", stopped.message);
    assert!(started.elapsed() < Duration::from_secs(5));
    ok(&mut *target.connection, &format!("GET /{index}/_count")).await;
    target.end().await;
    let mut fixture = server::fixture(ENGINE, VARIABLE);
    fixture.password = "wrong".into();
    let refused = ElasticDriver::default().connect(fixture.options()).await;
    assert_eq!(refused.err().unwrap().kind, ErrorKind::Authentication);
}
