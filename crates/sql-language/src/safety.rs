use crate::SqlDialect;
use crate::scanner::{PlsqlUnit, Token, scan, tokens_in};
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Safety {
    Ordinary,
    ConfirmationRequired,
}

pub fn parse(sql: &str) -> Option<tree_sitter::Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_sequel::LANGUAGE.into())
        .ok()?;
    parser.parse(sql, None)
}

const ORACLE_CONFIRMED_STARTS: &[&str] = &[
    "MERGE",
    "TRUNCATE",
    "ALTER",
    "GRANT",
    "REVOKE",
    "FLASHBACK",
    "PURGE",
];

const TSQL_ORDINARY_STARTS: &[&str] = &[
    "SELECT", "WITH", "INSERT", "UPDATE", "DELETE", "CREATE", "SET", "USE", "BEGIN", "COMMIT",
    "ROLLBACK", "SAVE", "PRINT", "DECLARE", "IF", "WHILE",
];

const TSQL_CONFIRMED_WORDS: &[&str] = &[
    "ALTER",
    "BACKUP",
    "BULK",
    "DBCC",
    "DENY",
    "DISABLE",
    "ENABLE",
    "EXEC",
    "EXECUTE",
    "GRANT",
    "KILL",
    "MERGE",
    "RECONFIGURE",
    "RESTORE",
    "REVOKE",
    "SHUTDOWN",
    "SP_EXECUTESQL",
];

const TSQL_STATEMENT_WORDS: &[&str] = &[
    "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "DECLARE", "BEGIN", "COMMIT", "ROLLBACK",
    "PRINT", "IF", "WHILE", "END", "ELSE", "RETURN",
];

fn unknown_statement(source: &str, dialect: SqlDialect) -> bool {
    parse(source).is_none_or(|tree| tree.root_node().has_error())
        && !(dialect.mysql_mode().is_some() && mysql_metadata_statement(source))
        && !(dialect == SqlDialect::Duckdb && crate::reads_only(source, dialect))
        && !transaction_control_statement(source)
}

const STATEMENT_STARTS: &[&str] = &[
    "ALTER",
    "ANALYZE",
    "APPLY",
    "ATTACH",
    "AUDIT",
    "BACKUP",
    "BATCH",
    "BEGIN",
    "BINLOG",
    "BULK",
    "CACHE",
    "CALL",
    "CHANGE",
    "CHECK",
    "CHECKPOINT",
    "CHECKSUM",
    "CLOSE",
    "CLUSTER",
    "COMMENT",
    "COMMIT",
    "COPY",
    "CREATE",
    "DBCC",
    "DEALLOCATE",
    "DECLARE",
    "DELETE",
    "DENY",
    "DESC",
    "DESCRIBE",
    "DETACH",
    "DISABLE",
    "DISCARD",
    "DO",
    "DROP",
    "ENABLE",
    "END",
    "EXCHANGE",
    "EXEC",
    "EXECUTE",
    "EXISTS",
    "EXPLAIN",
    "EXPORT",
    "FETCH",
    "FLASHBACK",
    "FLUSH",
    "FORCE",
    "FROM",
    "GRANT",
    "HANDLER",
    "HELP",
    "IF",
    "IMPORT",
    "INSERT",
    "INSTALL",
    "KILL",
    "LIST",
    "LISTEN",
    "LOAD",
    "LOCK",
    "MERGE",
    "MOVE",
    "NOTIFY",
    "OPTIMIZE",
    "PIVOT",
    "PRAGMA",
    "PREPARE",
    "PRINT",
    "PURGE",
    "REASSIGN",
    "RECONFIGURE",
    "REFRESH",
    "REINDEX",
    "RELEASE",
    "RENAME",
    "REPAIR",
    "REPLACE",
    "RESET",
    "RESIGNAL",
    "RESTART",
    "RESTORE",
    "REVOKE",
    "ROLLBACK",
    "SAVE",
    "SAVEPOINT",
    "SECURITY",
    "SELECT",
    "SET",
    "SHOW",
    "SHUTDOWN",
    "SIGNAL",
    "SP_EXECUTESQL",
    "START",
    "STOP",
    "SUMMARIZE",
    "SYSTEM",
    "TABLE",
    "TRUNCATE",
    "UNDROP",
    "UNINSTALL",
    "UNLISTEN",
    "UNLOCK",
    "UNPIVOT",
    "UPDATE",
    "USE",
    "VACUUM",
    "VALUES",
    "WAITFOR",
    "WATCH",
    "WHILE",
    "WITH",
    "XA",
];

pub fn unknown_start(sql: &str, dialect: SqlDialect) -> Option<String> {
    if dialect.language().is_some() {
        return None;
    }
    crate::statement_ranges(sql, dialect)
        .into_iter()
        .filter_map(|range| crate::leading_word(sql.get(range)?, dialect))
        .find(|word| {
            word.starts_with(|first: char| first.is_alphabetic())
                && !STATEMENT_STARTS.contains(&word.as_str())
        })
}

pub fn classify(sql: &str, dialect: SqlDialect) -> Safety {
    if let Some(language) = dialect.language() {
        return language.classify(sql);
    }
    let oracle = dialect == SqlDialect::Oracle;
    let tsql = dialect == SqlDialect::SqlServer;
    let (tokens, mut ends, valid) = scan(sql, dialect);
    if !valid {
        return Safety::ConfirmationRequired;
    }
    if let Some(starts) = ordinary_starts(dialect) {
        return classify_by_start(sql, dialect, starts);
    }
    if dialect == SqlDialect::ClickHouse {
        return crate::clickhouse::classify(sql);
    }
    ends.push(sql.len());
    let mut start = 0;
    for end in ends {
        let range = start..end;
        start = end;
        let source = &sql[range.clone()];
        let source = match source.trim_end().strip_suffix('/') {
            Some(statement) if oracle => statement,
            _ => source,
        };
        if !tsql && unknown_statement(source, dialect) {
            return Safety::ConfirmationRequired;
        }
        let statement: Vec<_> = tokens_in(&tokens, range).iter().collect();
        if tsql && tsql_confirmation_required(&statement) {
            return Safety::ConfirmationRequired;
        }
        if oracle && oracle_confirmation_required(&statement) {
            return Safety::ConfirmationRequired;
        }
        if removes_all_rows(&statement, tsql) {
            return Safety::ConfirmationRequired;
        }
    }
    Safety::Ordinary
}

fn ordinary_starts(dialect: SqlDialect) -> Option<&'static [&'static str]> {
    match dialect {
        SqlDialect::Cql => Some(&crate::cql::ORDINARY_STARTS),
        SqlDialect::PartiQl => Some(&crate::partiql::ORDINARY_STARTS),
        SqlDialect::InfluxQl => Some(&crate::influx::ORDINARY_STARTS),
        _ => None,
    }
}

fn classify_by_start(sql: &str, dialect: SqlDialect, starts: &[&str]) -> Safety {
    let (tokens, mut ends, _) = scan(sql, dialect);
    ends.push(sql.len());
    let mut start = 0;
    for end in ends {
        let range = start..end;
        start = end;
        let statement: Vec<_> = tokens_in(&tokens, range).iter().collect();
        let Some(first) = statement.first() else {
            continue;
        };
        if !starts.contains(&first.word.as_str()) || removes_all_rows(&statement, false) {
            return Safety::ConfirmationRequired;
        }
    }
    Safety::Ordinary
}

fn removes_all_rows(statement: &[&Token], tsql: bool) -> bool {
    let mut rest = statement;
    while let Some((token, after)) = rest.split_first() {
        let removes = match token.word.as_str() {
            "DROP" | "TRUNCATE" => true,
            "UPDATE" | "DELETE" => !has_where(token, after, tsql),
            _ => false,
        };
        if removes {
            return true;
        }
        rest = after;
    }
    false
}

fn has_where(change: &Token, rest: &[&Token], tsql: bool) -> bool {
    rest.iter()
        .take_while(|next| {
            next.depth >= change.depth
                && !(tsql
                    && next.depth == change.depth
                    && TSQL_STATEMENT_WORDS.contains(&next.word.as_str()))
                && !(next.word == ")" && next.depth == change.depth)
        })
        .any(|next| next.depth == change.depth && next.word == "WHERE")
}

fn tsql_confirmation_required(statement: &[&Token]) -> bool {
    let Some(first) = statement.first() else {
        return false;
    };
    !TSQL_ORDINARY_STARTS.contains(&first.word.as_str())
        || statement
            .iter()
            .any(|token| TSQL_CONFIRMED_WORDS.contains(&token.word.as_str()))
}

fn oracle_confirmation_required(statement: &[&Token]) -> bool {
    let mut unit = PlsqlUnit::default();
    for (index, token) in statement.iter().enumerate() {
        unit.word(&token.word, index == 0);
    }
    unit.active
        || statement
            .first()
            .is_some_and(|first| ORACLE_CONFIRMED_STARTS.contains(&first.word.as_str()))
}

fn transaction_control_statement(sql: &str) -> bool {
    use std::sync::OnceLock;
    static CONTROL: OnceLock<regex::Regex> = OnceLock::new();
    CONTROL
        .get_or_init(|| {
            regex::Regex::new(
                r"(?ix)\A\s*(?:
                    (?:BEGIN|END)(?:\s+(?:WORK|TRANSACTION))?
                    | START\s+TRANSACTION
                    | (?:COMMIT|ROLLBACK)(?:\s+WORK)?
                )\s*;?\s*\z",
            )
            .expect("constant transaction control grammar")
        })
        .is_match(sql)
}

fn mysql_metadata_statement(sql: &str) -> bool {
    use std::sync::OnceLock;
    static METADATA: OnceLock<regex::Regex> = OnceLock::new();
    METADATA.get_or_init(|| {
        let identifier = r"(?:[a-z_][a-z0-9_$]*|`(?:[^`]|``)+`)";
        let qualified = format!(r"{identifier}(?:\s*\.\s*{identifier})?");
        let database = format!(r"(?:\s+(?:FROM|IN)\s+{identifier})?");
        let like = r"(?:\s+LIKE\s+'(?:[^'\\]|'')*')?";
        let pattern = format!(
            r"(?ix)\A\s*(?:
                SHOW\s+(?:FULL\s+)?TABLES{database}{like}
                | SHOW\s+(?:DATABASES|SCHEMAS){like}
                | SHOW\s+(?:(?:GLOBAL|SESSION)\s+)?(?:VARIABLES|STATUS){like}
                | SHOW\s+CREATE\s+(?:TABLE|VIEW|DATABASE|SCHEMA|PROCEDURE|FUNCTION|TRIGGER|EVENT)\s+{qualified}
                | SHOW\s+(?:FULL\s+)?(?:COLUMNS|FIELDS)\s+(?:FROM|IN)\s+{qualified}{database}{like}
                | SHOW\s+(?:INDEX|INDEXES|KEYS)\s+(?:FROM|IN)\s+{qualified}{database}
                | (?:DESCRIBE|DESC)\s+{qualified}
                | SHOW\s+(?:FULL\s+)?PROCESSLIST
                | SHOW\s+(?:ENGINES|PLUGINS|PRIVILEGES|WARNINGS|ERRORS)
            )\s*;?\s*\z"
        );
        regex::Regex::new(&pattern).expect("constant MySQL metadata grammar")
    }).is_match(sql)
}
