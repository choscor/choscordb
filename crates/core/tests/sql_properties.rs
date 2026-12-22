use choscordb_sql_language::{FormatOptions, FormatStyle, SqlDialect, apply_row_limit, format_sql};
use choscordb_test_inputs::{STATEMENT_COLUMNS, config, sql_statement};
use proptest::prelude::*;
use rusqlite::{Connection, types::Value};

fn database() -> Connection {
    let database = Connection::open_in_memory().unwrap();
    database
        .execute_batch(&format!(
            "CREATE TABLE t ({STATEMENT_COLUMNS});
             INSERT INTO t VALUES (1, 2, 'x', NULL, 2.5, 1), (2, 1, 'it''s', 1, 1, 'x'), (1, 1, 1, 1, 1, 1);"
        ))
        .unwrap();
    database
}

fn rows(database: &Connection, sql: &str) -> Vec<Vec<Value>> {
    let mut statement = database
        .prepare(sql)
        .unwrap_or_else(|error| panic!("{error}: {sql}"));
    let width = statement.column_count();
    statement
        .query_map([], |row| (0..width).map(|index| row.get(index)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

proptest! {
    #![proptest_config(config().unwrap())]

    #[test]
    fn a_formatted_statement_has_the_same_effect(
        sql in sql_statement(),
        indent in 0..9_u8,
        uppercase_keywords in any::<bool>(),
        minify in any::<bool>(),
    ) {
        let style = if minify { FormatStyle::Minify } else { FormatStyle::Pretty };
        let options = FormatOptions { indent, uppercase_keywords };
        let formatted = format_sql(&sql, SqlDialect::Standard, options, style).unwrap();
        let (before, after) = (database(), database());
        prop_assert_eq!(rows(&before, &sql), rows(&after, &formatted), "{}", formatted);
        let table = "SELECT * FROM t ORDER BY rowid";
        prop_assert_eq!(rows(&before, table), rows(&after, table), "{}", formatted);
    }

    #[test]
    fn a_row_limit_returns_the_first_rows_of_the_same_result(
        sql in sql_statement(),
        limit in 1..4_u32,
    ) {
        let limited = apply_row_limit(&sql, limit, SqlDialect::Standard);
        prop_assert_eq!(limited.applied.is_some(), sql.starts_with("SELECT"));
        if limited.applied.is_some() {
            let database = database();
            let mut expected = rows(&database, &sql);
            expected.truncate(limit as usize);
            prop_assert_eq!(rows(&database, &limited.sql), expected, "{}", limited.sql);
        }
    }
}
