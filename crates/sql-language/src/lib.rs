mod assistant;
mod clickhouse;
mod cql;
pub use assistant::{AssistantStatement, AssistantStatementError, assistant_statement};
pub use cql::{cql_consistency, cql_plain_select};
mod completion;
mod completion_catalog;
mod completion_scope;
mod create_templates;
mod statement_plan;
pub use completion_catalog::{
    CompletionCatalog, CompletionContainer, CompletionRelation, CompletionReply,
};
pub use create_templates::{
    CreateTemplate, create_template, create_template_parent, create_template_unavailable,
};
pub use statement_plan::{
    MAX_RESULT_TAB_LABEL_CHARS, MAX_RESULT_TABS, PlannedStatement, StatementPlanError,
    statement_plan,
};
mod completion_context;
pub use completion_context::{completion_context, completion_source_supported};
mod editor;
mod elastic;
pub use elastic::{ElasticRequest, elastic_path, parse_elastic};
mod format;
pub use format::{
    EditError, FormatOptions, FormatStyle, ROW_LIMIT_CHOICES, RowLimit, TextEdit, apply_row_limit,
    format_edit, format_sql, toggle_block_comment, toggle_line_comment,
};
mod highlight;
mod influx;
pub use influx::{InfluxStatement, influx_name, influx_text, needs_influxql, parse_influx};
mod language;
mod mongo;
mod redis;
pub use mongo::{
    MongoArgument, MongoCall, MongoCommand, MongoStatement, MongoSyntaxError, MongoValue,
    mongo_collection, mongo_text, mongo_value, parse_mongo,
};
pub use redis::{RedisSyntaxError, parse_redis, redis_database, redis_word};
mod nosql_edit;
pub use nosql_edit::{
    NosqlAction, nosql_action, nosql_editability, nosql_set_value, nosql_temporal_kind,
    parse_nosql_value, plan_nosql_edits,
};
mod parameters;
mod partiql;
pub use parameters::{
    Parameter, ParameterError, ParameterKind, ParameterValue, apply_parameters, parameters,
};
pub use partiql::{PartiQlStatement, parse_partiql, partiql_whole_table};
mod object_changes;
mod reads_only;
pub use object_changes::changes_objects;
pub use reads_only::{explained_statement, reads_only};
mod history_preview;
mod known_functions;
pub use highlight::{HighlightKind, HighlightSpan, highlight};
pub use history_preview::{HistoryPreview, history_sql_preview};
mod safety;
mod scanner;
mod script;
pub use script::{ScriptChunk, ScriptError, split_script};
mod search;
mod side_effects;
pub use search::{
    MAX_SEARCH_PATTERN_BYTES, MAX_SEARCH_SOURCE_BYTES, Replacement, SearchError, SearchMatch,
    SearchOptions, TextFinder, find, find_all, pattern_usable, replace_all, replacement_fits,
};
mod templates;
mod tsql;
pub use completion::{
    Completion, CompletionBudget, CompletionError, CompletionKind, CompletionPage,
    MAX_COMPLETION_METADATA_BYTES, MAX_COMPLETION_METADATA_ENTRIES, MAX_COMPLETION_METADATA_VISITS,
    MAX_COMPLETION_PREFIX_BYTES, MAX_COMPLETION_RESULTS, bounded_completions, completions,
};
pub use editor::{ExecutionScope, execution_range};
pub use safety::{Safety, classify, parse, unknown_start};
pub use scanner::{leading_word, statement_ranges};
pub use templates::{
    MAX_TEMPLATE_BYTES, MAX_TEMPLATE_COLUMNS, NameError, TemplateKind, navigator_template,
    qualified_name, quote_identifier, template, template_from_qualified,
    template_unavailable_reason,
};
pub use tsql::{MAX_BATCH_REPEATS, TsqlBatch, tsql_batches};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_only_unquoted_semicolons() {
        let sql = "SELECT ';', $$a;b$$, \"semi;\"; /* ; */ SELECT 'é';";
        let ranges = statement_ranges(sql, SqlDialect::Standard);
        assert_eq!(ranges.len(), 2);
        assert_eq!(&sql[ranges[0].clone()], "SELECT ';', $$a;b$$, \"semi;\";");
        assert_eq!(&sql[ranges[1].clone()], "/* ; */ SELECT 'é';");
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;
    #[test]
    fn protects_destructive_queries_and_nested_writes() {
        for sql in [
            "DROP TABLE users",
            "TRUNCATE users",
            "DELETE FROM users",
            "UPDATE users SET x = (SELECT x FROM t WHERE id=1)",
            "WITH removed AS (DELETE FROM users RETURNING *) SELECT * FROM removed",
            "garbage ???",
            "SELECT 1; DELETE FROM users",
        ] {
            assert_eq!(
                classify(sql, SqlDialect::Standard),
                Safety::ConfirmationRequired,
                "{sql}"
            );
        }
        for sql in [
            "SELECT 'DROP TABLE users'",
            "DELETE FROM users WHERE id = 1",
            "UPDATE users SET x = 1 WHERE id = 2",
        ] {
            assert_eq!(
                classify(sql, SqlDialect::Standard),
                Safety::Ordinary,
                "{sql}"
            );
        }
    }
    #[test]
    fn a_misspelled_statement_names_its_first_word() {
        let unknown = |sql| unknown_start(sql, SqlDialect::Standard);
        assert_eq!(unknown("selct * from t").as_deref(), Some("SELCT"));
        assert_eq!(unknown("SELECT 1; updte t").as_deref(), Some("UPDTE"));
        for sql in ["select 1", "(select 1)", "-- note\nDROP TABLE t", ""] {
            assert_eq!(unknown(sql), None, "{sql}");
        }
        assert_eq!(
            unknown_start("db.users.find()", SqlDialect::MongoShell),
            None
        );
    }
    #[test]
    fn transaction_control_needs_no_confirmation() {
        for sql in [
            "BEGIN",
            "begin;",
            "BEGIN TRANSACTION",
            "START TRANSACTION;",
            "COMMIT",
            "COMMIT WORK;",
            "ROLLBACK",
            "rollback work",
            "END",
        ] {
            assert_eq!(
                classify(sql, SqlDialect::Standard),
                Safety::Ordinary,
                "{sql}"
            );
            assert_eq!(
                classify(sql, SqlDialect::mysql()),
                Safety::Ordinary,
                "{sql}"
            );
        }
        for sql in [
            "BEGIN; DROP TABLE users",
            "ROLLBACK TO SAVEPOINT x; DELETE FROM users",
            "COMMIT garbage ???",
        ] {
            assert_eq!(
                classify(sql, SqlDialect::Standard),
                Safety::ConfirmationRequired,
                "{sql}"
            );
        }
    }
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    #[test]
    fn selection_and_utf8_cursor() {
        let sql = "SELECT 'é'; SELECT 2;";
        let current = ExecutionScope::Current;
        assert_eq!(
            execution_range(sql, 0, Some(13..21), current, SqlDialect::Standard),
            Some(13..21)
        );
        assert_eq!(
            execution_range(sql, 9, None, current, SqlDialect::Standard),
            None
        );
        assert_eq!(
            execution_range(sql, 15, None, current, SqlDialect::Standard),
            Some(13..22)
        );
        assert_eq!(
            execution_range(sql, 0, Some(500..600), current, SqlDialect::Standard),
            None
        );
    }
    #[test]
    fn all_scope_runs_the_whole_document_without_a_selection() {
        let all = ExecutionScope::All;
        let sql = "-- lead\nSELECT 1;\n  SELECT 2;\n-- trail\n";
        let range = execution_range(sql, 0, None, all, SqlDialect::Standard).unwrap();
        assert_eq!(&sql[range], "-- lead\nSELECT 1;\n  SELECT 2;");
        assert_eq!(
            execution_range(
                "SELECT 1; SELECT 2;",
                0,
                None,
                ExecutionScope::Current,
                SqlDialect::Standard
            ),
            Some(0..9)
        );
        assert_eq!(
            execution_range("SELECT 1; SELECT 2;", 0, None, all, SqlDialect::Standard),
            Some(0..19)
        );
        assert_eq!(
            execution_range("", 0, None, all, SqlDialect::Standard),
            None
        );
        assert_eq!(
            execution_range("  -- only a comment\n", 0, None, all, SqlDialect::Standard),
            None
        );
    }
    #[test]
    fn selection_overrides_both_scopes() {
        let sql = "SELECT 1; SELECT 2; SELECT 3;";
        for scope in [ExecutionScope::Current, ExecutionScope::All] {
            assert_eq!(
                execution_range(sql, 0, Some(10..19), scope, SqlDialect::Standard),
                Some(10..19)
            );
        }
    }
    #[test]
    fn nested_comments_and_dollar_tags() {
        assert_eq!(
            statement_ranges(
                "/* /* ; */ ; */ SELECT $tag$a;b$tag$; SELECT 2;",
                SqlDialect::Standard
            )
            .len(),
            2
        );
        assert_eq!(
            classify("SELECT 'unterminated", SqlDialect::Standard),
            Safety::ConfirmationRequired
        );
        assert_eq!(
            classify(
                "WITH a AS (DELETE FROM t RETURNING *), b AS (SELECT * FROM t WHERE id=1) SELECT * FROM b",
                SqlDialect::Standard
            ),
            Safety::ConfirmationRequired
        );
    }
    #[test]
    fn quoted_templates_and_completion() {
        assert_eq!(
            qualified_name(&["odd.schema", "a\"b"]).unwrap(),
            "\"odd.schema\".\"a\"\"b\""
        );
        assert_eq!(
            template(TemplateKind::Insert, &["t"], &["a", "b"]).unwrap(),
            "-- Replace numbered placeholders with values before running.\nINSERT INTO \"t\" (\"a\", \"b\") VALUES ($1, $2);"
        );
        assert_eq!(
            classify(
                &template(TemplateKind::Delete, &["t"], &[]).unwrap(),
                SqlDialect::Standard
            ),
            Safety::ConfirmationRequired
        );
        assert_eq!(
            completions("sel", &[], 5, SqlDialect::Standard)[0].label,
            "SELECT"
        );
        assert!(quote_identifier("a\0b").is_err());
    }
}

#[cfg(test)]
mod mysql_tests {
    use super::*;
    #[test]
    fn mysql_executable_comments_require_confirmation() {
        assert_eq!(
            classify("/*!50000 DROP TABLE users */", SqlDialect::mysql()),
            Safety::ConfirmationRequired
        );
        assert_eq!(
            classify(
                "SELECT 1 /*!50000 INTO OUTFILE '/tmp/data' */",
                SqlDialect::mysql()
            ),
            Safety::ConfirmationRequired
        );
        assert_eq!(
            classify("SELECT 1 /* harmless */", SqlDialect::mysql()),
            Safety::Ordinary
        );
    }
    #[test]
    fn mariadb_executable_comments_require_confirmation_only_in_mariadb() {
        let mariadb = MysqlSqlMode {
            mariadb: true,
            ..MysqlSqlMode::default()
        };
        let sql = "/*M!100000 DROP TABLE t */";
        assert_eq!(
            classify(sql, SqlDialect::Mysql(mariadb)),
            Safety::ConfirmationRequired
        );
        assert_eq!(
            classify(
                "SELECT 1 /*M!100000 INTO OUTFILE '/tmp/data' */",
                SqlDialect::Mysql(mariadb)
            ),
            Safety::ConfirmationRequired
        );
        assert_eq!(
            statement_ranges(sql, SqlDialect::Mysql(mariadb)),
            vec![0..sql.len()]
        );
        assert_eq!(classify(sql, SqlDialect::mysql()), Safety::Ordinary);
        assert!(statement_ranges(sql, SqlDialect::mysql()).is_empty());
        assert_eq!(
            classify("SELECT 1 /* harmless */", SqlDialect::Mysql(mariadb)),
            Safety::Ordinary
        );
    }
    #[test]
    fn mysql_statement_selection_understands_escaped_quotes_and_hash_comments() {
        let sql = "SELECT 'a\\';b'; # ignored ;\nSELECT 2;";
        let ranges = statement_ranges(sql, SqlDialect::mysql());
        assert_eq!(ranges.len(), 2);
        assert_eq!(&sql[ranges[0].clone()], "SELECT 'a\\';b';");
        assert_eq!(
            &sql[execution_range(sql, 12, None, ExecutionScope::Current, SqlDialect::mysql())
                .unwrap()],
            "SELECT 'a\\';b';"
        );
        assert_eq!(
            statement_ranges("SELECT 1--2; SELECT 3;", SqlDialect::mysql()).len(),
            2
        );
        assert_eq!(
            statement_ranges("SELECT '$tag$'; SELECT 2;", SqlDialect::mysql()).len(),
            2
        );
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MysqlSqlMode {
    pub no_backslash_escapes: bool,
    pub ansi_quotes: bool,
    pub mariadb: bool,
}
impl MysqlSqlMode {
    pub fn from_sql_mode(value: &str) -> Self {
        let modes: Vec<_> = value.split(',').map(str::trim).collect();
        Self {
            no_backslash_escapes: modes
                .iter()
                .any(|m| m.eq_ignore_ascii_case("NO_BACKSLASH_ESCAPES")),
            ansi_quotes: modes
                .iter()
                .any(|m| m.eq_ignore_ascii_case("ANSI_QUOTES") || m.eq_ignore_ascii_case("ANSI")),
            mariadb: false,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SqlDialect {
    #[default]
    Standard,
    Mysql(MysqlSqlMode),
    Oracle,
    SqlServer,
    Duckdb,
    ClickHouse,
    MongoShell,
    RedisCli,
    Cql,
    InfluxQl,
    ElasticConsole,
    PartiQl,
}
impl SqlDialect {
    pub fn for_driver(driver: &str, sql_mode: &str) -> Self {
        if let Some(engine) = choscordb_driver_api::NosqlEngine::from_id(driver) {
            return engine.into();
        }
        match driver.to_ascii_lowercase().as_str() {
            "mysql" => Self::Mysql(MysqlSqlMode {
                mariadb: false,
                ..MysqlSqlMode::from_sql_mode(sql_mode)
            }),
            "mariadb" => Self::Mysql(MysqlSqlMode {
                mariadb: true,
                ..MysqlSqlMode::from_sql_mode(sql_mode)
            }),
            "oracle" => Self::Oracle,
            "sqlserver" => Self::SqlServer,
            "duckdb" => Self::Duckdb,
            "clickhouse" => Self::ClickHouse,
            _ => Self::Standard,
        }
    }
    pub fn mysql() -> Self {
        Self::Mysql(MysqlSqlMode::default())
    }
    pub fn has_transactions(self) -> bool {
        !matches!(
            self,
            Self::ClickHouse
                | Self::MongoShell
                | Self::RedisCli
                | Self::Cql
                | Self::InfluxQl
                | Self::ElasticConsole
        )
    }
    pub(crate) fn mysql_mode(self) -> Option<MysqlSqlMode> {
        match self {
            Self::Mysql(mode) => Some(mode),
            Self::Standard
            | Self::Oracle
            | Self::SqlServer
            | Self::Duckdb
            | Self::ClickHouse
            | Self::MongoShell
            | Self::RedisCli
            | Self::Cql
            | Self::InfluxQl
            | Self::ElasticConsole
            | Self::PartiQl => None,
        }
    }
    pub(crate) fn nested_comments(self) -> bool {
        matches!(self, Self::Standard | Self::SqlServer | Self::ClickHouse)
    }
    pub(crate) fn dollar_quotes(self) -> bool {
        matches!(self, Self::Standard | Self::ClickHouse | Self::Cql)
    }
    pub(crate) fn hash_comment(self, bytes: &[u8], at: usize) -> bool {
        match self {
            Self::Mysql(_) => bytes.get(at) == Some(&b'#'),
            Self::ClickHouse => clickhouse::hash_comment(bytes, at),
            Self::Cql => cql::comment(bytes, at),
            _ => false,
        }
    }
    pub(crate) fn backslash_escapes(self, bytes: &[u8], open: usize) -> bool {
        let Some((quote, before)) = bytes.get(..=open).and_then(<[u8]>::split_last) else {
            return false;
        };
        match self {
            Self::Mysql(mode) => {
                !mode.no_backslash_escapes
                    && (*quote == b'\'' || (*quote == b'"' && !mode.ansi_quotes))
            }
            Self::ClickHouse | Self::InfluxQl => true,
            Self::Standard => {
                *quote == b'\''
                    && match before {
                        [.., previous, b'e' | b'E'] => !previous.is_ascii_alphanumeric(),
                        [b'e' | b'E'] => true,
                        _ => false,
                    }
            }
            Self::Oracle
            | Self::SqlServer
            | Self::Duckdb
            | Self::MongoShell
            | Self::RedisCli
            | Self::ElasticConsole
            | Self::PartiQl
            | Self::Cql => false,
        }
    }
}
