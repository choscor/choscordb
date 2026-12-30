mod measured_plan;

use choscordb_core::{ConnectionProfile, Engine, Event, ProfileConfiguration};
use choscordb_driver_api::{PageSize, QueryOptions, SearchScope, Secret, TlsMode};
use choscordb_sql_language::SqlDialect;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[path = "support/search.rs"]
mod search;
#[path = "support/search_columns.rs"]
mod search_columns;
use choscordb_core::SearchMode::{Contains, Exact};
use search_columns::{Case, check, statement};

struct Fixture {
    configuration: ProfileConfiguration,
    password: Secret,
}

fn fixture() -> Fixture {
    let value = std::env::var("CHOSCORDB_TEST_SQLSERVER").expect(
        "CHOSCORDB_TEST_SQLSERVER must name a disposable fixture as user/password@host:port/database",
    );
    let (credentials, address) = value.split_once('@').expect("user/password@address");
    let (user, password) = credentials.split_once('/').expect("user/password");
    let (endpoint, database) = address.split_once('/').expect("host:port/database");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    Fixture {
        configuration: ProfileConfiguration::SqlServer {
            proxy: None,
            ssh: None,
            host: host.into(),
            port: port.parse().expect("fixture port"),
            database: database.into(),
            user: user.into(),
            tls: TlsMode::Prefer,
        },
        password: Secret::new(password),
    }
}

fn profile(configuration: ProfileConfiguration) -> ConnectionProfile {
    ConnectionProfile {
        id: "sqlserver-fixture".into(),
        name: "SQL Server fixture".into(),
        group_id: None,
        credential_ref: None,
        proxy_credential_ref: None,
        ssh_jump_credential_refs: Default::default(),
        ssh_jump_private_key_refs: Default::default(),
        environment: Default::default(),
        environment_label: None,
        color: Default::default(),
        safety: Default::default(),
        tls_credential_ref: None,
        ssh_credential_ref: None,
        ssh_private_key_ref: None,
        configuration,
        row_limit: 0,
        assistant: Default::default(),
    }
}

fn until(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(event) = engine.try_event() {
            if predicate(&event) {
                return event;
            }
            if let Event::ConnectionFailed { error, .. } | Event::QueryFailed { error, .. } = &event
            {
                panic!("SQL Server fixture operation failed: {error}")
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for SQL Server engine event"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires a disposable SQL Server named by CHOSCORDB_TEST_SQLSERVER"]
fn sqlserver_profile_connects_and_streams_rows_through_engine() {
    let fixture = fixture();
    assert_eq!(fixture.configuration.driver_id(), "sqlserver");
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_mssql::SqlServerDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(profile(fixture.configuration), Some(fixture.password))
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    let query = engine
        .execute(
            connection,
            "SELECT 'hello' AS greeting UNION ALL SELECT 'goodbye'".into(),
            QueryOptions {
                page_size: PageSize::new(100).unwrap(),
                ..QueryOptions::default()
            },
        )
        .unwrap();
    let Event::Schema { columns, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Schema { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(
        columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["greeting"]
    );
    engine.fetch_page(query).unwrap();
    let Event::Page { page, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Page { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(
        page.rows,
        vec![
            vec![choscordb_driver_api::Value::Text("hello".into())],
            vec![choscordb_driver_api::Value::Text("goodbye".into())],
        ]
    );
    assert!(!page.has_more);
    engine.disconnect(connection).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Disconnected { connection: id } if *id == connection)
            || matches!(event, Event::QueryFailed { query: id, error }
                if *id == query && error.kind == choscordb_driver_api::ErrorKind::Disconnected)
    });
}

#[test]
#[ignore = "requires a disposable SQL Server named by CHOSCORDB_TEST_SQLSERVER"]
fn sqlserver_profile_with_an_unknown_database_fails_with_a_typed_error() {
    let fixture = fixture();
    let ProfileConfiguration::SqlServer {
        proxy,
        ssh,
        host,
        port,
        user,
        tls,
        ..
    } = fixture.configuration
    else {
        unreachable!()
    };
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_mssql::SqlServerDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(
            profile(ProfileConfiguration::SqlServer {
                proxy,
                ssh,
                host,
                port,
                database: "choscordb_no_such_database".into(),
                user,
                tls,
            }),
            Some(fixture.password),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match engine.try_event() {
            Some(Event::ConnectionFailed { error, .. }) => {
                assert!(!error.message.is_empty());
                break;
            }
            Some(Event::Connected { connection: id, .. }) if id == connection => {
                panic!("an unknown database must not connect")
            }
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the failure"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires a disposable SQL Server named by CHOSCORDB_TEST_SQLSERVER"]
fn a_measured_plan_times_each_step_and_a_stop_keeps_the_connection() {
    let fixture = fixture();
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_mssql::SqlServerDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(profile(fixture.configuration), Some(fixture.password))
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    let numbers = "SELECT TOP (20000) ROW_NUMBER() OVER (ORDER BY (SELECT 1)) AS n FROM sys.all_columns a CROSS JOIN sys.all_columns b";
    let quick =
        format!("SELECT n % 3 AS k, COUNT(*) AS c FROM ({numbers}) t GROUP BY n % 3 ORDER BY c");
    let slow = "SELECT COUNT_BIG(*) FROM sys.all_columns a CROSS JOIN sys.all_columns b CROSS JOIN sys.all_columns c WHERE a.name + b.name + c.name LIKE '%choscordb%'";
    let plan = measured_plan::times_each_step_and_a_stop_keeps_the_connection(
        &mut engine,
        connection,
        SqlDialect::SqlServer,
        (&quick, slow),
    );
    assert!(
        plan.summary
            .ends_with("SQL Server measures in whole milliseconds."),
        "{plan:?}"
    );
    let query = engine
        .execute(
            connection,
            "SELECT 1 AS one".into(),
            QueryOptions::default(),
        )
        .unwrap();
    let Event::Schema { columns, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Schema { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(columns.len(), 1);
    assert_eq!(columns[0].name, "one");
}

#[test]
#[ignore = "requires a disposable SQL Server named by CHOSCORDB_TEST_SQLSERVER"]
fn a_data_search_reads_each_type_and_opens_each_match() {
    let fixture = fixture();
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_mssql::SqlServerDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(profile(fixture.configuration), Some(fixture.password))
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    for sql in [
        "DROP TABLE IF EXISTS dbo.search_typed",
        "CREATE TABLE dbo.search_typed (id int PRIMARY KEY, small smallint, amount decimal(9,2), code uniqueidentifier, day date, moment datetime2(0), doc xml, old_note text COLLATE Latin1_General_100_CI_AS, raw varbinary(9), title nvarchar(max), short varchar(20))",
        "INSERT INTO dbo.search_typed VALUES (1, 42, 42.50, '00000000-0000-0000-0000-000000000042', '2042-01-01', '2042-01-01 00:00:00', '<a>42</a>', 'old 42', 0x42, N'Room_42''s [é]', 's42')",
    ] {
        statement(&mut engine, connection, sql);
    }
    let scope = SearchScope {
        schema: Some("dbo".into()),
        table: Some("search_typed".into()),
    };
    let cases = [
        Case(
            Contains,
            "42",
            "amount code day doc moment old_note short small title",
        ),
        Case(Contains, "[é]", "title"),
        Case(Exact, "00000000-0000-0000-0000-000000000042", "code"),
        Case(Exact, "2042-01-01", "day"),
        Case(Contains, "ROOM_42", "title"),
        Case(Exact, "42", "small"),
        Case(Exact, "42.5", "amount"),
        Case(Exact, "Room_42's", ""),
        Case(Exact, "Room_42's [é]", "title"),
        Case(Exact, "99999999999999999999", ""),
    ];
    check(&mut engine, connection, scope, &cases);
}
