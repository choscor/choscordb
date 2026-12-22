use choscordb_sql_language::{
    ExecutionScope, FormatOptions, FormatStyle, Safety, SqlDialect, apply_row_limit, classify,
    execution_range, format_sql, reads_only, split_script, statement_ranges,
};

const TSQL: SqlDialect = SqlDialect::SqlServer;

fn texts(sql: &str) -> Vec<&str> {
    statement_ranges(sql, TSQL)
        .into_iter()
        .map(|range| &sql[range])
        .collect()
}

#[test]
fn semicolons_and_go_lines_end_statements() {
    assert_eq!(
        texts("SELECT 1; SELECT [a;]]b];\nGO\nSELECT 2 go\n go -- next\nSELECT 3"),
        ["SELECT 1;", "SELECT [a;]]b];", "SELECT 2 go", "SELECT 3"]
    );
    assert_eq!(texts("BEGIN TRAN; SELECT 1; COMMIT;").len(), 3);
    assert_eq!(texts("/* a; /* b; */ c; */ SELECT 1;").len(), 1);
    assert_eq!(
        texts("SELECT @declare, #begin.x FROM #begin; SELECT 2;").len(),
        2
    );
}

#[test]
fn a_batch_that_shares_variables_or_blocks_stays_whole() {
    for sql in [
        "DECLARE @x int = 1; SELECT @x;",
        "CREATE OR ALTER PROC p AS SELECT 1; SELECT 2;",
        "CREATE TRIGGER t ON x AFTER INSERT AS UPDATE x SET a = 1; SELECT 2;",
        "IF 1 = 1 SELECT 1; ELSE SELECT 2;",
        "BEGIN TRY SELECT 1; END TRY BEGIN CATCH THROW; END CATCH;",
        "WHILE @@TRANCOUNT > 0 COMMIT; SELECT 1;",
    ] {
        assert_eq!(texts(sql), [sql]);
        assert_eq!(
            texts(&format!("{sql}\nGO\nSELECT 9;\n")),
            [sql, "SELECT 9;"]
        );
    }
    assert_eq!(
        texts("DROP TABLE IF EXISTS t; DECLARE @x int; SELECT @x;"),
        ["DROP TABLE IF EXISTS t;", "DECLARE @x int; SELECT @x;"]
    );
}

#[test]
fn a_repeated_batch_keeps_its_go_line() {
    assert_eq!(
        texts("SELECT 0;\nGO\nINSERT t VALUES (1); SELECT 1;\nGO 5\nSELECT 2;"),
        [
            "SELECT 0;",
            "INSERT t VALUES (1); SELECT 1;\nGO 5",
            "SELECT 2;"
        ]
    );
}

#[test]
fn the_cursor_selects_one_statement() {
    let sql = "SELECT 1;\nSELECT 2;\nGO\nSELECT 3;";
    let at = |cursor| {
        let range = execution_range(sql, cursor, None, ExecutionScope::Current, TSQL).unwrap();
        &sql[range]
    };
    assert_eq!(at(12), "SELECT 2;");
    assert_eq!(at(20), "SELECT 3;");
}

#[test]
fn files_hold_the_open_batch_and_keep_the_merge_terminator() {
    let sql = "MERGE t USING s ON 1 = 1 WHEN MATCHED THEN DELETE;\nGO\nINSERT t VALUES (1);\nG";
    let chunk = split_script(sql, TSQL, ";", false).unwrap();
    assert_eq!(chunk.statements.len(), 1);
    assert!(sql[chunk.statements[0].clone()].ends_with("DELETE;"));
    let rest = format!("{}O 3\n", &sql[chunk.consumed..]);
    let chunk = split_script(&rest, TSQL, ";", true).unwrap();
    assert_eq!(chunk.statements.len(), 1);
    assert_eq!(
        &rest[chunk.statements[0].clone()],
        "INSERT t VALUES (1);\nGO 3"
    );
}

#[test]
fn files_without_go_release_statements_from_a_large_batch() {
    let sql = "INSERT INTO t VALUES (1);\n".repeat(50_000);
    let chunk = split_script(&sql, TSQL, ";", false).unwrap();
    assert!(chunk.statements.len() >= 49_999);
}

#[test]
fn risky_statements_need_confirmation() {
    for sql in [
        "SELECT TOP (5) [a] FROM dbo.t WITH (NOLOCK);",
        "UPDATE dbo.t SET a = 1 WHERE id = 1",
        "INSERT INTO #t DEFAULT VALUES;",
        "CREATE TABLE t (id int IDENTITY(1,1))",
        "DECLARE @x int = 1; SELECT @x;",
        "BEGIN TRAN",
        "SELECT 1\nGO",
    ] {
        assert_eq!(classify(sql, TSQL), Safety::Ordinary, "{sql}");
    }
    for sql in [
        "DROP TABLE t",
        "UPDATE t SET a = 1 SELECT * FROM u WHERE a = 1",
        "DELETE FROM t",
        "DELETE FROM t\nGO 3",
        "EXEC sp_who",
        "sp_who",
        "TRUNCATE TABLE t",
        "ALTER TABLE t ADD x int",
        "DBCC CHECKDB",
        "SELECT 'open",
    ] {
        assert_eq!(classify(sql, TSQL), Safety::ConfirmationRequired, "{sql}");
    }
}

#[test]
fn only_queries_read() {
    for sql in [
        "SELECT TOP 5 REPLACE(a, 'x', 'y') FROM [update]",
        "WITH c AS (SELECT 1 a) SELECT * FROM c;\nGO\nSELECT 2",
    ] {
        assert!(reads_only(sql, TSQL), "{sql}");
    }
    for sql in [
        "SELECT * INTO t2 FROM t",
        "SELECT 1 EXEC('DROP TABLE t')",
        "SELECT 1\nGO\nDELETE t",
        "sp_who",
        "DECLARE @x int",
        "SELECT * FROM OPENQUERY(s, 'DELETE t')",
        "GO",
    ] {
        assert!(!reads_only(sql, TSQL), "{sql}");
    }
}

#[test]
fn the_row_limit_becomes_top() {
    for (sql, expected) in [
        ("SELECT * FROM t;", "SELECT TOP (100) * FROM t;"),
        (
            "SELECT DISTINCT a FROM t ORDER BY a",
            "SELECT DISTINCT TOP (100) a FROM t ORDER BY a",
        ),
        (
            "WITH c AS (SELECT 1 a) SELECT a FROM c OPTION (RECOMPILE)",
            "WITH c AS (SELECT 1 a) SELECT TOP (100) a FROM c OPTION (RECOMPILE)",
        ),
        ("SELECT TOP 500 a FROM t", "SELECT TOP 100 a FROM t"),
        ("SELECT TOP (500) a FROM t", "SELECT TOP (100) a FROM t"),
    ] {
        let limited = apply_row_limit(sql, 100, TSQL);
        assert_eq!(limited.sql, expected);
        assert_eq!(limited.applied, Some(100));
    }
    for sql in [
        "SELECT TOP 5 a FROM t",
        "SELECT TOP (@n) a FROM t",
        "SELECT TOP 500 PERCENT a FROM t",
        "SELECT a FROM t UNION SELECT b FROM u",
        "SELECT a FROM t FOR JSON PATH",
        "SELECT a INTO b FROM t",
        "SELECT a FROM t ORDER BY a OFFSET 5 ROWS",
        "SELECT 1 EXEC p",
        "EXEC p",
    ] {
        let limited = apply_row_limit(sql, 100, TSQL);
        assert_eq!((limited.sql.as_str(), limited.applied), (sql, None));
    }
}

#[test]
fn formatting_keeps_go_on_its_own_line() {
    let options = FormatOptions {
        indent: 2,
        uppercase_keywords: true,
    };
    let sql = "select [a]]b], #t.x, @v from #t\ngo\nselect 2;\nGO 2\nselect 3";
    for style in [FormatStyle::Pretty, FormatStyle::Minify] {
        let formatted = format_sql(sql, TSQL, options, style).unwrap();
        assert!(formatted.contains("[a]]b]"), "{formatted}");
        assert!(formatted.contains("#t.x"), "{formatted}");
        assert_eq!(statement_ranges(&formatted, TSQL).len(), 3, "{formatted}");
        assert_eq!(
            format_sql(&formatted, TSQL, options, style).unwrap(),
            formatted
        );
    }
}

#[test]
fn formatting_never_puts_a_name_on_its_own_line_as_a_batch_separator() {
    let options = FormatOptions {
        indent: 2,
        uppercase_keywords: true,
    };
    let sql = "select go from go where go = 1";
    let formatted = format_sql(sql, SqlDialect::SqlServer, options, FormatStyle::Pretty).unwrap();
    assert_eq!(formatted, "SELECT go\nFROM go\nWHERE go = 1");
    assert_eq!(
        format_sql(
            "select a@b",
            SqlDialect::SqlServer,
            options,
            FormatStyle::Minify
        )
        .unwrap(),
        "SELECT a@b"
    );
}
