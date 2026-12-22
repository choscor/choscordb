use choscordb_sql_language::{Safety, SqlDialect, classify};

#[test]
fn a_where_after_parentheses_counts_for_the_same_statement() {
    for dialect in [
        SqlDialect::Standard,
        SqlDialect::Oracle,
        SqlDialect::SqlServer,
        SqlDialect::mysql(),
        SqlDialect::Duckdb,
        SqlDialect::ClickHouse,
    ] {
        assert_eq!(
            classify("UPDATE t SET a = (1 + 2) WHERE id = 1", dialect),
            Safety::Ordinary,
            "{dialect:?}"
        );
    }
    assert_eq!(
        classify(
            "WITH d AS (DELETE FROM t RETURNING id) SELECT * FROM d WHERE id = 1",
            SqlDialect::Standard
        ),
        Safety::ConfirmationRequired
    );
}

#[test]
fn an_oracle_block_word_starts_a_block_only_at_the_start() {
    for sql in ["SELECT id AS declare FROM t", "SELECT 1 FROM t declare"] {
        assert_eq!(classify(sql, SqlDialect::Oracle), Safety::Ordinary, "{sql}");
    }
}

#[test]
fn an_oracle_row_lock_needs_a_confirmation() {
    for sql in [
        "SELECT * FROM t FOR UPDATE",
        "SELECT * FROM t WHERE id = 1 FOR UPDATE",
        "SELECT * FROM t WHERE id = 1 FOR UPDATE OF t.id",
        "SELECT * FROM t FOR UPDATE NOWAIT",
    ] {
        assert_eq!(
            classify(sql, SqlDialect::Oracle),
            Safety::ConfirmationRequired,
            "{sql}"
        );
    }
}
