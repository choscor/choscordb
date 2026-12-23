use choscordb_sql_language::*;

const DIALECT: SqlDialect = SqlDialect::ClickHouse;

fn limited(sql: &str, limit: u32) -> (String, Option<u32>) {
    let result = apply_row_limit(sql, limit, DIALECT);
    (result.sql, result.applied)
}

#[test]
fn quotes_comments_and_heredocs_hide_semicolons() {
    for (sql, count) in [
        (r"SELECT 'a\';b', 'c'';d'; SELECT 2", 2),
        (r#"SELECT 1 AS "a\";b"; SELECT 1 AS `c\`;d`"#, 2),
        ("SELECT 1 # note; still a note\n; SELECT 2", 2),
        ("SELECT 1 #! note;\n; SELECT 2", 2),
        ("SELECT 1 /* a /* b; */ c; */; SELECT 2", 2),
        ("SELECT $tag$ a; $$ b; $tag$; SELECT $$;$$", 2),
        ("SELECT [1, 2][1]; SELECT ['a;]']", 2),
        ("SELECT 1 -- a;\n; SELECT 2", 2),
    ] {
        assert_eq!(statement_ranges(sql, DIALECT).len(), count, "{sql}");
        let chunk = split_script(sql, DIALECT, ";", true).unwrap();
        assert_eq!(chunk.statements.len(), count, "{sql}");
        assert!(reads_only(sql, DIALECT), "{sql}");
    }
}

#[test]
fn queries_read_only_and_need_no_confirmation() {
    for sql in [
        "SELECT count() FROM t FINAL PREWHERE a = 1 LIMIT 1 BY b SETTINGS max_threads = 1",
        "SELECT comment, truncate(x) FROM system.columns",
        "SELECT * REPLACE (a + 1 AS a) EXCEPT (b) FROM t",
        "WITH 1 AS x SELECT arrayMap(v -> v + x, [1, 2])",
        "FROM t SELECT a",
        "EXISTS TABLE t",
        "DESCRIBE TABLE t",
        "DESC t",
        "SHOW CREATE TABLE t",
        "SHOW TABLES FROM system LIKE 'q%'",
        "EXPLAIN PIPELINE SELECT 1",
        "EXPLAIN SELECT 1 FORMAT JSON",
    ] {
        assert!(reads_only(sql, DIALECT), "{sql}");
        assert_eq!(classify(sql, DIALECT), Safety::Ordinary, "{sql}");
    }
}

#[test]
fn other_statements_are_not_read_only() {
    for sql in [
        "INSERT INTO t VALUES (1)",
        "WITH 1 AS x INSERT INTO t SELECT x",
        "EXPLAIN ANALYZE INSERT INTO t SELECT 1",
        "SELECT 1 PARALLEL WITH TRUNCATE TABLE t",
        "SELECT * FROM t INTO OUTFILE 'a.csv'",
        "OPTIMIZE TABLE t FINAL",
        "SYSTEM RELOAD CONFIG",
        "KILL QUERY WHERE 1",
        "DETACH TABLE t",
        "ATTACH TABLE t",
        "EXCHANGE TABLES a AND b",
        "BACKUP TABLE t TO Disk('d', 'b')",
        "RESTORE TABLE t FROM Disk('d', 'b')",
        "RENAME TABLE a TO b",
        "USE system",
        "SET readonly = 0",
        "ALTER TABLE t ADD COLUMN a Int8",
        "CREATE VIEW v AS SELECT 1",
        "SELECT 1; DROP TABLE t",
        "SELECT 'open",
        "",
    ] {
        assert!(!reads_only(sql, DIALECT), "{sql}");
    }
}

#[test]
fn changes_that_can_lose_data_need_a_confirmation() {
    for sql in [
        "DROP TABLE t",
        "TRUNCATE TABLE t",
        "DELETE FROM t WHERE 1",
        "DELETE FROM t WHERE true AND 1 = 1",
        "ALTER TABLE t DELETE WHERE 1",
        "ALTER TABLE t UPDATE a = 1 WHERE 'x' = 'x' SETTINGS mutations_sync = 1",
        "ALTER TABLE t DELETE WHERE id = 1, UPDATE a = 1 WHERE 1",
        "ALTER TABLE t DROP COLUMN a",
        "ALTER TABLE t DROP PARTITION 202601",
        "ALTER TABLE t CLEAR COLUMN a",
        "ALTER TABLE t MODIFY TTL d + INTERVAL 1 DAY",
        "ALTER TABLE t REPLACE PARTITION 1 FROM u",
        "CREATE OR REPLACE TABLE t (a Int8) ENGINE = Memory",
        "OPTIMIZE TABLE t FINAL",
        "SYSTEM SHUTDOWN",
        "KILL QUERY WHERE user = 'a'",
        "RENAME TABLE a TO b",
        "EXCHANGE TABLES a AND b",
        "DETACH TABLE t PERMANENTLY",
        "RESTORE TABLE t FROM Disk('d', 'b')",
        "GRANT ALL ON *.* TO a",
        "CREATE TABLE a (x Int8) PARALLEL WITH DROP TABLE b",
        "SELECT (1",
    ] {
        assert_eq!(
            classify(sql, DIALECT),
            Safety::ConfirmationRequired,
            "{sql}"
        );
    }
    for sql in [
        "INSERT INTO t (a) VALUES (1)",
        "INSERT INTO t SELECT * FROM u SETTINGS max_threads = 1",
        "DELETE FROM t WHERE id = 1",
        r#"DELETE FROM t WHERE "id" = 1"#,
        "UPDATE t SET a = 1 WHERE id IN (1, 2)",
        "ALTER TABLE t UPDATE a = replace(a, 'x', 'y') WHERE id = 1",
        "ALTER TABLE t ADD COLUMN a Array(String) DEFAULT []",
        "CREATE TABLE t (a UInt64) ENGINE = MergeTree ORDER BY a",
        "CREATE OR REPLACE VIEW v AS SELECT 1",
        "SET max_threads = 1",
        "USE system",
    ] {
        assert_eq!(classify(sql, DIALECT), Safety::Ordinary, "{sql}");
    }
}

#[test]
fn a_row_limit_goes_before_the_output_clauses() {
    for (sql, expected) in [
        (
            "SELECT * FROM numbers(9)",
            "SELECT * FROM numbers(9) LIMIT 5",
        ),
        ("FROM t SELECT a;", "FROM t SELECT a LIMIT 5;"),
        (
            "SELECT 1 SETTINGS max_threads = 1 FORMAT CSV",
            "SELECT 1 LIMIT 5 SETTINGS max_threads = 1 FORMAT CSV",
        ),
        (
            "SELECT 1 FORMAT CSV SETTINGS max_threads = 1",
            "SELECT 1 LIMIT 5 FORMAT CSV SETTINGS max_threads = 1",
        ),
        (
            "SELECT 1 INTO OUTFILE 'a' FORMAT CSV",
            "SELECT 1 LIMIT 5 INTO OUTFILE 'a' FORMAT CSV",
        ),
        (
            "SELECT * FROM t LIMIT 1 BY id",
            "SELECT * FROM t LIMIT 1 BY id LIMIT 5",
        ),
        (
            "SELECT * FROM t LIMIT 1 OFFSET 2 BY id SETTINGS a = 1",
            "SELECT * FROM t LIMIT 1 OFFSET 2 BY id LIMIT 5 SETTINGS a = 1",
        ),
        (
            "SELECT * FROM t LIMIT 1 BY id OFFSET 3",
            "SELECT * FROM t LIMIT 1 BY id LIMIT 5 OFFSET 3",
        ),
        (
            "SELECT * EXCEPT (a) FROM t ORDER BY b",
            "SELECT * EXCEPT (a) FROM t ORDER BY b LIMIT 5",
        ),
        (
            "SELECT format, offset FROM t -- end",
            "SELECT format, offset FROM t LIMIT 5 -- end",
        ),
        ("SELECT * FROM t LIMIT 900", "SELECT * FROM t LIMIT 5"),
        (
            "SELECT * FROM t LIMIT 9 BY id LIMIT 2, 900 SETTINGS a = 1",
            "SELECT * FROM t LIMIT 9 BY id LIMIT 2, 5 SETTINGS a = 1",
        ),
    ] {
        assert_eq!(limited(sql, 5), (expected.into(), Some(5)), "{sql}");
    }
}

#[test]
fn statements_with_their_own_bound_or_shape_stay_unchanged() {
    for sql in [
        "SELECT * FROM t LIMIT 3",
        "SELECT * FROM t LIMIT 1 BY id LIMIT 3 FORMAT CSV",
        "SELECT * FROM t LIMIT 3 WITH TIES",
        "SELECT * FROM t LIMIT -900",
        "SELECT 1 UNION ALL SELECT 2",
        "SELECT 1 EXCEPT (SELECT 2)",
        "SELECT 1 INTERSECT DISTINCT SELECT 2",
        "SELECT * FROM t FETCH FIRST 900 ROWS ONLY",
        "WITH 1 AS x INSERT INTO t SELECT x",
        "SHOW TABLES",
        "DESCRIBE t",
        "EXPLAIN SELECT 1",
    ] {
        assert_eq!(limited(sql, 5), (sql.into(), None), "{sql}");
    }
}

#[test]
fn formatting_keeps_the_tokens_of_a_statement() {
    let options = FormatOptions {
        indent: 2,
        uppercase_keywords: true,
    };
    for sql in [
        r"select 'a\'b', $t$ x  y $t$ from t # note",
        "select [1, 2][1], arrayMap(x -> x + 1, a) from t limit 1 by b settings c = 1",
    ] {
        let formatted = format_sql(sql, DIALECT, options, FormatStyle::Pretty).unwrap();
        assert_eq!(
            format_sql(&formatted, DIALECT, options, FormatStyle::Pretty).unwrap(),
            formatted
        );
    }
}
