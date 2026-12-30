use choscordb_driver_api::*;
use choscordb_driver_influx::InfluxDriver;
use std::time::{Duration, Instant};
#[path = "../../nosql/tests/support/live.rs"]
mod server;
use server::{BUDGET, drain, failure, ok, text};

const VARIABLES: [&str; 3] = [
    "CHOSCORDB_TEST_INFLUXDB1",
    "CHOSCORDB_TEST_INFLUXDB2",
    "CHOSCORDB_TEST_INFLUXDB3",
];

struct Target {
    variable: &'static str,
    connection: Box<dyn Connection>,
    database: String,
}

impl Target {
    fn is_sql(&self) -> bool {
        self.variable == VARIABLES[2]
    }
}

async fn targets() -> Vec<Target> {
    let mut targets = Vec::new();
    for variable in VARIABLES {
        let fixture = server::fixture(NosqlEngine::InfluxDb, variable);
        let database = fixture.database.clone();
        let connection = InfluxDriver::default()
            .connect(fixture.options())
            .await
            .unwrap_or_else(|error| panic!("{variable}: {}", error.message));
        targets.push(Target {
            variable,
            connection,
            database,
        });
    }
    targets
}

fn measurement(database: &str, name: &str) -> ObjectId {
    ObjectId(format!("influxdb:measurement:{database}:{name}"))
}

async fn browse(connection: &mut dyn Connection, object: &ObjectId) -> Vec<Row> {
    let mut cursor = connection
        .open_object(object, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap_or_else(|error| panic!("{}", error.message));
    drain(&mut *cursor).await.unwrap()
}

#[tokio::test]
#[ignore = "requires disposable InfluxDB 1, 2 and 3 servers"]
async fn points_are_written_queried_and_shown_with_their_types() {
    for mut target in targets().await {
        let name = server::unique("cdb types");
        let connection = &mut *target.connection;
        let line = name.replace(' ', "\\ ");
        let written = ok(
            connection,
            &format!("INSERT {line},city=Da\\ Nang f=1.5,n=3i,s=\"it's \\\"x\\\"\",b=true 1700000000000000000\n{line},city=Hue f=2 1700000001000000000"),
        )
        .await;
        assert_eq!(
            written.summary.affected_rows,
            Some(2),
            "{}",
            target.variable
        );
        let id = measurement(&target.database, &name.replace(' ', "%20"));
        let ids = connection
            .load_metadata(Some(ObjectId(format!(
                "influxdb:group:measurement:{}",
                target.database
            ))))
            .await
            .unwrap();
        let found = ids.iter().find(|found| found.name == name);
        let id = found.map_or(id, |found| found.id.clone());
        assert_eq!(
            browse(connection, &id).await,
            [
                vec![
                    Value::Timestamp("2023-11-14T22:13:20Z".into()),
                    text("Da Nang"),
                    Value::Bool(true),
                    Value::Real(1.5),
                    Value::Integer(3),
                    text("it's \"x\""),
                ],
                vec![
                    Value::Timestamp("2023-11-14T22:13:21Z".into()),
                    text("Hue"),
                    Value::Null,
                    Value::Real(2.0),
                    Value::Null,
                    Value::Null,
                ],
            ],
            "{}",
            target.variable
        );
        let select = format!("SELECT city, f, n FROM \"{name}\" WHERE f > 1.9");
        let answer = ok(connection, &select).await;
        let shown = answer.columns.iter().position(|(name, _)| name == "f");
        assert_eq!(answer.rows.len(), 1, "{}", target.variable);
        let whole = if target.variable == VARIABLES[2] {
            Value::Real(2.0)
        } else {
            Value::Integer(2)
        };
        assert_eq!(answer.rows[0][shown.unwrap()], whole);
        assert!(answer.columns.iter().any(|(name, _)| name == "n"));
        let children = connection.load_metadata(Some(id.clone())).await.unwrap();
        let names: Vec<_> = children.iter().map(|child| child.name.as_str()).collect();
        assert_eq!(names, ["time", "city", "b", "f", "n", "s"]);
        let definition = connection.object_ddl(&id).await.unwrap();
        assert!(
            definition.ends_with(",city=value b=true,f=1.5,n=1i,s=\"text\""),
            "{definition}"
        );
        let edits = connection.inspect_edit_target(&id).await.unwrap();
        assert!(edits.reason.contains("read-only"));
        ok(
            connection,
            &format!("DROP MEASUREMENT \"{}\"..\"{name}\"", target.database),
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires disposable InfluxDB 1, 2 and 3 servers"]
async fn every_point_is_shown_one_time_when_many_share_a_moment() {
    for mut target in targets().await {
        let name = server::unique("cdb_pages");
        let body = "x".repeat(200);
        let connection = &mut *target.connection;
        let lines: Vec<_> = (0..3000)
            .map(|n| {
                format!(
                    "{name},host=h{n} n={n}i,body=\"{body}\" {}",
                    1_700_000_000_000_000_000_i64 + n / 700
                )
            })
            .collect();
        ok(connection, &format!("INSERT {}", lines.join("\n"))).await;
        let rows = browse(connection, &measurement(&target.database, &name)).await;
        let mut found: Vec<_> = rows
            .iter()
            .map(|row| match row[3] {
                Value::Integer(n) => n,
                ref other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(found.len(), 3000, "{}", target.variable);
        found.sort_unstable();
        found.dedup();
        assert_eq!(found.len(), 3000, "{}", target.variable);
        ok(connection, &format!("DROP MEASUREMENT \"{name}\"")).await;
    }
}

#[tokio::test]
#[ignore = "requires disposable InfluxDB 1, 2 and 3 servers"]
async fn mistakes_have_the_reason_of_the_server_and_keep_the_connection() {
    for mut target in targets().await {
        let sql = target.is_sql();
        let connection = &mut *target.connection;
        let refused = failure(connection, "SELECT FROM WHERE").await;
        assert_eq!(refused.kind, ErrorKind::Query);
        assert!(!refused.message.is_empty());
        let refused = failure(connection, "INSERT nothing").await;
        assert_eq!(refused.kind, ErrorKind::Query, "{}", refused.message);
        let refused = failure(connection, "USE \"no such database\"").await;
        assert!(refused.message.contains("does not exist"));
        ok(connection, &format!("USE \"{}\"", target.database)).await;
        let shown = ok(connection, "SHOW DATABASES").await;
        assert!(shown.rows.contains(&vec![text(&target.database)]));
        if sql {
            let shown = ok(connection, "SELECT 1 AS one, NULL AS nothing").await;
            assert_eq!(shown.columns.len(), 2);
            assert_eq!(shown.rows[0], [Value::Integer(1), Value::Null]);
        }
    }
}

#[tokio::test]
#[ignore = "requires disposable InfluxDB 1, 2 and 3 servers"]
async fn a_wrong_password_is_an_authentication_failure() {
    for variable in VARIABLES {
        let mut fixture = server::fixture(NosqlEngine::InfluxDb, variable);
        fixture.password = "wrong".into();
        let refused = InfluxDriver::default().connect(fixture.options()).await;
        let error = refused.err().expect("the password is wrong");
        assert_eq!(
            error.kind,
            ErrorKind::Authentication,
            "{variable}: {}",
            error.message
        );
    }
}

#[tokio::test]
#[ignore = "requires disposable InfluxDB 1, 2 and 3 servers"]
async fn a_stopped_query_ends_at_once_and_the_connection_works_again() {
    let mut targets = targets().await;
    let target = targets.pop().unwrap();
    let mut connection = target.connection;
    let cancel = connection.cancellation_handle();
    let started = Instant::now();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancel.cancel().await
    });
    let slow = "SELECT count(*) FROM generate_series(1, 4000000000) AS a(n) WHERE n % 7 = 3";
    let stopped = failure(&mut *connection, slow).await;
    assert_eq!(stopped.kind, ErrorKind::Cancelled, "{}", stopped.message);
    assert!(started.elapsed() < Duration::from_secs(5));
    ok(&mut *connection, "SELECT 1").await;
}
