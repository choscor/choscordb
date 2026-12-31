use choscordb_driver_api::{ConnectionId, EditBatch, GridEditPlan, review_text};

const BOUND_NOTE: &str = "Each statement runs with the values below it. $1 binds to its first placeholder, $2 to the second, and so on.";
const PLAIN_NOTE: &str = "The statements run in this order.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewChanged;

impl std::fmt::Display for ReviewChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The changes are not the same as the changes that you reviewed")
    }
}

impl std::error::Error for ReviewChanged {}

#[derive(Debug)]
pub struct ReviewedEdits {
    plan: GridEditPlan,
    history: String,
    connection: ConnectionId,
    revision: u64,
}

impl ReviewedEdits {
    pub fn new(
        plan: GridEditPlan,
        history: String,
        connection: ConnectionId,
        revision: u64,
    ) -> Self {
        Self {
            plan,
            history,
            connection,
            revision,
        }
    }

    pub fn review_text(&self) -> String {
        review_text(&self.plan)
    }

    pub fn note(&self) -> &'static str {
        let bound =
            |planned: &choscordb_driver_api::PlannedGridEdit| !planned.statement.params.is_empty();
        if self.plan.statements.iter().any(bound) {
            BOUND_NOTE
        } else {
            PLAIN_NOTE
        }
    }

    pub fn approved(
        &self,
        connection: ConnectionId,
        revision: u64,
    ) -> Result<(EditBatch, String), ReviewChanged> {
        if connection != self.connection || revision != self.revision {
            return Err(ReviewChanged);
        }
        let statements = self
            .plan
            .statements
            .iter()
            .map(|planned| planned.statement.clone())
            .collect();
        Ok((EditBatch { statements }, self.history.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::{EditStatement, Handle, PlannedGridEdit, Value};

    const CONNECTION: ConnectionId = Handle {
        slot: 1,
        generation: 1,
    };
    const OTHER: ConnectionId = Handle {
        slot: 1,
        generation: 2,
    };

    fn reviewed(params: Vec<Value>) -> ReviewedEdits {
        let statement = EditStatement {
            sql: "UPDATE t SET a = ?".into(),
            params,
            expected_rows: Some(1),
        };
        let plan = GridEditPlan {
            statements: vec![PlannedGridEdit {
                statement,
                parameter_types: Vec::new(),
            }],
        };
        ReviewedEdits::new(plan, "history".into(), CONNECTION, 7)
    }

    #[test]
    fn the_approved_batch_is_the_reviewed_batch() {
        let edits = reviewed(vec![Value::Date("2026-09-29".into())]);
        let (batch, history) = edits.approved(CONNECTION, 7).unwrap();
        assert_eq!(batch.statements.len(), 1);
        assert_eq!(batch.statements[0].sql, "UPDATE t SET a = ?");
        assert_eq!(
            batch.statements[0].params,
            [Value::Date("2026-09-29".into())]
        );
        assert_eq!(batch.statements[0].expected_rows, Some(1));
        assert_eq!(history, "history");
        assert!(edits.review_text().contains("date \"2026-09-29\""));
    }

    #[test]
    fn a_change_after_the_review_is_not_applied() {
        let edits = reviewed(Vec::new());
        assert_eq!(edits.approved(CONNECTION, 8).unwrap_err(), ReviewChanged);
        assert_eq!(edits.approved(OTHER, 7).unwrap_err(), ReviewChanged);
    }

    #[test]
    fn the_note_explains_values_only_when_there_are_values() {
        assert_eq!(reviewed(vec![Value::Null]).note(), BOUND_NOTE);
        assert_eq!(reviewed(Vec::new()).note(), PLAIN_NOTE);
    }
}
