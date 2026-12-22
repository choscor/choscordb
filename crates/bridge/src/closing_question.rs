use crate::{ffi, sql_edit::sql_dialect};
use choscordb_core::{ClosingQuestion, ClosingWork};

fn has_transactions(driver: &str) -> bool {
    sql_dialect(driver, "").has_transactions()
}

fn dto(question: ClosingQuestion) -> ffi::ClosingQuestionDto {
    ffi::ClosingQuestionDto {
        text: question.text,
        action: question.action.into(),
    }
}

pub fn disconnect_question(
    driver: &str,
    label: &str,
    transaction_open: bool,
    active: bool,
) -> ffi::ClosingQuestionDto {
    dto(choscordb_core::disconnect_question(
        label,
        ClosingWork {
            has_transactions: has_transactions(driver),
            transaction_open,
            active,
        },
    ))
}

pub fn close_connections_question(
    drivers: Vec<String>,
    transaction_open: bool,
) -> ffi::ClosingQuestionDto {
    dto(choscordb_core::close_connections_question(ClosingWork {
        has_transactions: drivers.iter().any(|driver| has_transactions(driver)),
        transaction_open,
        active: true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_driver_decides_if_a_question_names_a_rollback() {
        assert!(
            disconnect_question("postgres", "a", false, false)
                .text
                .contains("rolled back")
        );
        assert_eq!(
            disconnect_question("clickhouse", "a", false, false).text,
            "Disconnect a?"
        );
        let clickhouse = vec!["clickhouse".to_owned()];
        assert!(
            !close_connections_question(clickhouse.clone(), false)
                .text
                .contains("rolled back")
        );
        let mixed = [clickhouse, vec!["sqlite".into()]].concat();
        assert!(
            close_connections_question(mixed, false)
                .text
                .contains("rolled back")
        );
    }
}
