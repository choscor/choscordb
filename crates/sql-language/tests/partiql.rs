use choscordb_sql_language::{
    PartiQlStatement, Safety, SqlDialect, apply_row_limit, classify, parse_partiql,
    partiql_whole_table, reads_only,
};

const PARTIQL: SqlDialect = SqlDialect::PartiQl;

#[test]
fn a_limit_is_kept_from_the_server_that_does_not_know_it() {
    let run = |text: &str, limit| PartiQlStatement::Run {
        text: text.into(),
        limit,
    };
    assert_eq!(
        parse_partiql("SELECT * FROM \"a\" WHERE b = 'LIMIT 3' LIMIT 20;"),
        run("SELECT * FROM \"a\" WHERE b = 'LIMIT 3'", Some(20))
    );
    assert_eq!(
        parse_partiql("SELECT * FROM a WHERE b = 'LIMIT 3'"),
        run("SELECT * FROM a WHERE b = 'LIMIT 3'", None)
    );
    let limited = |text| apply_row_limit(text, 100, PARTIQL);
    assert_eq!(
        limited("SELECT * FROM a;").sql,
        "SELECT * FROM a\nLIMIT 100"
    );
    assert_eq!(limited("SELECT * FROM a LIMIT 500").applied, Some(100));
    assert_eq!(limited("SELECT * FROM a LIMIT 5").applied, None);
    assert_eq!(limited("DELETE FROM a WHERE k = 1").applied, None);
}

#[test]
fn a_table_is_created_and_dropped_by_a_statement() {
    assert_eq!(
        parse_partiql("create table {\"TableName\": \"a\"};"),
        PartiQlStatement::CreateTable("{\"TableName\": \"a\"}".into())
    );
    assert_eq!(
        parse_partiql("DROP TABLE \"a.b-c\";"),
        PartiQlStatement::DropTable("a.b-c".into())
    );
    assert_eq!(
        classify("DROP TABLE a", PARTIQL),
        Safety::ConfirmationRequired
    );
    assert!(!reads_only("CREATE TABLE {}", PARTIQL));
    assert!(reads_only("SELECT * FROM a", PARTIQL));
}

#[test]
fn only_whole_items_of_a_table_can_be_edited() {
    assert_eq!(
        partiql_whole_table("SELECT * FROM \"a\"\"b\" WHERE k = 1 LIMIT 3").as_deref(),
        Some("a\"b")
    );
    assert_eq!(partiql_whole_table("SELECT * FROM a.by_n"), None);
    assert_eq!(partiql_whole_table("SELECT k FROM a"), None);
}
