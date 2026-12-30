mod network_support;

use choscordb_core::{Engine, Event};
use choscordb_driver_api::{ConnectionId, ErrorKind, QueryOptions, Value};
use network_support::{
    Target, live_targets, manifest, ping,
    proxy::{FaultProxy, Link},
    rows,
};
use std::time::{Duration, Instant};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const DRIVERS: [&str; 13] = [
    "postgres",
    "mysql",
    "mariadb",
    "sqlserver",
    "clickhouse",
    "mongodb",
    "redis",
    "valkey",
    "cassandra",
    "scylladb",
    "influxdb",
    "elasticsearch",
    "dynamodb",
];

#[derive(Clone, Copy, Debug)]
enum Peer {
    Closes,
    Resets,
    SpeaksHttp,
}

async fn peer(behavior: Peer) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            match behavior {
                Peer::Closes => drop(client),
                Peer::Resets => {
                    client.set_zero_linger().unwrap();
                    drop(client);
                }
                Peer::SpeaksHttp => {
                    client
                        .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
                        .await
                        .unwrap();
                    let mut rest = Vec::new();
                    drop(client.read_to_end(&mut rest).await);
                }
            }
        }
    });
    (port, worker)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_connection_names_its_cause() {
    let unused = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut failures = Vec::new();
    for driver in DRIVERS {
        let mut cases = vec![
            (
                "refused",
                Target::unreachable(driver, "127.0.0.1", unused),
                "refused the connection",
            ),
            (
                "unknown host",
                Target::unreachable(driver, "choscordb.invalid", 1),
                "Cannot find the host",
            ),
        ];
        let mut workers = Vec::new();
        for (name, behavior) in [
            ("closed", Peer::Closes),
            ("reset", Peer::Resets),
            ("another protocol", Peer::SpeaksHttp),
        ] {
            let (port, worker) = peer(behavior).await;
            workers.push(worker);
            let text = match behavior {
                Peer::SpeaksHttp => "did not answer as",
                _ => "closed the connection",
            };
            cases.push((name, Target::unreachable(driver, "127.0.0.1", port), text));
        }
        for (name, target, text) in cases {
            let started = Instant::now();
            let error = target.connect().await.err().expect("no server answers");
            let line = format!(
                "{driver:<10} {name:<18} {:?}: {} ({:?})",
                error.kind,
                error.message,
                started.elapsed()
            );
            println!("{line}");
            if error.kind != ErrorKind::Connection || !error.message.contains(text) {
                failures.push(line);
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

fn wide_rows(driver: &str) -> String {
    let (recursive, repeat) = match driver {
        "mongodb" => {
            return format!(
                r#"db.aggregate([{{ $documents: {{ $map: {{ input: {{ $range: [0, 90] }}, in: {{ i: "$$this", text: "{}" }} }} }} }}])"#,
                "x".repeat(400)
            );
        }
        "redis" | "valkey" => {
            return r#"EVAL "local rows = {} for i = 1, 90 do rows[i] = string.rep('x', 400) end return rows" 0"#
                .into();
        }
        "cassandra" | "scylladb" => return "SELECT * FROM fixture.wide".into(),
        "influxdb" => return "SELECT text FROM wide".into(),
        "elasticsearch" => return "POST /_sql\n{\"query\": \"SELECT i, text FROM wide\"}".into(),
        "sqlserver" => ("", "REPLICATE"),
        _ => ("RECURSIVE", "REPEAT"),
    };
    format!(
        "WITH {recursive} n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 90) SELECT i, {repeat}('x', 400) FROM n"
    )
}

fn has_sleep(driver: &str) -> bool {
    !matches!(
        driver,
        "cassandra" | "scylladb" | "influxdb" | "elasticsearch"
    )
}

fn sleep_sql(driver: &str) -> &'static str {
    match driver {
        "cassandra" | "scylladb" => "SELECT * FROM fixture.long",
        "influxdb" => "SELECT text FROM long",
        "elasticsearch" => "POST /_sql\n{\"query\": \"SELECT i, text FROM long\"}",
        "postgres" => "SELECT pg_sleep(30)",
        "sqlserver" => "WAITFOR DELAY '00:00:30'",
        "clickhouse" => {
            "SELECT sleepEachRow(1) FROM numbers(30) SETTINGS max_block_size = 1, function_sleep_max_microseconds_per_block = 60000000"
        }
        "mongodb" => {
            r#"db.aggregate([{ $documents: [{ n: 1 }] }, { $match: { $expr: { $function: { body: "function() { sleep(30000); return true; }", args: [], lang: "js" } } } }])"#
        }
        "redis" | "valkey" => "BLPOP missing 30",
        "oracle" => "BEGIN DBMS_SESSION.SLEEP(30); END;",
        _ => "SELECT SLEEP(30)",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Timeout,
    Cancel,
    Link(Link),
}

#[derive(Debug, Default)]
struct Observed {
    failure: Option<(ErrorKind, String)>,
    failed_after: Duration,
    disconnected: bool,
}

fn wait<T>(
    engine: &mut Engine,
    limit: Duration,
    mut read: impl FnMut(Event) -> Option<T>,
) -> Option<T> {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        while let Some(event) = engine.try_event() {
            if let Some(value) = read(event) {
                return Some(value);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    None
}

fn connect(engine: &mut Engine, target: &Target) -> ConnectionId {
    let connection = engine.connect(&target.driver, target.options()).unwrap();
    wait(engine, Duration::from_secs(15), |event| match event {
        Event::Connected { .. } => Some(()),
        Event::ConnectionFailed { error, .. } => panic!("{}", error.message),
        _ => None,
    })
    .expect("the fixture accepts a connection");
    connection
}

fn next_query(
    engine: &mut Engine,
    connection: ConnectionId,
    driver: &str,
) -> Result<(), ErrorKind> {
    let query = engine
        .execute(connection, ping(driver).into(), QueryOptions::default())
        .map_err(|_| ErrorKind::Disconnected)?;
    wait(engine, Duration::from_secs(10), |event| match event {
        Event::Schema { query: id, .. } if id == query => Some(Ok(())),
        Event::QueryFailed {
            query: id, error, ..
        } if id == query => {
            println!("{}", error.message);
            Some(Err(error.kind))
        }
        _ => None,
    })
    .expect("the next query must end")
}

fn observe(
    engine: &mut Engine,
    name: &str,
    target: &Target,
    proxy: &FaultProxy,
    silent: bool,
    stop: Stop,
) -> Observed {
    let connection = connect(engine, target);
    if !has_sleep(&target.driver) {
        proxy.set(Link::Slow);
    }
    let query = engine
        .execute(
            connection,
            sleep_sql(&target.driver).into(),
            QueryOptions {
                timeout: (stop == Stop::Timeout).then(|| Duration::from_secs(1)),
                ..Default::default()
            },
        )
        .unwrap();
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(400));
    if silent {
        proxy.set(Link::Silent);
    }
    match stop {
        Stop::Timeout => {}
        Stop::Cancel => engine.cancel(query).unwrap(),
        Stop::Link(link) => proxy.set(link),
    }
    let mut observed = Observed::default();
    observed.failure = wait(engine, Duration::from_secs(10), |event| match event {
        Event::QueryFailed {
            query: id, error, ..
        } if id == query => Some((error.kind, error.message)),
        Event::Disconnected { .. } => {
            observed.disconnected = true;
            None
        }
        _ => None,
    });
    observed.failed_after = started.elapsed();
    let lost = silent || matches!(stop, Stop::Link(_));
    if lost {
        observed.disconnected |= wait(engine, Duration::from_secs(8), |event| {
            matches!(event, Event::Disconnected { .. }).then_some(())
        })
        .is_some();
        proxy.set(Link::Open);
        let again = connect(engine, target);
        assert_eq!(next_query(engine, again, &target.driver), Ok(()), "{name}");
        engine.disconnect(again).unwrap();
    } else {
        let next = next_query(engine, connection, &target.driver);
        let server_ends_killed_session = name == "tidb" && next == Err(ErrorKind::Disconnected);
        assert!(
            next.is_ok() || server_ends_killed_session,
            "{name} after {stop:?}: {next:?}"
        );
        if next.is_ok() {
            engine.disconnect(connection).unwrap();
        }
    }
    observed
}

#[test]
#[ignore = "requires the servers of scripts/integration/network_matrix.py"]
fn a_running_query_ends_when_the_network_or_the_user_stops_it() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let results: Vec<(bool, String)> = std::thread::scope(|scope| {
        let runtime = &runtime;
        let threads: Vec<_> = live_targets(&manifest())
            .into_iter()
            .map(|(name, target)| {
                scope.spawn(move || {
                    [
                        (false, Stop::Timeout, ErrorKind::Timeout),
                        (false, Stop::Cancel, ErrorKind::Cancelled),
                        (false, Stop::Link(Link::Closed), ErrorKind::Disconnected),
                        (false, Stop::Link(Link::Reset), ErrorKind::Disconnected),
                        (true, Stop::Timeout, ErrorKind::Timeout),
                        (true, Stop::Cancel, ErrorKind::Cancelled),
                    ]
                    .map(|(silent, stop, expected)| {
                        let proxy = runtime.block_on(FaultProxy::start(target.port));
                        let mut through = target.clone();
                        through.port = proxy.port();
                        let mut engine = Engine::new(
                            Default::default(),
                            vec![network_support::driver(&target.driver).into()],
                        )
                        .unwrap();
                        let observed = observe(&mut engine, &name, &through, &proxy, silent, stop);
                        let lost = silent || matches!(stop, Stop::Link(_));
                        let passed = observed
                            .failure
                            .as_ref()
                            .is_some_and(|(kind, _)| *kind == expected)
                            && observed.failed_after < Duration::from_secs(8)
                            && observed.disconnected == lost;
                        let line = format!(
                            "{name:<12} silent network={silent:<5} {stop:?} -> {observed:?}"
                        );
                        println!("{line}");
                        (passed, line)
                    })
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    let failures: Vec<_> = results
        .into_iter()
        .filter_map(|(passed, line)| (!passed).then_some(line))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the servers of scripts/integration/network_matrix.py"]
async fn a_slow_link_delivers_each_row_and_a_silent_server_times_out() {
    let mut checks = tokio::task::JoinSet::new();
    for (name, target) in live_targets(&manifest()) {
        checks.spawn(async move {
            let proxy = FaultProxy::start(target.port).await;
            let mut through = target.clone();
            through.port = proxy.port();
            let mut connection = through.connect().await.unwrap();
            proxy.set(Link::Slow);
            let received = rows(&mut *connection, &wide_rows(&target.driver))
                .await
                .unwrap_or_else(|error| panic!("{name}: {}", error.message));
            assert_eq!(received.len(), 90, "{name}");
            for row in &received {
                assert_eq!(row.last(), Some(&Value::Text("x".repeat(400))), "{name}");
            }
            connection.close().await.unwrap();
            proxy.set(Link::Silent);
            let started = Instant::now();
            let error = through.connect().await.err().expect("a silent server");
            assert_eq!(error.kind, ErrorKind::Timeout, "{name}: {}", error.message);
            assert!(
                error.message.contains("did not answer in time"),
                "{name}: {}",
                error.message
            );
            assert!(started.elapsed() < Duration::from_secs(20), "{name}");
        });
    }
    while let Some(check) = checks.join_next().await {
        check.unwrap();
    }
}

#[test]
fn a_session_that_the_server_drops_ends_the_connection() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let port = runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut client, _) = listener.accept().await.unwrap();
            let mut request = [0; 8];
            client.read_exact(&mut request).await.unwrap();
            client.write_all(b"N").await.unwrap();
            let length = client.read_u32().await.unwrap();
            let mut startup = vec![0; length as usize - 4];
            client.read_exact(&mut startup).await.unwrap();
            client
                .write_all(b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I")
                .await
                .unwrap();
            client.read_u8().await.unwrap();
        });
        port
    });
    let mut engine = Engine::new(
        Default::default(),
        vec![network_support::driver("postgres").into()],
    )
    .unwrap();
    let target = Target::unreachable("postgres", "127.0.0.1", port);
    let connection = connect(&mut engine, &target);
    let query = engine
        .execute(connection, "SELECT 1".into(), QueryOptions::default())
        .unwrap();
    let mut failure = None;
    wait(&mut engine, Duration::from_secs(5), |event| match event {
        Event::QueryFailed {
            query: id, error, ..
        } if id == query => {
            failure = Some(error.kind);
            None
        }
        Event::Disconnected { connection: id } if id == connection => Some(()),
        _ => None,
    })
    .expect("a lost session must not stay connected");
    assert_eq!(failure, Some(ErrorKind::Disconnected));
}
