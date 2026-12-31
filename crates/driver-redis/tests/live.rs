use choscordb_driver_api::*;
use choscordb_driver_redis::{RedisDriver, ValkeyDriver};
use std::time::{Duration, Instant};
#[path = "../../nosql/tests/support/live.rs"]
mod server;
use server::{BUDGET, Fixture, drain, failure, ok, text};

struct Target {
    driver: Box<dyn DatabaseDriver>,
    engine: NosqlEngine,
    variable: &'static str,
}

fn targets() -> [Target; 2] {
    [
        Target {
            driver: Box::new(RedisDriver::default()),
            engine: NosqlEngine::Redis,
            variable: "CHOSCORDB_TEST_REDIS",
        },
        Target {
            driver: Box::new(ValkeyDriver::default()),
            engine: NosqlEngine::Valkey,
            variable: "CHOSCORDB_TEST_VALKEY",
        },
    ]
}

impl Target {
    fn fixture(&self) -> Fixture {
        server::fixture(self.engine, self.variable)
    }
    async fn open(&self, database: u32) -> Box<dyn Connection> {
        let options = Fixture {
            database: database.to_string(),
            ..self.fixture()
        };
        let mut connection = self.driver.connect(options.options()).await.unwrap();
        ok(&mut *connection, "FLUSHDB").await;
        connection
    }
    fn keys(&self, database: u32, pattern: &str) -> ObjectId {
        let id = self.engine.traits().id;
        ObjectId(format!(
            "{id}:table:db{database}:{}",
            escape_object_part(pattern)
        ))
    }
}

async fn browse(connection: &mut dyn Connection, object: &ObjectId) -> Vec<Row> {
    let mut cursor = connection
        .open_object(object, &ObjectDataTime::default(), BUDGET)
        .await
        .unwrap();
    let names: Vec<_> = cursor.columns().iter().map(|c| c.name.clone()).collect();
    assert_eq!(names, ["key", "type", "ttl", "value"]);
    let mut rows = drain(&mut *cursor).await.unwrap();
    cursor.close().await.unwrap();
    rows.sort_by_key(|row| match &row[0] {
        Value::Text(key) => key.clone(),
        _ => String::new(),
    });
    rows
}

fn shown(kind: &str, value: &str) -> Value {
    Value::FallbackText {
        text: value.into(),
        database_type: kind.into(),
    }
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
#[ignore = "requires disposable Redis and Valkey servers"]
async fn each_reply_becomes_a_table() {
    for target in targets() {
        let mut connection = target.open(1).await;
        let connection = &mut *connection;
        for statement in [
            "SET greeting \"xin ch\\xc3\\xa0o\"",
            "SET raw \"\\xff\\x00\"",
            "RPUSH queue a b",
            "HSET user:1 name An city Hue",
            "ZADD board 1.5 an 2 binh",
            "XADD log 1-1 level info",
        ] {
            ok(connection, statement).await;
        }
        let one = |value: Value| vec![vec![value]];
        for (statement, columns, rows) in [
            ("GET greeting", vec!["result"], one(text("xin chào"))),
            ("GET raw", vec!["result"], one(Value::Binary(vec![255, 0]))),
            ("GET nothing", vec!["result"], one(Value::Null)),
            ("STRLEN greeting", vec!["result"], one(Value::Integer(9))),
            (
                "LRANGE queue 0 -1",
                vec!["value"],
                vec![vec![text("a")], vec![text("b")]],
            ),
            (
                "HGETALL user:1",
                vec!["field", "value"],
                vec![
                    vec![text("name"), text("An")],
                    vec![text("city"), text("Hue")],
                ],
            ),
            (
                "ZRANGE board 0 -1 WITHSCORES",
                vec!["member", "score"],
                vec![
                    vec![text("an"), Value::Real(1.5)],
                    vec![text("binh"), Value::Real(2.0)],
                ],
            ),
            (
                "XRANGE log - +",
                vec!["id", "fields"],
                vec![vec![
                    text("1-1"),
                    Value::Json("[\"level\",\"info\"]".into()),
                ]],
            ),
        ] {
            let answer = ok(connection, statement).await;
            let names: Vec<_> = answer.columns.iter().map(|c| c.0.as_str()).collect();
            assert_eq!(names, columns, "{statement}");
            assert_eq!(answer.rows, rows, "{statement}");
        }
        let info = ok(connection, "INFO server").await;
        assert_eq!(info.columns.len(), 3);
        assert!(info.rows.iter().any(|row| row[1] == text("redis_version")));
        ok(connection, "FLUSHDB").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Redis and Valkey servers"]
async fn the_tree_groups_keys_by_prefix_and_the_grid_shows_each_type() {
    for target in targets() {
        let mut connection = target.open(2).await;
        let connection = &mut *connection;
        for statement in [
            "SET user:1 An EX 1000",
            "HSET user:2 name Binh",
            "SADD user:3 x",
            "RPUSH queue a b",
            "ZADD board 1.5 an",
            "XADD log 1-1 level info",
        ] {
            ok(connection, statement).await;
        }
        let databases = connection.load_metadata(None).await.unwrap();
        assert_eq!(databases.len(), 16);
        assert_eq!(databases[2].name, "db2");
        let groups = connection
            .load_metadata(Some(databases[2].id.clone()))
            .await
            .unwrap();
        let listed = connection
            .load_metadata(Some(groups[0].id.clone()))
            .await
            .unwrap();
        let names: Vec<_> = listed.iter().map(|object| object.name.as_str()).collect();
        assert_eq!(names, ["*", "user:*"]);

        let rows = browse(connection, &target.keys(2, "*")).await;
        assert_eq!(rows.len(), 6);
        let rows = browse(connection, &target.keys(2, "user:*")).await;
        assert_eq!(rows[0][..2], [text("user:1"), text("string")]);
        assert!(matches!(rows[0][2], Value::Integer(990..=1000)));
        assert_eq!(rows[0][3], text("An"));
        assert_eq!(
            rows[1][2..],
            [Value::Null, shown("hash", "{\"name\":\"Binh\"}")]
        );
        assert_eq!(rows[2][3], shown("set", "[\"x\"]"));
        let score = browse(connection, &target.keys(2, "board")).await;
        assert_eq!(score[0][3], shown("zset", "[[\"an\",1.5]]"));
        let many: Vec<_> = (0..1001).map(|item| item.to_string()).collect();
        ok(connection, &format!("SADD many {}", many.join(" "))).await;
        let large = browse(connection, &target.keys(2, "many")).await;
        assert!(
            matches!(&large[0][3], Value::Unavailable { reason, .. } if reason.contains("SSCAN"))
        );
        let log = browse(connection, &target.keys(2, "log")).await;
        assert_eq!(
            log[0][3],
            shown("stream", "[[\"1-1\",[\"level\",\"info\"]]]")
        );
        ok(connection, "FLUSHDB").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Redis and Valkey servers"]
async fn browsing_reads_every_key_once() {
    for target in targets() {
        let mut connection = target.open(3).await;
        let connection = &mut *connection;
        for start in 0..5 {
            let pairs: Vec<_> = (start * 1000..(start + 1) * 1000)
                .map(|n| format!("n:{n:04} {n}"))
                .collect();
            ok(connection, &format!("MSET {}", pairs.join(" "))).await;
        }
        let rows = browse(connection, &target.keys(3, "n:*")).await;
        assert_eq!(rows.len(), 5000);
        assert!(rows.iter().enumerate().all(|(index, row)| {
            row[0] == text(&format!("n:{index:04}")) && row[3] == text(&index.to_string())
        }));
        ok(connection, "FLUSHDB").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Redis and Valkey servers"]
async fn edits_check_the_old_value() {
    for target in targets() {
        let mut connection = target.open(4).await;
        let connection = &mut *connection;
        ok(connection, "SET a 1 EX 500").await;
        ok(connection, "SELECT 0").await;
        for statement in [
            "SELECT 4\nSET a 2 IFEQ 1 KEEPTTL",
            "SELECT 4\nEXPIRE a 60",
            "SELECT 4\nPERSIST a",
            "SELECT 4\nRENAMENX a b",
            "SELECT 4\nSET c 3 NX EX 9",
            "SELECT 4\nDEL c",
        ] {
            let summary = connection
                .apply_edit_stream(edits(&[statement]))
                .await
                .unwrap_or_else(|error| panic!("{statement}: {}", error.message));
            assert_eq!(summary.affected_rows, [1], "{statement}");
        }
        for stale in [
            "SELECT 4\nSET b 9 IFEQ 1 KEEPTTL",
            "SELECT 4\nSET b 9 NX",
            "SELECT 4\nDEL gone",
        ] {
            let error = connection.apply_edit_stream(edits(&[stale])).await;
            assert!(error.is_err(), "{stale}");
        }
        assert_eq!(ok(connection, "GET b").await.rows, [[Value::Null]]);
        ok(connection, "SELECT 4").await;
        assert_eq!(ok(connection, "GET b").await.rows, [[text("2")]]);
        ok(connection, "FLUSHDB").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Redis and Valkey servers"]
async fn cancel_and_timeout_stop_the_server_and_keep_the_session() {
    for target in targets() {
        let mut connection = target.open(5).await;
        ok(&mut *connection, "SET mark here").await;
        let cancel = connection.cancellation_handle();
        let started = Instant::now();
        let stop = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancel.cancel().await
        });
        let error = failure(&mut *connection, "BLPOP nothing 30").await;
        stop.await.unwrap().unwrap();
        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(10));
        let clients = ok(&mut *connection, "CLIENT LIST").await;
        let Value::Text(clients) = &clients.rows[0][0] else {
            panic!("the client list must be a text");
        };
        assert!(!clients.contains("cmd=blpop"), "{clients}");
        assert_eq!(
            ok(&mut *connection, "GET mark").await.rows,
            [[text("here")]]
        );
        ok(&mut *connection, "FLUSHDB").await;
    }
}

#[tokio::test]
#[ignore = "requires disposable Redis and Valkey servers"]
async fn failures_name_their_cause_and_keep_the_session() {
    for target in targets() {
        let mut connection = target.open(6).await;
        let connection = &mut *connection;
        ok(connection, "RPUSH list a").await;
        let wrong = failure(connection, "GET list").await;
        assert_eq!(wrong.vendor_code.as_deref(), Some("WRONGTYPE"));
        for refused in ["MONITOR", "SUBSCRIBE news", "AUTH x", "CLIENT REPLY OFF"] {
            let error = failure(connection, refused).await;
            assert_eq!(error.kind, ErrorKind::Unsupported, "{refused}");
        }
        failure(connection, "NOPE").await;
        ok(connection, "MULTI").await;
        ok(connection, "SET a 1").await;
        assert!(connection.load_metadata(None).await.is_ok());
        ok(connection, "EXEC").await;
        assert_eq!(ok(connection, "GET a").await.rows, [[text("1")]]);
        ok(connection, "FLUSHDB").await;

        let mut fixture = target.fixture();
        fixture.password = "wrong".into();
        let error = target
            .driver
            .connect(fixture.options())
            .await
            .err()
            .unwrap();
        assert_eq!(error.kind, ErrorKind::Authentication, "{}", error.message);
        let mut fixture = target.fixture();
        fixture.password.clear();
        fixture.user.clear();
        let error = target
            .driver
            .connect(fixture.options())
            .await
            .err()
            .unwrap();
        assert_eq!(error.kind, ErrorKind::Authentication, "{}", error.message);
    }
}
