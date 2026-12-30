#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasuredPlanFormat {
    PostgresJson,
    MysqlTree,
    MariadbJson,
    DuckdbJson,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasuredPlan {
    pub sql: String,
    pub format: MeasuredPlanFormat,
}

impl MeasuredPlanFormat {
    pub fn plan(self, statement: &str) -> MeasuredPlan {
        let prefix = match self {
            Self::PostgresJson | Self::DuckdbJson => "EXPLAIN (ANALYZE, FORMAT JSON)",
            Self::MysqlTree => "EXPLAIN ANALYZE FORMAT=TREE",
            Self::MariadbJson => "ANALYZE FORMAT=JSON",
        };
        MeasuredPlan {
            sql: format!("{prefix} {statement}"),
            format: self,
        }
    }
}
