use crate::Row;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasuredPlanFormat {
    PostgresJson,
    MysqlTree,
    MariadbJson,
    DuckdbJson,
    DriverSteps,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasuredPlan {
    pub sql: String,
    pub format: MeasuredPlanFormat,
}

impl MeasuredPlanFormat {
    pub fn plan(self, statement: &str) -> MeasuredPlan {
        let prefix = match self {
            Self::DriverSteps => {
                return MeasuredPlan {
                    sql: statement.to_owned(),
                    format: self,
                };
            }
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepMeasurement {
    pub own_ms: Option<f64>,
    pub with_children_ms: Option<f64>,
    pub rows: Option<f64>,
    pub loops: f64,
    pub defines: Option<String>,
    pub reads: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredStep {
    pub plan: Row,
    pub measurement: Option<StepMeasurement>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeasuredSteps {
    pub steps: Vec<MeasuredStep>,
    pub total_ms: Option<f64>,
    pub note: &'static str,
}
