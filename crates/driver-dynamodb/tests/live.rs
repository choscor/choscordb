use choscordb_driver_api::*;
use choscordb_driver_dynamodb::DynamoDriver;
use choscordb_sql_language::{SqlDialect, apply_row_limit, parse_nosql_value};
#[path = "../../nosql/tests/support/live.rs"]
mod server;
use server::{BUDGET, Fixture, drain, failure, grid, ok, save, text, unchanged};

const ENGINE: NosqlEngine = NosqlEngine::DynamoDb;

const DEFINITION: &str = r#"CREATE TABLE {
  "TableName": "TABLE_NAME",
  "AttributeDefinitions": [
    { "AttributeName": "shop", "AttributeType": "S" },
    { "AttributeName": "n", "AttributeType": "N" }
  ],
  "KeySchema": [
    { "AttributeName": "shop", "KeyType": "HASH" },
    { "AttributeName": "n", "KeyType": "RANGE" }
  ],
  "GlobalSecondaryIndexes": [
    {
      "IndexName": "by_n",
      "KeySchema": [{ "AttributeName": "n", "KeyType": "HASH" }],
      "Projection": { "ProjectionType": "ALL" }
    }
  ],
  "BillingMode": "PAY_PER_REQUEST"
};"#;

fn fixture() -> Fixture {
    server::fixture(ENGINE, "CHOSCORDB_TEST_DYNAMODB")
}

struct Target {
    connection: Box<dyn Connection>,
    table: String,
}

impl Target {
    async fn open(prefix: &str) -> Self {
        let table = server::unique(prefix);
        let mut connection = DynamoDriver::default()
            .connect(fixture().options())
            .await
            .unwrap_or_else(|error| panic!("{}", error.message));
        ok(&mut *connection, &DEFINITION.replace("TABLE_NAME", &table)).await;
        Self { connection, table }
    }
    fn id(&self) -> ObjectId {
        ObjectId(format!(
            "dynamodb:table:{}:{}",
            fixture().database,
            self.table
        ))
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
    async fn request(&mut self, row: GridEditRow) -> GridEditRequest<NosqlEngine> {
        let id = self.id();
        let edits = self.connection.inspect_edit_target(&id).await.unwrap();
        grid(ENGINE, &edits, row)
    }
    async fn end(mut self) {
        let statement = format!("DROP TABLE \"{}\";", self.table);
        ok(&mut *self.connection, &statement).await;
    }
}

#[tokio::test]
#[ignore = "requires a disposable DynamoDB server"]
async fn items_are_shown_edited_and_a_stale_edit_is_refused() {
    let mut target = Target::open("cdb_edits").await;
    let table = target.table.clone();
    ok(&mut *target.connection, &format!("INSERT INTO \"{table}\" VALUE {{'shop': 'hue', 'n': 1, 'name': 'it''s', 'ok': true, 'none': NULL, 'tags': <<'a', 'b'>>, 'nums': <<1, 2.5>>, 'm': {{'a': [1, true, NULL]}}, 'l': ['x'], 'price': 12345678901234567890.123}}")).await;
    let (names, rows) = target.browse().await;
    assert_eq!(names[..2], ["shop", "n"]);
    let place = |name: &str| names.iter().position(|found| found == name).unwrap();
    assert_eq!(
        rows[0][place("price")],
        Value::Decimal("12345678901234567890.123".into())
    );
    assert_eq!(rows[0][place("name")], text("it's"));
    let mut edit = unchanged(&rows[0]);
    let mut change = |name: &str, kind: &str, written: &str| {
        edit.current[place(name)] = parse_nosql_value(ENGINE, kind, written).unwrap();
        edit.touched[place(name)] = true;
    };
    change("name", "string", "xin 'chào'");
    change("tags", "string set", "[\"c\"]");
    change("nums", "number set", "[3, 4]");
    change("m", "map", "{\"it's\": {\"x\": [1.5, null]}}");
    change("none", "string", "filled");
    edit.touched[place("ok")] = true;
    edit.expressions[place("ok")] = Some(GridCellExpression::Default);
    let request = target.request(edit).await;
    let saved = save(&mut *target.connection, &request)
        .await
        .map_err(|error| error.message);
    assert_eq!(saved.unwrap().affected_rows, [1]);
    assert!(save(&mut *target.connection, &request).await.is_err());
    let (names, rows) = target.browse().await;
    let place = |name: &str| names.iter().position(|found| found == name).unwrap();
    assert!(!names.contains(&"ok".to_owned()));
    assert_eq!(rows[0][place("name")], text("xin 'chào'"));
    assert_eq!(
        rows[0][place("m")],
        Value::Json("{\"it's\":{\"x\":[1.5,null]}}".into())
    );
    let mut delete = unchanged(&rows[0]);
    delete.deleted = true;
    let request = target.request(delete).await;
    let deleted = save(&mut *target.connection, &request).await.unwrap();
    assert_eq!(deleted.affected_rows, [1]);
    assert!(save(&mut *target.connection, &request).await.is_err());
    assert!(target.browse().await.1.is_empty());
    target.end().await;
}

#[tokio::test]
#[ignore = "requires a disposable DynamoDB server"]
async fn every_item_is_read_one_time_and_a_limit_is_kept() {
    let mut target = Target::open("cdb_pages").await;
    let table = target.table.clone();
    let body = "x".repeat(300);
    for n in 0..1500 {
        ok(
            &mut *target.connection,
            &format!(
                "INSERT INTO \"{table}\" VALUE {{'shop': 's{}', 'n': {n}, 'body': '{body}'}}",
                n % 7
            ),
        )
        .await;
    }
    let select = format!("SELECT * FROM \"{table}\"");
    let queried = ok(&mut *target.connection, &select).await.rows;
    let browsed = target.browse().await.1;
    let expected: Vec<_> = (0..1500).map(|n: i32| n.to_string()).collect();
    for rows in [&queried, &browsed] {
        let mut found: Vec<_> = rows
            .iter()
            .flat_map(|row| {
                row.iter().filter_map(|value| match value {
                    Value::Decimal(n) => Some(n.clone()),
                    _ => None,
                })
            })
            .collect();
        found.sort_by_key(|n| n.parse::<i32>().unwrap());
        assert_eq!(found, expected);
    }
    for limit in [5, 1200] {
        let limited = apply_row_limit(&select, limit, SqlDialect::PartiQl);
        assert_eq!(limited.applied, Some(limit));
        let rows = ok(&mut *target.connection, &limited.sql).await.rows;
        assert_eq!(rows.len(), limit as usize);
    }
    target.end().await;
}

#[tokio::test]
#[ignore = "requires a disposable DynamoDB server"]
async fn the_tree_and_the_errors_come_from_the_server() {
    let mut target = Target::open("cdb_tree").await;
    let id = target.id();
    let table = target.table.clone();
    let connection = &mut *target.connection;
    let regions = connection.load_metadata(None).await.unwrap();
    assert_eq!(regions[0].name, fixture().database);
    let groups = connection
        .load_metadata(Some(regions[0].id.clone()))
        .await
        .unwrap();
    let tables = connection
        .load_metadata(Some(groups[0].id.clone()))
        .await
        .unwrap();
    assert!(tables.iter().any(|found| found.name == table));
    let children = connection.load_metadata(Some(id.clone())).await.unwrap();
    assert!(children.iter().any(|child| child.name == "by_n"));
    let definition = connection.object_ddl(&id).await.unwrap();
    assert!(definition.contains("\"KeySchema\""), "{definition}");
    assert!(definition.contains("by_n"), "{definition}");
    let copy = server::unique("cdb_copy");
    ok(connection, &definition.replace(&table, &copy)).await;
    let copied = ObjectId(id.0.replace(&table, &copy));
    let copied = connection.object_ddl(&copied).await.unwrap();
    assert_eq!(copied.replace(&copy, &table), definition);
    ok(connection, &format!("DROP TABLE {copy}")).await;
    let missing = failure(connection, "SELECT * FROM \"no_such_table\"").await;
    assert!(
        missing.message.contains("non-existent"),
        "{}",
        missing.message
    );
    let wrong = failure(connection, "SELECT FROM").await;
    assert_eq!(wrong.kind, ErrorKind::Query);
    target.end().await;
}
