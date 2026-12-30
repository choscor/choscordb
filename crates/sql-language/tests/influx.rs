use choscordb_driver_api::NosqlEngine;
use choscordb_sql_language::{
    InfluxStatement, NosqlAction, Safety, SqlDialect, classify, needs_influxql, nosql_action,
    parse_influx,
};

fn drop_of(database: Option<&str>, measurement: &str) -> InfluxStatement {
    InfluxStatement::Drop {
        database: database.map(Into::into),
        measurement: measurement.into(),
    }
}

#[test]
fn statements_that_the_server_cannot_read_are_recognized() {
    assert_eq!(
        parse_influx("use \"my \\\"db\\\"\";"),
        InfluxStatement::Use("my \"db\"".into())
    );
    assert_eq!(
        parse_influx("INSERT cpu,host=a value=1 10"),
        InfluxStatement::Insert("cpu,host=a value=1 10".into())
    );
    assert_eq!(parse_influx("DROP MEASUREMENT cpu"), drop_of(None, "cpu"));
    assert_eq!(
        parse_influx("DROP MEASUREMENT \"shop\"..\"a b\";"),
        drop_of(Some("shop"), "a b")
    );
    assert_eq!(
        parse_influx("DELETE FROM \"shop\"..\"cpu\" WHERE time < 5"),
        InfluxStatement::Delete {
            database: Some("shop".into()),
            statement: "DELETE FROM \"cpu\" WHERE time < 5".into()
        }
    );
    assert_eq!(parse_influx("SELECT * FROM cpu"), InfluxStatement::Query);
}

#[test]
fn only_influxql_statements_leave_sql() {
    assert!(needs_influxql("SHOW TAG KEYS"));
    assert!(needs_influxql("SELECT * FROM \"shop\"..\"cpu\""));
    assert!(!needs_influxql("SHOW TABLES"));
    assert!(!needs_influxql("SELECT a.b FROM cpu a WHERE c = '..'"));
}

#[test]
fn dangerous_statements_ask_first() {
    let class = |text| classify(text, SqlDialect::InfluxQl);
    assert_eq!(class("SELECT * FROM cpu"), Safety::Ordinary);
    assert_eq!(class("INSERT cpu value=1"), Safety::Ordinary);
    assert_ne!(class("DROP MEASUREMENT cpu"), Safety::Ordinary);
    assert_ne!(class("DELETE FROM cpu"), Safety::Ordinary);
}

#[test]
fn an_action_names_the_database_and_the_measurement() {
    let target = ["shop".to_owned(), "a \"b\"".to_owned()];
    let action = |action| nosql_action(NosqlEngine::InfluxDb, action, false, &target);
    assert_eq!(
        action(NosqlAction::Drop).unwrap(),
        "DROP MEASUREMENT \"shop\"..\"a \\\"b\\\"\";"
    );
    assert!(action(NosqlAction::Rename("x")).is_err());
}
