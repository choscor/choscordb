use choscordb_driver_api::*;
use choscordb_driver_cassandra::{CassandraDriver, ScyllaDriver};
use choscordb_sql_language::parse_nosql_value;
use std::time::{Duration, Instant};
#[path = "../../nosql/tests/support/live.rs"]
mod server;
use server::{BUDGET, Fixture, drain, failure, grid, ok, save, text, unchanged};

struct Target {
    driver: Box<dyn DatabaseDriver>,
    engine: NosqlEngine,
    variable: &'static str,
}

fn targets() -> Vec<Target> {
    [
        Target {
            driver: Box::new(CassandraDriver::default()),
            engine: NosqlEngine::Cassandra,
            variable: "CHOSCORDB_TEST_CASSANDRA",
        },
        Target {
            driver: Box::new(ScyllaDriver::default()),
            engine: NosqlEngine::ScyllaDb,
            variable: "CHOSCORDB_TEST_SCYLLADB",
        },
    ]
    .into()
}

impl Target {
    fn fixture(&self) -> Fixture {
        server::fixture(self.engine, self.variable)
    }
    async fn open(&self, keyspace: &str) -> Box<dyn Connection> {
        let mut connection = self.driver.connect(self.fixture().options()).await.unwrap();
        for statement in [
            format!("DROP KEYSPACE IF EXISTS {keyspace}"),
            format!(
                "CREATE KEYSPACE {keyspace} WITH replication = {{'class': 'NetworkTopologyStrategy', 'datacenter1': 1}}"
            ),
            format!("USE {keyspace}"),
        ] {
            ok(&mut *connection, &statement).await;
        }
        connection
    }
    fn table(&self, keyspace: &str, name: &str) -> ObjectId {
        ObjectId(format!(
            "{}:table:{keyspace}:{name}",
            self.engine.traits().id
        ))
    }
}

async fn browse(connection: &mut dyn Connection, object: &ObjectId) -> Vec<Row> {
    let mut cursor = connection
        .open_object(object, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap();
    let rows = drain(&mut *cursor).await.unwrap();
    cursor.close().await.unwrap();
    rows
}

const TYPES: &str = "CREATE TABLE kinds (id int PRIMARY KEY, a ascii, b bigint, c blob, d boolean, e decimal, f double, g float, h inet, i smallint, j text, k timestamp, l timeuuid, m tinyint, n uuid, o varint, p date, q time, r duration, s list<int>, t set<text>, u map<int, text>, v tuple<int, text>, w frozen<person>)";
const VALUES: [(&str, &str); 23] = [
    ("a", "plain"),
    ("b", "9223372036854775807"),
    ("c", "0x00ff"),
    ("d", "true"),
    ("e", "-12.340"),
    ("f", "0.1"),
    ("g", "0.1"),
    ("h", "192.168.0.1"),
    ("i", "-5"),
    ("j", "it's\nxin chào"),
    ("k", "2024-02-29 15:30:00.250"),
    ("l", "50554d6e-29bb-11e5-b345-feff819cdc9f"),
    ("m", "7"),
    ("n", "123e4567-e89b-12d3-a456-426614174000"),
    ("o", "123456789012345678901234567890"),
    ("p", "2024-01-31"),
    ("q", "15:30:00.5"),
    ("r", "1mo2d3h4ms"),
    ("s", "[1, 2, 2]"),
    ("t", "[\"a\", \"b'c\"]"),
    ("u", "{\"1\": \"one\"}"),
    ("v", "[1, \"x\"]"),
    ("w", "{\"age\": 7, \"name\": null}"),
];

#[tokio::test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
async fn each_type_that_the_grid_writes_comes_back_and_matches_its_old_value() {
    for target in targets() {
        let mut connection = target.open("cdb_types").await;
        let connection = &mut *connection;
        ok(connection, "CREATE TYPE person (age int, name text)").await;
        ok(connection, TYPES).await;
        let id = target.table("cdb_types", "kinds");
        let edits = connection.inspect_edit_target(&id).await.unwrap();
        let names: Vec<_> = edits.columns.iter().map(|c| c.name.as_str()).collect();
        let place = |name: &str| names.iter().position(|column| *column == name).unwrap();
        let mut row = unchanged(&vec![Value::Null; names.len()]);
        row.inserted = true;
        row.current[place("id")] = Value::Integer(1);
        row.touched.fill(true);
        for (name, typed) in VALUES {
            let kind = &edits.columns[place(name)].database_type;
            row.current[place(name)] = parse_nosql_value(target.engine, kind, typed)
                .unwrap_or_else(|error| panic!("{kind}: {error}"));
        }
        let request = grid(target.engine, &edits, row.clone());
        assert_eq!(
            save(connection, &request)
                .await
                .map_err(|error| error.message)
                .unwrap()
                .affected_rows,
            [1]
        );
        assert!(save(connection, &request).await.is_err());

        let shown = browse(connection, &id).await;
        assert_eq!(shown.len(), 1);
        for (name, _) in VALUES {
            let (found, sent) = (&shown[0][place(name)], &row.current[place(name)]);
            let same = match (found, sent) {
                (Value::Decimal(found), Value::Decimal(sent)) => found == sent,
                (Value::Time(found), Value::Time(sent)) => found.starts_with(sent.as_str()),
                (found, sent) => found == sent,
            };
            assert!(same, "{name}: {found:?} is not {sent:?}");
        }
        for (name, _) in VALUES {
            let mut change = unchanged(&shown[0]);
            change.current[place(name)] = Value::Null;
            change.touched[place(name)] = true;
            let request = grid(target.engine, &edits, change);
            let saved = save(connection, &request).await;
            assert_eq!(
                saved.as_ref().ok().map(|done| done.affected_rows.clone()),
                Some(vec![1]),
                "{name}: {saved:?}"
            );
        }
        let emptied = browse(connection, &id).await;
        assert!(emptied[0][1..].iter().all(|value| *value == Value::Null));
        ok(connection, "DROP KEYSPACE cdb_types").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
async fn an_edit_of_a_row_that_changed_is_refused() {
    for target in targets() {
        let mut connection = target.open("cdb_edits").await;
        let connection = &mut *connection;
        ok(
            connection,
            "CREATE TABLE \"OrderItems\" (shop text, day date, note text static, item int, \"Total\" decimal, PRIMARY KEY ((shop), day, item)) WITH CLUSTERING ORDER BY (day DESC, item ASC)",
        )
        .await;
        ok(connection, "INSERT INTO \"OrderItems\" (shop, day, note, item, \"Total\") VALUES ('hue', '2024-01-31', 'n', 1, 5)").await;
        let id = target.table("cdb_edits", "OrderItems");
        let edits = connection.inspect_edit_target(&id).await.unwrap();
        assert_eq!(edits.key_columns, ["shop", "day", "item"]);
        let names: Vec<_> = edits.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["shop", "day", "item", "note", "Total"]);
        assert!(edits.columns[3].generated);
        let rows = browse(connection, &id).await;
        let mut change = unchanged(&rows[0]);
        change.current[4] = Value::Decimal("6.50".into());
        change.touched[4] = true;
        let request = grid(target.engine, &edits, change);
        assert_eq!(
            save(connection, &request)
                .await
                .map_err(|error| error.message)
                .unwrap()
                .affected_rows,
            [1]
        );
        assert!(save(connection, &request).await.is_err());
        let mut delete = unchanged(&rows[0]);
        delete.deleted = true;
        let stale = grid(target.engine, &edits, delete);
        assert!(save(connection, &stale).await.is_err());
        let rows = browse(connection, &id).await;
        assert_eq!(rows[0][4], Value::Decimal("6.50".into()));
        let mut delete = unchanged(&rows[0]);
        delete.deleted = true;
        let fresh = grid(target.engine, &edits, delete);
        assert_eq!(save(connection, &fresh).await.unwrap().affected_rows, [1]);

        ok(
            connection,
            "CREATE TABLE hits (id int PRIMARY KEY, n counter)",
        )
        .await;
        ok(connection, "UPDATE hits SET n = n + 3 WHERE id = 1").await;
        let id = target.table("cdb_edits", "hits");
        let counters = connection.inspect_edit_target(&id).await.unwrap();
        assert!(counters.columns[1].generated);
        assert_eq!(
            browse(connection, &id).await,
            [[Value::Integer(1), Value::Integer(3)]]
        );
        ok(connection, "DROP KEYSPACE cdb_edits").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
async fn the_tree_shows_tables_views_and_their_structure() {
    for target in targets() {
        let mut connection = target.open("cdb_tree").await;
        let connection = &mut *connection;
        ok(connection, "CREATE TABLE orders (id int, day date, city text, total decimal, PRIMARY KEY (id, day)) WITH comment = 'All orders'").await;
        ok(connection, "CREATE INDEX orders_city ON orders (city)").await;
        let keyspaces = connection.load_metadata(None).await.unwrap();
        let keyspace = keyspaces.iter().find(|o| o.name == "cdb_tree").unwrap();
        let groups = connection
            .load_metadata(Some(keyspace.id.clone()))
            .await
            .unwrap();
        let names: Vec<_> = groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, ["Tables", "Materialized views"]);
        let tables = connection
            .load_metadata(Some(groups[0].id.clone()))
            .await
            .unwrap();
        assert!(tables.iter().any(|table| table.name == "orders"));
        let id = target.table("cdb_tree", "orders");
        let children = connection.load_metadata(Some(id.clone())).await.unwrap();
        let names: Vec<_> = children.iter().map(|child| child.name.as_str()).collect();
        for name in ["id", "day", "city", "total", "orders_city"] {
            assert!(names.contains(&name), "{names:?}");
        }
        let definition = connection.object_ddl(&id).await.unwrap();
        assert!(
            definition.contains("CREATE TABLE cdb_tree.orders"),
            "{definition}"
        );
        assert!(definition.contains("orders_city"), "{definition}");
        let system = ObjectId(format!(
            "{}:table:system_schema:tables",
            target.engine.traits().id
        ));
        assert!(!browse(connection, &system).await.is_empty());
        let reason = connection
            .inspect_edit_target(&system)
            .await
            .unwrap()
            .reason;
        assert!(reason.contains("read-only"));
        ok(connection, "DROP KEYSPACE cdb_tree").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
async fn pages_follow_the_memory_budget_and_a_batch_is_one_statement() {
    for target in targets() {
        let mut connection = target.open("cdb_pages").await;
        let connection = &mut *connection;
        ok(
            connection,
            "CREATE TABLE notes (id int PRIMARY KEY, body text)",
        )
        .await;
        let body = "x".repeat(300);
        for start in (0..2500).step_by(50) {
            let inserts: String = (start..start + 50)
                .map(|id| format!("INSERT INTO notes (id, body) VALUES ({id}, '{body}');\n"))
                .collect();
            ok(
                connection,
                &format!("BEGIN UNLOGGED BATCH {inserts} APPLY BATCH"),
            )
            .await;
        }
        let id = target.table("cdb_pages", "notes");
        let rows = browse(connection, &id).await;
        let mut ids: Vec<_> = rows
            .iter()
            .map(|row| match row[0] {
                Value::Integer(id) => id,
                _ => panic!("an id"),
            })
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..2500).collect::<Vec<_>>());
        assert_eq!(ok(connection, "SELECT * FROM notes").await.rows.len(), 2500);

        let edits = connection
            .inspect_edit_query(
                "SELECT body, id FROM notes",
                vec!["body".into(), "id".into()],
            )
            .await
            .unwrap();
        assert_eq!(edits.source_columns, ["body", "id"]);
        assert!(edits.reason.is_empty(), "{}", edits.reason);
        for refused in ["SELECT id AS body FROM notes", "SELECT count(*) FROM notes"] {
            let edits = connection
                .inspect_edit_query(refused, vec!["body".into()])
                .await
                .unwrap();
            assert!(!edits.reason.is_empty(), "{refused}");
        }
        ok(connection, "DROP KEYSPACE cdb_pages").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Cassandra and ScyllaDB servers"]
async fn errors_consistency_and_the_keyspace_survive_a_stopped_query() {
    for target in targets() {
        let mut connection = target.open("cdb_session").await;
        let connection = &mut *connection;
        ok(
            connection,
            "CREATE TABLE notes (id int PRIMARY KEY, body text)",
        )
        .await;
        let error = failure(connection, "SELEC 1").await;
        assert_eq!(error.kind, ErrorKind::Query, "{}", error.message);
        let level = ok(connection, "CONSISTENCY one;").await;
        assert_eq!(level.rows, [[text("ONE")]]);
        let error = failure(connection, "CONSISTENCY most").await;
        assert!(error.message.contains("LOCAL_QUORUM"));
        let started = Instant::now();
        let options = QueryOptions {
            timeout: Some(Duration::from_micros(1)),
            ..Default::default()
        };
        let error = match connection
            .execute_bounded("SELECT * FROM system_schema.columns", options, BUDGET)
            .await
        {
            Err(error) => error,
            Ok(mut cursor) => drain(&mut *cursor).await.unwrap_err(),
        };
        assert_eq!(error.kind, ErrorKind::Timeout, "{}", error.message);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(ok(connection, "SELECT * FROM notes").await.rows.is_empty());
        ok(connection, "DROP KEYSPACE cdb_session").await;
        let mut missing = target.fixture();
        missing.database = "no_such_keyspace".into();
        let error = target
            .driver
            .connect(missing.options())
            .await
            .err()
            .unwrap();
        assert!(
            error.message.contains("no_such_keyspace"),
            "{}",
            error.message
        );
    }
}
