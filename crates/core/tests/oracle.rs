mod measured_plan;

use choscordb_core::{ConnectionProfile, Engine, Event, ProfileConfiguration};
use choscordb_driver_api::{OracleService, PageSize, QueryOptions, SearchScope, Secret, TlsMode};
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
    let value = std::env::var("CHOSCORDB_TEST_ORACLE").expect(
        "CHOSCORDB_TEST_ORACLE must name a disposable fixture as user/password@host:port/service",
    );
    let (credentials, address) = value.split_once('@').expect("user/password@address");
    let (user, password) = credentials.split_once('/').expect("user/password");
    let (endpoint, service) = address.split_once('/').expect("host:port/service");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    Fixture {
        configuration: ProfileConfiguration::Oracle {
            proxy: None,
            ssh: None,
            host: host.into(),
            port: port.parse().expect("fixture port"),
            service: OracleService::ServiceName(service.into()),
            user: user.into(),
            tls: TlsMode::Disable,
        },
        password: Secret::new(password),
    }
}

fn profile(configuration: ProfileConfiguration) -> ConnectionProfile {
    ConnectionProfile {
        id: "oracle-fixture".into(),
        name: "Oracle fixture".into(),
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
                panic!("Oracle fixture operation failed: {error}")
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Oracle engine event"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires a disposable Oracle server named by CHOSCORDB_TEST_ORACLE"]
fn oracle_profile_connects_and_streams_rows_through_engine() {
    let fixture = fixture();
    assert_eq!(fixture.configuration.driver_id(), "oracle");
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_oracle::OracleDriver)],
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
            "SELECT 'hello' AS greeting FROM dual UNION ALL SELECT 'goodbye' FROM dual".into(),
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
        ["GREETING"]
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
#[ignore = "requires a disposable Oracle server named by CHOSCORDB_TEST_ORACLE"]
fn oracle_profile_with_an_unknown_sid_fails_with_a_typed_error() {
    let fixture = fixture();
    let ProfileConfiguration::Oracle {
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
        vec![Arc::new(choscordb_driver_oracle::OracleDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(
            profile(ProfileConfiguration::Oracle {
                proxy,
                ssh,
                host,
                port,
                service: OracleService::Sid("CHOSCORDB_NO_SUCH_SID".into()),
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
                panic!("an unknown SID must not connect")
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
#[ignore = "requires a disposable Oracle database named by CHOSCORDB_TEST_ORACLE, with SELECT_CATALOG_ROLE"]
fn a_measured_plan_times_each_step_and_a_stop_keeps_the_connection() {
    let fixture = fixture();
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_oracle::OracleDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(profile(fixture.configuration), Some(fixture.password))
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    let numbers = "(SELECT LEVEL AS n FROM dual CONNECT BY LEVEL <= 3000)";
    let quick = format!(
        "SELECT MOD(n, 3) AS k, COUNT(*) AS c FROM {numbers} GROUP BY MOD(n, 3) ORDER BY c"
    );
    let slow = format!(
        "SELECT COUNT(*) FROM {numbers} a, {numbers} b, {numbers} c WHERE MOD(a.n * b.n + c.n, 7) = 8"
    );
    measured_plan::times_each_step_and_a_stop_keeps_the_connection(
        &mut engine,
        connection,
        SqlDialect::Oracle,
        (&quick, &slow),
    );
}

#[test]
#[ignore = "requires a disposable Oracle server named by CHOSCORDB_TEST_ORACLE"]
fn a_data_search_reads_each_type_and_opens_each_match() {
    let fixture = fixture();
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_oracle::OracleDriver)],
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
        "BEGIN EXECUTE IMMEDIATE 'DROP TABLE search_typed'; EXCEPTION WHEN OTHERS THEN NULL; END;",
        "CREATE TABLE search_typed (id NUMBER(9) PRIMARY KEY, small NUMBER(4), amount NUMBER(9,2), day DATE, moment TIMESTAMP(0), doc CLOB, raw_data RAW(9), title NVARCHAR2(40))",
        "INSERT INTO search_typed VALUES (1, 42, 42.5, DATE '2042-01-01', TIMESTAMP '2042-01-01 00:00:00', 'doc 42', HEXTORAW('42'), 'Room_42''s')",
    ] {
        statement(&mut engine, connection, sql);
    }
    let scope = SearchScope {
        schema: None,
        table: Some("SEARCH_TYPED".into()),
    };
    let cases = [
        Case(Contains, "42", "AMOUNT DAY DOC MOMENT SMALL TITLE"),
        Case(Exact, "doc 42", "DOC"),
        Case(Contains, "ROOM_42", "TITLE"),
        Case(Exact, "42", "SMALL"),
        Case(Exact, "42.5", "AMOUNT"),
        Case(Exact, "Room_42's", "TITLE"),
        Case(Exact, "99999999999999999999", ""),
    ];
    check(&mut engine, connection, scope, &cases);
}
