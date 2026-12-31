use choscordb_sql_language::{SqlDialect, explained_statement, reads_only};

#[test]
fn queries_and_transaction_control_read_only() {
    for sql in [
        "SELECT * FROM t",
        "with x as (select 1) select * from x;",
        "SHOW TABLES",
        "EXPLAIN SELECT 1",
        "DESCRIBE t",
        "VALUES (1), (2)",
        "BEGIN; SELECT 1; COMMIT;",
        "-- note\nSELECT 'DELETE FROM t'",
        "SELECT \"update\" FROM t",
    ] {
        assert!(reads_only(sql, SqlDialect::Standard), "{sql}");
    }
}

#[test]
fn writes_and_unknown_statements_are_not_read_only() {
    for sql in [
        "INSERT INTO t VALUES (1)",
        "update t set a = 1",
        "DELETE FROM t",
        "WITH x AS (DELETE FROM t RETURNING *) SELECT * FROM x",
        "SELECT * INTO copy FROM t",
        "SELECT * FROM t FOR UPDATE",
        "CREATE TABLE t (a int)",
        "DROP TABLE t",
        "SELECT 1; DELETE FROM t",
        "PRAGMA journal_mode = WAL",
        "SET search_path = x",
        "CALL refresh()",
        "EXPLAIN ANALYZE DELETE FROM t",
        "SELECT 'unterminated",
        "",
    ] {
        assert!(!reads_only(sql, SqlDialect::Standard), "{sql}");
    }
}

#[test]
fn mysql_comments_and_quotes_follow_the_mode() {
    let mode = SqlDialect::mysql();
    assert!(reads_only("# note\nSELECT `delete` FROM t", mode));
    assert!(!reads_only("# note\nDELETE FROM t", mode));
    assert!(reads_only("SELECT /* note */ 1", mode));
    assert!(!reads_only("SELECT /*! 1 INTO OUTFILE '/tmp/x' */ 1", mode));
}

#[test]
fn duckdb_shorthand_queries_read_without_a_confirmation() {
    use choscordb_sql_language::{Safety, classify};
    for sql in [
        "FROM t",
        "FROM t SELECT * REPLACE (a + 1 AS a) WHERE a > 1;",
        "SUMMARIZE t",
        "PIVOT t ON city USING sum(amount)",
    ] {
        assert!(reads_only(sql, SqlDialect::Duckdb), "{sql}");
        assert_eq!(classify(sql, SqlDialect::Duckdb), Safety::Ordinary, "{sql}");
        assert!(!reads_only(sql, SqlDialect::Standard), "{sql}");
    }
    for sql in [
        "COPY t TO 'out.csv'",
        "ATTACH 'other.duckdb'",
        "INSTALL spatial",
        "FROM t; DROP TABLE t",
    ] {
        assert!(!reads_only(sql, SqlDialect::Duckdb), "{sql}");
        assert_eq!(
            classify(sql, SqlDialect::Duckdb),
            Safety::ConfirmationRequired,
            "{sql}"
        );
    }
}

#[test]
fn an_explain_names_the_statement_that_it_explains() {
    for (sql, explained) in [
        ("EXPLAIN SELECT 1", Some("SELECT 1")),
        ("explain analyze FROM t", Some("FROM t")),
        (
            "/* plan */ EXPLAIN (ANALYZE, FORMAT json) COPY t TO 'a'",
            Some("COPY t TO 'a'"),
        ),
        ("EXPLAIN", None),
        ("SELECT 1", None),
    ] {
        assert_eq!(
            explained_statement(sql, SqlDialect::Duckdb),
            explained,
            "{sql}"
        );
    }
}

#[test]
fn queries_that_change_something_on_the_server_are_not_read_only() {
    let mysql = SqlDialect::mysql();
    for (dialect, sql) in [
        (SqlDialect::Oracle, "SELECT ids.NEXTVAL FROM dual"),
        (SqlDialect::Oracle, "SELECT ids . \"NEXTVAL\" FROM dual"),
        (
            SqlDialect::Oracle,
            "WITH FUNCTION f RETURN NUMBER IS BEGIN RETURN 1; END; SELECT f FROM dual",
        ),
        (SqlDialect::Standard, "SELECT nextval('ids')"),
        (SqlDialect::SqlServer, "SELECT NEXT VALUE FOR ids"),
        (mysql, "SELECT next value for ids"),
        (mysql, "SELECT setval(ids, 9)"),
        (mysql, "SELECT asynchronous_connection_failover_reset()"),
        (mysql, "SELECT INNODB_REDO_LOG_ARCHIVE_START ('a', 'b')"),
        (mysql, "SELECT keyring_key_remove('key')"),
        (SqlDialect::ClickHouse, "SELECT generateSerialID('ids')"),
        (
            SqlDialect::ClickHouse,
            "SELECT * FROM queue SETTINGS stream_like_engine_allow_direct_select = 1",
        ),
    ] {
        assert!(!reads_only(sql, dialect), "{sql}");
    }
    for (dialect, sql) in [
        (SqlDialect::Oracle, "SELECT ids.CURRVAL FROM dual"),
        (SqlDialect::Oracle, "SELECT total(price) FROM orders"),
        (SqlDialect::Standard, "SELECT nextval FROM stats"),
        (mysql, "SELECT innodb_pages FROM stats"),
        (mysql, "SELECT total(price) FROM orders"),
    ] {
        assert!(reads_only(sql, dialect), "{sql}");
    }
}
