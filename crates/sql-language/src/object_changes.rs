use crate::SqlDialect;
use crate::scanner::{scan, tokens_in};

const OBJECT_CHANGE_STARTS: [&str; 9] = [
    "ALTER", "ATTACH", "COMMENT", "CREATE", "DETACH", "DROP", "EXCHANGE", "RENAME", "ROLLBACK",
];

pub fn changes_objects(sql: &str, dialect: SqlDialect) -> bool {
    if let Some(language) = dialect.language() {
        return !language.reads_only(sql);
    }
    if dialect == SqlDialect::InfluxQl {
        return !crate::reads_only(sql, dialect);
    }
    let (tokens, mut ends, _) = scan(sql, dialect);
    ends.push(sql.len());
    let mut start = 0;
    ends.into_iter().any(|end| {
        let statement = tokens_in(&tokens, start..end);
        start = end;
        let Some(first) = statement.first() else {
            return false;
        };
        OBJECT_CHANGE_STARTS.contains(&first.word.as_str())
            || (matches!(first.word.as_str(), "SELECT" | "WITH")
                && statement
                    .iter()
                    .any(|token| token.depth == first.depth && token.word == "INTO"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_statement_that_can_change_the_list_of_objects_is_reported() {
        let cases = [
            ("CREATE TABLE t(a int)", SqlDialect::Standard, true),
            (
                "-- new\n/* x */ create view v as select 1",
                SqlDialect::Standard,
                true,
            ),
            ("SELECT 1; DROP TABLE t;", SqlDialect::Standard, true),
            ("SELECT * INTO copied FROM t", SqlDialect::SqlServer, true),
            ("ROLLBACK", SqlDialect::Standard, true),
            ("SELECT 'DROP TABLE t'", SqlDialect::Standard, false),
            ("INSERT INTO t VALUES (1)", SqlDialect::Standard, false),
            ("", SqlDialect::Standard, false),
            ("db.fresh.insertOne({a: 1})", SqlDialect::MongoShell, true),
            ("db.orders.find({})", SqlDialect::MongoShell, false),
        ];
        for (sql, dialect, changes) in cases {
            assert_eq!(changes_objects(sql, dialect), changes, "{sql}");
        }
    }
}
