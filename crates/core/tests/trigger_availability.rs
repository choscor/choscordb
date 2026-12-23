use choscordb_core::has_triggers;

#[test]
fn only_clickhouse_has_no_triggers() {
    for driver in [
        "sqlite", "postgres", "mysql", "mariadb", "oracle", "duckdb", "",
    ] {
        assert!(has_triggers(driver), "{driver}");
    }
    assert!(!has_triggers("clickhouse"));
}
