use crate::SqlDialect;
use crate::format::{Kind, Token, lex};
use crate::reads_only::{code_tokens, ends_statement, reads_only, runs_as_code};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantStatement {
    Read,
    Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AssistantStatementError {
    #[error("The statement is empty.")]
    Empty,
    #[error("Send one statement at a time.")]
    Several,
    #[error("The statement cannot be read. Check its quotes and comments.")]
    Unreadable,
    #[error(
        "The statement has a hidden or text-direction character. Remove it, because it can make the statement look different from what runs."
    )]
    HiddenCharacter,
    #[error(
        "Transaction commands are not available. Each statement runs on its own connection and is saved when it completes."
    )]
    TransactionControl,
}

const TRANSACTION_STARTS: &[&str] = &[
    "BEGIN",
    "START",
    "COMMIT",
    "ROLLBACK",
    "END",
    "ABORT",
    "SAVEPOINT",
    "RELEASE",
    "SAVE",
];

const STANDARD_ROUTINES: &[&str] = &[
    "cursor_to_xml*",
    "database_to_xml*",
    "dblink*",
    "edit",
    "fts3_tokenizer",
    "http*",
    "load_extension",
    "lo_*",
    "pg_advisory*",
    "pg_backup*",
    "pg_cancel*",
    "pg_copy*",
    "pg_create*",
    "pg_drop*",
    "pg_export*",
    "pg_file*",
    "pg_import*",
    "pg_log*",
    "pg_ls_*",
    "pg_notify",
    "pg_promote",
    "pg_read*",
    "pg_reload*",
    "pg_replication*",
    "pg_restore*",
    "pg_rotate*",
    "pg_sleep*",
    "pg_start*",
    "pg_stat_file",
    "pg_stat_reset*",
    "pg_stop*",
    "pg_switch*",
    "pg_sync*",
    "pg_terminate*",
    "pg_try_advisory*",
    "pg_wal_replay*",
    "query_to_xml*",
    "readfile",
    "schema_to_xml*",
    "set_config",
    "table_to_xml*",
    "writefile",
];

const MYSQL_ROUTINES: &[&str] = &[
    "benchmark",
    "get_lock",
    "load_file",
    "master_*",
    "release_all_locks",
    "release_lock",
    "sleep",
    "source_*",
    "sys_*",
    "wait_*",
];

const ORACLE_ROUTINES: &[&str] = &[
    "apex_*",
    "bfilename",
    "ctx_*",
    "dbms_*",
    "httpuritype",
    "sys_context_*",
    "uritype",
    "urifactory",
    "utl_*",
    "xdburitype",
];

const CLICKHOUSE_ROUTINES: &[&str] = &[
    "arrowflight*",
    "azure*",
    "delta*",
    "executable",
    "file*",
    "gcs*",
    "hdfs*",
    "hudi*",
    "iceberg*",
    "input",
    "jdbc",
    "mongodb",
    "mysql",
    "odbc",
    "oss*",
    "paimon*",
    "postgresql",
    "prometheus*",
    "redis",
    "remote*",
    "s3*",
    "sleep*",
    "sqlite",
    "url*",
    "ytsaurus",
];

const DUCKDB_ROUTINES: &[&str] = &[
    "delta*",
    "getenv",
    "glob",
    "http*",
    "iceberg*",
    "mysql*",
    "parquet_*",
    "postgres*",
    "query",
    "query_table",
    "read_*",
    "sniff_csv",
    "sqlite*",
    "st_read*",
    "write_*",
];

fn outside_routines(dialect: SqlDialect) -> &'static [&'static str] {
    match dialect {
        SqlDialect::Standard => STANDARD_ROUTINES,
        SqlDialect::Mysql(_) => MYSQL_ROUTINES,
        SqlDialect::Oracle => ORACLE_ROUTINES,
        SqlDialect::SqlServer => &[],
        SqlDialect::Duckdb => DUCKDB_ROUTINES,
        SqlDialect::ClickHouse => CLICKHOUSE_ROUTINES,
        SqlDialect::MongoShell => &[],
    }
}

fn listed(name: &str, routines: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    routines
        .iter()
        .any(|routine| match routine.strip_suffix('*') {
            Some(prefix) => name.starts_with(prefix),
            None => name == *routine,
        })
}

fn quoted_name<'a>(token: &Token<'a>) -> Option<&'a str> {
    let text = token.text;
    let inner = match text.as_bytes() {
        [b'"', .., b'"'] | [b'`', .., b'`'] | [b'[', .., b']'] => text.get(1..text.len() - 1),
        _ => None,
    };
    inner.filter(|_| token.kind == Kind::Literal)
}

fn leaves_the_database(tokens: &[&Token<'_>], dialect: SqlDialect) -> bool {
    let routines = outside_routines(dialect);
    tokens.iter().enumerate().any(|(index, token)| {
        let called = tokens
            .get(index + 1)
            .is_some_and(|next| next.kind == Kind::Open);
        if token.kind == Kind::Word {
            return listed(token.text, routines) && (called || dialect == SqlDialect::Oracle);
        }
        let after_source = index
            .checked_sub(1)
            .and_then(|previous| tokens.get(previous))
            .is_some_and(|previous| {
                previous.kind == Kind::Comma
                    || ["FROM", "JOIN"]
                        .iter()
                        .any(|word| previous.text.eq_ignore_ascii_case(word))
            });
        let file = dialect == SqlDialect::Duckdb
            && token.kind == Kind::Literal
            && after_source
            && token.text.contains(['.', '/', '\\', ':', '*']);
        file || quoted_name(token).is_some_and(|name| {
            (called && (name.contains('\\') || listed(name, routines)))
                || (dialect == SqlDialect::Oracle && listed(name, routines))
        })
    })
}

fn hidden(character: char) -> bool {
    matches!(
        character,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{E0000}'..='\u{E007F}'
    ) || (character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

pub fn assistant_statement(
    sql: &str,
    dialect: SqlDialect,
) -> Result<AssistantStatement, AssistantStatementError> {
    if sql.chars().any(hidden) {
        return Err(AssistantStatementError::HiddenCharacter);
    }
    if let Some(language) = dialect.language() {
        return match language.statement_ranges(sql).len() {
            0 => Err(AssistantStatementError::Empty),
            1 if language.reads_only(sql) => Ok(AssistantStatement::Read),
            1 => Ok(AssistantStatement::Change),
            _ => Err(AssistantStatementError::Several),
        };
    }
    let tokens = lex(sql, dialect).map_err(|_| AssistantStatementError::Unreadable)?;
    let runs_comments = dialect.mysql_mode().is_some() && tokens.iter().any(runs_as_code);
    let code = code_tokens(&tokens);
    let mut statements = code
        .split(ends_statement)
        .filter(|statement| !statement.is_empty());
    let statement = statements.next().ok_or(AssistantStatementError::Empty)?;
    if statements.next().is_some() {
        return Err(AssistantStatementError::Several);
    }
    if statement.first().is_some_and(|first| {
        TRANSACTION_STARTS
            .iter()
            .any(|word| first.text.eq_ignore_ascii_case(word))
    }) {
        return Err(AssistantStatementError::TransactionControl);
    }
    if runs_comments || !reads_only(sql, dialect) || leaves_the_database(statement, dialect) {
        return Ok(AssistantStatement::Change);
    }
    Ok(AssistantStatement::Read)
}
