use crate::{
    Completion, EditError, FormatOptions, FormatStyle, HighlightSpan, RowLimit, Safety,
    ScriptChunk, SqlDialect, TemplateKind,
};
use std::ops::Range;

pub(crate) trait QueryLanguage: Sync {
    fn statement_ranges(&self, text: &str) -> Vec<Range<usize>>;
    fn classify(&self, text: &str) -> Safety;
    fn reads_only(&self, text: &str) -> bool;
    fn apply_row_limit(&self, text: &str, limit: u32) -> RowLimit;
    fn format(
        &self,
        text: &str,
        options: FormatOptions,
        style: FormatStyle,
    ) -> Result<String, EditError>;
    fn highlight(&self, text: &str) -> Vec<HighlightSpan>;
    fn completion_context(&self, text: &str) -> Option<Range<usize>>;
    fn line_comment(&self) -> &'static str;
    fn keywords(&self) -> &'static [&'static str];
    fn object_text(&self, item: &Completion) -> String;
    fn template(&self, kind: TemplateKind, object: &[String], columns: &[&str]) -> String;

    fn split_script(&self, text: &str, at_end: bool) -> ScriptChunk {
        let mut statements = self.statement_ranges(text);
        let held = (!at_end).then(|| statements.pop()).flatten();
        ScriptChunk {
            statements,
            consumed: held.map_or(text.len(), |range| range.start),
            delimiter: ";".into(),
        }
    }
}

impl SqlDialect {
    pub fn line_comment(self) -> &'static str {
        self.language()
            .map_or("--", |language| language.line_comment())
    }

    pub fn script_keywords(self) -> &'static [&'static str] {
        self.language().map_or(&[], |language| language.keywords())
    }

    pub(crate) fn language(self) -> Option<&'static dyn QueryLanguage> {
        match self {
            Self::MongoShell => Some(&crate::mongo::MongoShell),
            Self::RedisCli => Some(&crate::redis::RedisCli),
            Self::ElasticConsole => Some(&crate::elastic::ElasticConsole),
            Self::Standard
            | Self::Mysql(_)
            | Self::Oracle
            | Self::SqlServer
            | Self::Duckdb
            | Self::ClickHouse
            | Self::Cql
            | Self::InfluxQl
            | Self::PartiQl => None,
        }
    }
}

impl From<choscordb_driver_api::NosqlEngine> for SqlDialect {
    fn from(engine: choscordb_driver_api::NosqlEngine) -> Self {
        match engine {
            choscordb_driver_api::NosqlEngine::MongoDb => Self::MongoShell,
            choscordb_driver_api::NosqlEngine::Redis
            | choscordb_driver_api::NosqlEngine::Valkey => Self::RedisCli,
            choscordb_driver_api::NosqlEngine::Cassandra
            | choscordb_driver_api::NosqlEngine::ScyllaDb => Self::Cql,
            choscordb_driver_api::NosqlEngine::InfluxDb => Self::InfluxQl,
            choscordb_driver_api::NosqlEngine::Elasticsearch => Self::ElasticConsole,
            choscordb_driver_api::NosqlEngine::DynamoDb => Self::PartiQl,
        }
    }
}
