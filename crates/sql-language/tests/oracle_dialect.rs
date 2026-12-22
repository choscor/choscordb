use choscordb_sql_language::*;

const ORACLE: SqlDialect = SqlDialect::Oracle;

fn texts(sql: &str) -> Vec<&str> {
    statement_ranges(sql, ORACLE)
        .into_iter()
        .map(|range| &sql[range])
        .collect()
}

#[test]
fn plsql_blocks_keep_inner_semicolons_and_end_at_a_slash_line() {
    let block =
        "DECLARE\n  n NUMBER := 1;\nBEGIN\n  n := n + 1;\n  IF n > 1 THEN NULL; END IF;\nEND;\n/";
    let sql = format!("{block}\nSELECT 1 FROM dual;\nBEGIN NULL; END;");
    assert_eq!(
        texts(&sql),
        [block, "SELECT 1 FROM dual;", "BEGIN NULL; END;"]
    );
}

#[test]
fn stored_program_units_are_plsql_units() {
    for create in [
        "CREATE PROCEDURE p AS BEGIN NULL; END;",
        "CREATE OR REPLACE FUNCTION f RETURN NUMBER AS BEGIN RETURN 1; END;",
        "CREATE OR REPLACE EDITIONABLE PACKAGE pkg AS PROCEDURE p; END pkg;",
        "CREATE OR REPLACE NONEDITIONABLE PACKAGE BODY pkg AS PROCEDURE p IS BEGIN NULL; END; END pkg;",
        "create or replace trigger trg before insert on t for each row begin :new.id := 1; end;",
        "CREATE TYPE pair AS OBJECT (a NUMBER, b NUMBER);",
        "CREATE OR REPLACE TYPE BODY pair AS MEMBER FUNCTION total RETURN NUMBER IS BEGIN RETURN a + b; END; END;",
        "CREATE LIBRARY lib AS '/tmp/lib.so';",
    ] {
        let sql = format!("{create}\n/\nSELECT 2 FROM dual;");
        assert_eq!(
            texts(&sql),
            [format!("{create}\n/").as_str(), "SELECT 2 FROM dual;"],
            "{create}"
        );
    }
    assert_eq!(
        texts("CREATE TABLE t (id NUMBER); CREATE VIEW v AS SELECT 1 x FROM dual;"),
        [
            "CREATE TABLE t (id NUMBER);",
            "CREATE VIEW v AS SELECT 1 x FROM dual;"
        ]
    );
}

#[test]
fn quotes_and_comments_never_split() {
    for quoted in [
        "q'[a;b]'",
        "Q'{a;b}'",
        "q'(a;b)'",
        "q'<a;b>'",
        "q'!it's;fine!'",
        "nq'[a;b]'",
        "'it''s;'",
    ] {
        let sql = format!("SELECT {quoted} FROM dual; SELECT 2 FROM dual;");
        assert_eq!(
            texts(&sql),
            [
                format!("SELECT {quoted} FROM dual;").as_str(),
                "SELECT 2 FROM dual;"
            ]
        );
    }
    assert_eq!(
        texts("SELECT \"a;b\" FROM t -- ;\n; /* ; */ SELECT 2 FROM dual"),
        [
            "SELECT \"a;b\" FROM t -- ;\n;",
            "/* ; */ SELECT 2 FROM dual"
        ]
    );
    assert_eq!(
        texts("/* /* */ SELECT 1 FROM dual; SELECT 2 FROM dual;").len(),
        2
    );
    assert_eq!(texts("SELECT `a;b` FROM dual").len(), 2);
    assert_eq!(texts("SELECT $a;b$ FROM dual").len(), 2);
    assert_eq!(texts("SELECT a#b FROM t; SELECT 2 FROM dual").len(), 2);
}

#[test]
fn a_slash_line_ends_a_plain_statement_and_division_does_not() {
    assert_eq!(
        texts("SELECT 4\n  /  \nSELECT 4 / 2 FROM dual\n/\n"),
        ["SELECT 4\n  /", "SELECT 4 / 2 FROM dual\n/"]
    );
    assert_eq!(
        texts("SELECT 1 FROM dual;\n/\nSELECT 2 FROM dual"),
        ["SELECT 1 FROM dual;", "SELECT 2 FROM dual"]
    );
    assert_eq!(
        texts("BEGIN\n  x := 4 / 2;\nEND;"),
        ["BEGIN\n  x := 4 / 2;\nEND;"]
    );
}

#[test]
fn the_current_statement_at_a_cursor_inside_a_plsql_block_is_the_block() {
    let sql = "SELECT 1 FROM dual;\nBEGIN\n  UPDATE t SET x = 1 WHERE id = 1;\n  COMMIT;\nEND;\n/\nSELECT 2 FROM dual;";
    let cursor = sql.find("COMMIT").unwrap();
    let range = execution_range(sql, cursor, None, ExecutionScope::Current, ORACLE).unwrap();
    assert_eq!(
        &sql[range],
        "BEGIN\n  UPDATE t SET x = 1 WHERE id = 1;\n  COMMIT;\nEND;\n/"
    );
    let all = execution_range(sql, 0, None, ExecutionScope::All, ORACLE).unwrap();
    assert_eq!(all, 0..sql.len());
}

#[test]
fn statement_plan_labels_each_oracle_unit() {
    let sql =
        "-- name: setup\nBEGIN\n  NULL;\nEND;\n/\nSELECT 1 FROM dual;\nSELECT q'[;]' FROM dual";
    let plan = statement_plan(sql, 0..sql.len(), ORACLE).unwrap();
    let labels: Vec<_> = plan
        .iter()
        .map(|statement| statement.label.as_str())
        .collect();
    assert_eq!(labels, ["setup", "Query 2", "Query 3"]);
    assert_eq!(
        &sql[plan[0].range.clone()],
        "-- name: setup\nBEGIN\n  NULL;\nEND;\n/"
    );
}

#[test]
fn script_split_strips_terminators_and_keeps_plsql_semicolons() {
    let sql = "CREATE TABLE t (id NUMBER);\nCREATE OR REPLACE PROCEDURE p AS\nBEGIN\n  INSERT INTO t VALUES (1);\nEND;\n/\nINSERT INTO t VALUES (q'[;]')\n/\nSELECT 1 FROM dual";
    let chunk = split_script(sql, ORACLE, ";", true).unwrap();
    let statements: Vec<_> = chunk
        .statements
        .iter()
        .map(|range| &sql[range.clone()])
        .collect();
    assert_eq!(
        statements,
        [
            "CREATE TABLE t (id NUMBER)",
            "CREATE OR REPLACE PROCEDURE p AS\nBEGIN\n  INSERT INTO t VALUES (1);\nEND;",
            "INSERT INTO t VALUES (q'[;]')",
            "SELECT 1 FROM dual",
        ]
    );
}

#[test]
fn script_split_holds_a_slash_at_the_end_of_a_partial_chunk() {
    let partial = "BEGIN NULL; END;\n/";
    let held = split_script(partial, ORACLE, ";", false).unwrap();
    assert!(held.statements.is_empty());
    assert_eq!(held.consumed, 0);
    let complete = split_script("BEGIN NULL; END;\n/\n", ORACLE, ";", false).unwrap();
    assert_eq!(complete.statements.len(), 1);
    let open = split_script("BEGIN NULL; END;", ORACLE, ";", false).unwrap();
    assert!(open.statements.is_empty());
    let at_end = split_script("BEGIN NULL; END;", ORACLE, ";", true).unwrap();
    assert_eq!(at_end.statements, vec![0..16]);
}

#[test]
fn oracle_classifier_confirms_plsql_and_destructive_statements() {
    for sql in [
        "BEGIN NULL; END;",
        "DECLARE n NUMBER; BEGIN n := 1; END;\n/",
        "CREATE OR REPLACE PROCEDURE p AS BEGIN NULL; END;",
        "MERGE INTO t USING s ON (t.id = s.id) WHEN MATCHED THEN UPDATE SET t.x = s.x",
        "TRUNCATE TABLE t",
        "ALTER TABLE t ADD c NUMBER",
        "GRANT SELECT ON t TO u",
        "REVOKE SELECT ON t FROM u",
        "FLASHBACK TABLE t TO BEFORE DROP",
        "PURGE RECYCLEBIN",
        "SELECT * FROM t WHERE id = 1 FOR UPDATE",
        "DROP TABLE t",
        "DELETE FROM t",
        "UPDATE t SET x = 1",
        "SELECT q'[unterminated FROM dual",
        "SELECT 1 FROM dual; DELETE FROM t",
    ] {
        assert_eq!(classify(sql, ORACLE), Safety::ConfirmationRequired, "{sql}");
    }
    for sql in [
        "SELECT 1 FROM dual",
        "SELECT 1 FROM dual;",
        "SELECT 1 FROM dual\n/",
        "SELECT 'DROP TABLE t' FROM dual",
        "DELETE FROM t WHERE id = 1",
        "UPDATE t SET x = 1 WHERE id = 2",
        "INSERT INTO t (a) VALUES (1)",
        "CREATE TABLE t (id NUMBER)",
        "COMMIT",
        "ROLLBACK",
    ] {
        assert_eq!(classify(sql, ORACLE), Safety::Ordinary, "{sql}");
    }
    assert_eq!(
        classify("ALTER TABLE t ADD c int", SqlDialect::Standard),
        Safety::Ordinary
    );
}

#[test]
fn oracle_reads_only_rejects_plsql() {
    assert!(reads_only("SELECT 1 FROM dual", ORACLE));
    assert!(reads_only("SELECT q'[DELETE]' FROM dual", ORACLE));
    assert!(!reads_only("BEGIN NULL; END;", ORACLE));
    assert!(!reads_only("DECLARE n NUMBER; BEGIN NULL; END;", ORACLE));
    assert!(reads_only("BEGIN", SqlDialect::Standard));
}

#[test]
fn oracle_row_limit_uses_fetch_first() {
    let limited = |sql: &str| apply_row_limit(sql, 100, ORACLE);
    assert_eq!(
        limited("SELECT * FROM t;").sql,
        "SELECT * FROM t FETCH FIRST 100 ROWS ONLY;"
    );
    assert_eq!(
        limited("SELECT * FROM t\n/").sql,
        "SELECT * FROM t FETCH FIRST 100 ROWS ONLY\n/"
    );
    assert_eq!(
        limited("SELECT a / 2 FROM t").sql,
        "SELECT a / 2 FROM t FETCH FIRST 100 ROWS ONLY"
    );
    for unchanged in [
        "SELECT * FROM t FETCH FIRST 5 ROWS ONLY",
        "SELECT * FROM t FOR UPDATE",
        "DELETE FROM t",
        "BEGIN NULL; END;",
    ] {
        assert_eq!(limited(unchanged).applied, None, "{unchanged}");
    }
}

#[test]
fn oracle_format_keeps_q_quotes_and_the_slash_line() {
    let sql = "select q'[a ; b]' x from dual\n/";
    let edit = format_edit(
        sql,
        0,
        0..0,
        ORACLE,
        FormatOptions {
            indent: 2,
            uppercase_keywords: true,
        },
        FormatStyle::Minify,
    )
    .unwrap();
    assert_eq!(edit.range, 0..sql.len() - 2);
    assert_eq!(edit.text, "SELECT q'[a ; b]' x FROM dual");
}

#[test]
fn formatting_keeps_each_slash_line_between_statements() {
    let sql = "SELECT 1 FROM dual\n/\nSELECT 4 / 2 FROM dual\n/\n";
    let options = FormatOptions {
        indent: 2,
        uppercase_keywords: true,
    };
    for (style, expected) in [
        (
            FormatStyle::Pretty,
            "SELECT\n  1\nFROM\n  dual\n/\nSELECT\n  4 / 2\nFROM\n  dual\n/",
        ),
        (
            FormatStyle::Minify,
            "SELECT 1 FROM dual\n/\nSELECT 4 / 2 FROM dual\n/",
        ),
    ] {
        let formatted = format_sql(sql, ORACLE, options, style).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(texts(&formatted).len(), 2);
    }
}

#[test]
fn a_row_limit_does_not_apply_to_two_statements_with_a_slash_line() {
    let sql = "SELECT 1 FROM dual\n/\nSELECT 2 FROM dual";
    assert_eq!(apply_row_limit(sql, 10, ORACLE).applied, None);
}
