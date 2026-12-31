use crate::SqlDialect;
use crate::format::{Kind, Token, lex};
use crate::known_functions::{functions_can_change_data, only_reads, table_stays_in_clickhouse};
use crate::reads_only::{code_tokens, ends_statement, reads_only, runs_as_code};
use crate::side_effects::{before, kind_after, listed, quoted_name};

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
    "ai*",
    "arrowflight*",
    "azure*",
    "bigquery",
    "cosn",
    "delta*",
    "elasticsearch",
    "eval",
    "executable",
    "file*",
    "gcs*",
    "hdfs*",
    "hive",
    "hudi*",
    "iceberg*",
    "input",
    "jdbc",
    "mongodb",
    "mssql",
    "mysql",
    "odbc",
    "oracle",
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
        SqlDialect::Oracle => ORACLE_ROUTINES,
        SqlDialect::Mysql(_)
        | SqlDialect::SqlServer
        | SqlDialect::MongoShell
        | SqlDialect::RedisCli
        | SqlDialect::Cql
        | SqlDialect::InfluxQl
        | SqlDialect::ElasticConsole
        | SqlDialect::PartiQl => &[],
        SqlDialect::Duckdb => DUCKDB_ROUTINES,
        SqlDialect::ClickHouse => CLICKHOUSE_ROUTINES,
    }
}

fn follows(tokens: &[&Token<'_>], index: usize, words: &[&str]) -> bool {
    before(tokens, index).is_some_and(|previous| {
        words
            .iter()
            .any(|word| previous.text.eq_ignore_ascii_case(word))
    })
}

fn names_columns(tokens: &[&Token<'_>], index: usize) -> bool {
    if follows(tokens, index, &["AS"]) {
        return true;
    }
    let columns = tokens.iter().skip(index + 2);
    let mut rest = columns.skip_while(|token| {
        matches!(token.kind, Kind::Word | Kind::Comma) || quoted_name(token).is_some()
    });
    rest.next().is_some_and(|token| token.kind == Kind::Close)
        && rest
            .next()
            .is_some_and(|token| token.text.eq_ignore_ascii_case("AS"))
        && rest.next().is_some_and(|token| token.kind == Kind::Open)
}

fn outer_join(tokens: &[&Token<'_>], index: usize) -> bool {
    tokens.get(index + 2).is_some_and(|token| token.text == "+")
        && kind_after(tokens, index + 2) == Some(Kind::Close)
}

fn calls_unknown_code(tokens: &[&Token<'_>], dialect: SqlDialect) -> bool {
    if !functions_can_change_data(dialect) {
        return false;
    }
    let remote = |token: &&Token<'_>| {
        dialect == SqlDialect::Oracle && token.kind != Kind::Literal && token.text.contains('@')
    };
    tokens.iter().any(remote)
        || tokens.iter().enumerate().any(|(index, token)| {
            let member = before(tokens, index).is_some_and(|token| token.kind == Kind::Dot);
            let known = token.kind == Kind::Word && !member && only_reads(token.text, dialect);
            (token.kind == Kind::Word || quoted_name(token).is_some())
                && kind_after(tokens, index) == Some(Kind::Open)
                && !known
                && !names_columns(tokens, index)
                && !outer_join(tokens, index)
        })
}

fn reads_another_system(tokens: &[&Token<'_>], dialect: SqlDialect) -> bool {
    dialect == SqlDialect::ClickHouse
        && tokens.iter().enumerate().any(|(index, token)| {
            let name = match token.kind {
                Kind::Word => Some(token.text),
                _ => quoted_name(token),
            };
            kind_after(tokens, index) == Some(Kind::Open)
                && follows(tokens, index, &["FROM", "JOIN", "IN"])
                && name.is_some_and(|name| !table_stays_in_clickhouse(name))
        })
}

fn leaves_the_database(tokens: &[&Token<'_>], dialect: SqlDialect) -> bool {
    let routines = outside_routines(dialect);
    tokens.iter().enumerate().any(|(index, token)| {
        let called = kind_after(tokens, index) == Some(Kind::Open);
        if token.kind == Kind::Word {
            return listed(token.text, routines) && (called || dialect == SqlDialect::Oracle);
        }
        let after_source = follows(tokens, index, &["FROM", "JOIN", ","]);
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
    if runs_comments
        || !reads_only(sql, dialect)
        || leaves_the_database(statement, dialect)
        || calls_unknown_code(statement, dialect)
        || reads_another_system(statement, dialect)
    {
        return Ok(AssistantStatement::Change);
    }
    Ok(AssistantStatement::Read)
}
