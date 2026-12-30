use choscordb_driver_api::NosqlEngine;
use choscordb_sql_language::*;

const CQL: SqlDialect = SqlDialect::Cql;

fn statements(sql: &str) -> Vec<&str> {
    statement_ranges(sql, CQL)
        .into_iter()
        .map(|range| &sql[range])
        .collect()
}

#[test]
fn a_batch_and_a_function_body_stay_in_one_statement() {
    let batch = "BEGIN UNLOGGED BATCH INSERT INTO t (a) VALUES (1); DELETE FROM t WHERE a = 2; APPLY BATCH;";
    let function = "CREATE FUNCTION f (a int) RETURNS NULL ON NULL INPUT RETURNS int LANGUAGE java AS $$ return a; $$;";
    let script = format!("{batch}\n// one; two\nSELECT * FROM t;\n{function}");
    let found = statements(&script);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].ends_with("APPLY BATCH;"));
    assert!(found[1].ends_with("SELECT * FROM t;"));
    assert!(found[2].contains("return a;"));
    assert_eq!(statements("BEGIN; SELECT 1;").len(), 2);
}

#[test]
fn a_dangerous_statement_needs_a_confirmation() {
    for ordinary in [
        "SELECT tags['a'] FROM t WHERE id = 1 ALLOW FILTERING",
        "INSERT INTO t (a, m) VALUES (1, {'a': 1}) IF NOT EXISTS",
        "UPDATE t USING TTL 60 SET a = 1 WHERE id = 1 IF a = 2",
        "BEGIN BATCH INSERT INTO t (a) VALUES (1); APPLY BATCH",
        "DESCRIBE KEYSPACES",
        "CONSISTENCY QUORUM",
        "USE shop",
    ] {
        assert_eq!(classify(ordinary, CQL), Safety::Ordinary, "{ordinary}");
    }
    for dangerous in [
        "DROP TABLE t",
        "TRUNCATE t",
        "ALTER TABLE t DROP a",
        "GRANT SELECT ON t TO a",
        "DELETE FROM t",
        "SELECT 1; TRUNCATE t",
        "SELECT 'open",
    ] {
        assert_eq!(
            classify(dangerous, CQL),
            Safety::ConfirmationRequired,
            "{dangerous}"
        );
    }
    assert!(reads_only("SELECT * FROM t; DESCRIBE t", CQL));
    assert!(reads_only("LIST ROLES", CQL));
    for writes in [
        "USE shop",
        "INSERT INTO t (a) VALUES (1)",
        "BEGIN BATCH APPLY BATCH",
    ] {
        assert!(!reads_only(writes, CQL), "{writes}");
    }
}

#[test]
fn a_row_limit_goes_where_cql_accepts_it() {
    for (sql, limited) in [
        ("SELECT * FROM t", "SELECT * FROM t LIMIT 10"),
        (
            "SELECT * FROM t WHERE a = 1 ALLOW FILTERING;",
            "SELECT * FROM t WHERE a = 1 LIMIT 10 ALLOW FILTERING;",
        ),
        (
            "SELECT * FROM t PER PARTITION LIMIT 200",
            "SELECT * FROM t PER PARTITION LIMIT 200 LIMIT 10",
        ),
        (
            "SELECT * FROM t PER PARTITION LIMIT 2 LIMIT 500",
            "SELECT * FROM t PER PARTITION LIMIT 2 LIMIT 10",
        ),
        ("SELECT * FROM t LIMIT 5", "SELECT * FROM t LIMIT 5"),
        (
            "UPDATE t SET a = 1 WHERE b = 2",
            "UPDATE t SET a = 1 WHERE b = 2",
        ),
    ] {
        assert_eq!(apply_row_limit(sql, 10, CQL).sql, limited);
    }
}

#[test]
fn a_plain_select_and_a_consistency_command_are_recognised() {
    for plain in ["SELECT * FROM t", "select a, \"AS\" from ks.t where b = 1;"] {
        assert!(cql_plain_select(plain), "{plain}");
    }
    for other in [
        "SELECT a AS b FROM t",
        "SELECT count(*) FROM t",
        "SELECT DISTINCT a FROM t",
        "SELECT JSON a FROM t",
        "SELECT a FROM t GROUP BY a",
        "INSERT INTO t (a) VALUES (1)",
        "",
    ] {
        assert!(!cql_plain_select(other), "{other}");
    }
    assert_eq!(cql_consistency("consistency Quorum;"), Some("Quorum"));
    assert_eq!(cql_consistency("CONSISTENCY"), Some(""));
    assert_eq!(cql_consistency("CONSISTENCY a b"), None);
}

#[test]
fn a_typed_value_is_checked_before_it_goes_to_the_server() {
    let engine = NosqlEngine::Cassandra;
    for (kind, valid, invalid) in [
        ("tinyint", "-128", "128"),
        ("varint", "123456789012345678901234567890", "1.5"),
        ("blob", "0x00FF", "00ff"),
        ("uuid", "123e4567-e89b-12d3-a456-426614174000", "1' OR '1"),
        ("inet", "::1", "localhost"),
        ("duration", "-1mo2d3h4ms", "1 hour"),
        ("date", "2024-01-31", "31.01.2024"),
        ("time", "15:30:00.123456789", "3 pm"),
        (
            "timestamp",
            "2024-01-31 15:30:00.250+07:00",
            "2024-01-31'; DROP TABLE t",
        ),
        ("list<int>", "[1]", "1"),
    ] {
        assert!(parse_nosql_value(engine, kind, valid).is_ok(), "{kind}");
        let error = parse_nosql_value(engine, kind, invalid).unwrap_err();
        assert!(error.starts_with("Enter"), "{kind}: {error}");
    }
}
