use crate::SqlDialect;
use crate::format::{Kind, Token, lex};
use crate::side_effects::has_side_effect;

const READ_STARTS: &[&str] = &[
    "SELECT", "WITH", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "VALUES", "TABLE", "BEGIN", "START",
    "COMMIT", "ROLLBACK", "END",
];

const DUCKDB_READ_STARTS: &[&str] = &[
    "SELECT",
    "WITH",
    "FROM",
    "SUMMARIZE",
    "PIVOT",
    "UNPIVOT",
    "SHOW",
    "EXPLAIN",
    "DESCRIBE",
    "DESC",
    "VALUES",
    "TABLE",
    "BEGIN",
    "START",
    "COMMIT",
    "ROLLBACK",
    "ABORT",
    "END",
];

const WRITE_WORDS: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "UPSERT", "REPLACE", "CREATE", "ALTER", "DROP",
    "TRUNCATE", "GRANT", "REVOKE", "RENAME", "CALL", "EXEC", "EXECUTE", "DO", "COPY", "LOAD",
    "VACUUM", "ANALYZE", "REINDEX", "ATTACH", "DETACH", "PRAGMA", "SET", "LOCK", "INTO", "COMMENT",
    "CLUSTER", "REFRESH", "IMPORT", "HANDLER", "OPTIMIZE", "REPAIR", "FLUSH", "KILL",
];

const TSQL_READ_STARTS: &[&str] = &["SELECT", "WITH", "BEGIN", "COMMIT", "ROLLBACK"];

const TSQL_WRITE_WORDS: &[&str] = &[
    "EXEC",
    "EXECUTE",
    "DECLARE",
    "DBCC",
    "BACKUP",
    "RESTORE",
    "DENY",
    "SHUTDOWN",
    "RECONFIGURE",
    "WRITETEXT",
    "UPDATETEXT",
    "BULK",
    "SEND",
    "RECEIVE",
    "USE",
    "SP_EXECUTESQL",
    "OPENQUERY",
    "OPENROWSET",
    "OPENDATASOURCE",
];

const ORACLE_READ_STARTS: &[&str] = &["SELECT", "WITH", "COMMIT", "ROLLBACK"];

const PARTIQL_READ_STARTS: &[&str] = &["SELECT", "EXISTS"];

const INFLUX_READ_STARTS: &[&str] = &["SELECT", "SHOW", "EXPLAIN", "WITH"];

const CQL_READ_STARTS: &[&str] = &["SELECT", "DESCRIBE", "DESC", "LIST", "CONSISTENCY"];

fn statement_reads_only(tokens: &[&Token<'_>], starts: &[&str], writes: &[&str]) -> bool {
    let Some(first) = tokens.first() else {
        return true;
    };
    if first.kind != Kind::Word || !starts.contains(&first.text.to_ascii_uppercase().as_str()) {
        return false;
    }
    if tokens.iter().any(|token| {
        token.kind == Kind::Word && writes.contains(&token.text.to_ascii_uppercase().as_str())
    }) {
        return false;
    }
    !tokens.iter().enumerate().any(|(index, token)| {
        token.kind == Kind::Word
            && WRITE_WORDS.contains(&token.text.to_ascii_uppercase().as_str())
            && tokens
                .get(index + 1)
                .is_none_or(|next| next.kind != Kind::Open)
    })
}

pub(crate) fn code_tokens<'a, 'b>(tokens: &'a [Token<'b>]) -> Vec<&'a Token<'b>> {
    tokens
        .iter()
        .filter(|token| !matches!(token.kind, Kind::LineComment | Kind::BlockComment))
        .collect()
}

pub(crate) fn ends_statement(token: &&Token<'_>) -> bool {
    matches!(token.kind, Kind::Semicolon | Kind::BatchEnd)
}

pub(crate) fn runs_as_code(token: &Token<'_>) -> bool {
    token.kind == Kind::BlockComment
        && (token.text.starts_with("/*!") || token.text.starts_with("/*M!"))
}

pub fn reads_only(sql: &str, dialect: SqlDialect) -> bool {
    if let Some(language) = dialect.language() {
        return language.reads_only(sql);
    }
    let reads: fn(&[&Token<'_>]) -> bool = match dialect {
        SqlDialect::Oracle => |tokens| statement_reads_only(tokens, ORACLE_READ_STARTS, &[]),
        SqlDialect::SqlServer => {
            |tokens| statement_reads_only(tokens, TSQL_READ_STARTS, TSQL_WRITE_WORDS)
        }
        SqlDialect::Duckdb => |tokens| statement_reads_only(tokens, DUCKDB_READ_STARTS, &[]),
        SqlDialect::Cql => |tokens| statement_reads_only(tokens, CQL_READ_STARTS, &[]),
        SqlDialect::PartiQl => |tokens| statement_reads_only(tokens, PARTIQL_READ_STARTS, &[]),
        SqlDialect::InfluxQl => |tokens| statement_reads_only(tokens, INFLUX_READ_STARTS, &[]),
        SqlDialect::ClickHouse => crate::clickhouse::statement_reads_only,
        SqlDialect::Standard
        | SqlDialect::Mysql(_)
        | SqlDialect::MongoShell
        | SqlDialect::RedisCli
        | SqlDialect::ElasticConsole => |tokens| statement_reads_only(tokens, READ_STARTS, &[]),
    };
    let Ok(tokens) = lex(sql, dialect) else {
        return false;
    };
    if dialect.mysql_mode().is_some() && tokens.iter().any(runs_as_code) {
        return false;
    }
    let code = code_tokens(&tokens);
    !code.iter().all(ends_statement)
        && code
            .split(ends_statement)
            .all(|statement| reads(statement) && !has_side_effect(statement, dialect))
}

pub fn explained_statement(sql: &str, dialect: SqlDialect) -> Option<&str> {
    let tokens = lex(sql, dialect).ok()?;
    let word = |token: &Token<'_>, text: &str| {
        token.kind == Kind::Word && token.text.eq_ignore_ascii_case(text)
    };
    let mut code = code_tokens(&tokens).into_iter().peekable();
    code.next_if(|token| word(token, "EXPLAIN"))?;
    code.next_if(|token| word(token, "ANALYZE"));
    if code.next_if(|token| token.kind == Kind::Open).is_some() {
        code.by_ref().find(|token| token.kind == Kind::Close)?;
    }
    sql.get(code.next()?.start..)
}
