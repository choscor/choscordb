#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosingQuestion {
    pub text: String,
    pub action: &'static str,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ClosingWork {
    pub has_transactions: bool,
    pub transaction_open: bool,
    pub active: bool,
}

pub fn disconnect_question(label: &str, work: ClosingWork) -> ClosingQuestion {
    let mut text = format!("Disconnect {label}?");
    if work.has_transactions {
        text.push_str(" Any uncommitted transaction will be rolled back.");
    }
    if work.active {
        text.push_str(" Active query, fetch, or export work will be cancelled.");
    }
    ClosingQuestion {
        text,
        action: if work.transaction_open {
            "Roll back and disconnect"
        } else {
            "Disconnect"
        },
    }
}

pub fn close_connections_question(work: ClosingWork) -> ClosingQuestion {
    let (text, action) = if work.transaction_open {
        (
            "Uncommitted transactions will be rolled back and active work cancelled.",
            "Roll back and close",
        )
    } else if work.has_transactions {
        (
            "Active database work will be cancelled and any uncommitted changes rolled back.",
            "Cancel work and close",
        )
    } else {
        (
            "Active database work will be cancelled.",
            "Cancel work and close",
        )
    };
    ClosingQuestion {
        text: text.into(),
        action,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_names_a_rollback_only_when_the_database_has_transactions() {
        for active in [false, true] {
            let mut work = ClosingWork {
                active,
                ..Default::default()
            };
            assert!(!disconnect_question("logs", work).text.contains("rolled"));
            assert!(!close_connections_question(work).text.contains("rolled"));
            work.has_transactions = true;
            assert!(disconnect_question("logs", work).text.contains("rolled"));
            assert!(close_connections_question(work).text.contains("rolled"));
        }
    }

    #[test]
    fn a_question_states_active_work_and_an_open_transaction() {
        let work = ClosingWork {
            has_transactions: true,
            transaction_open: true,
            active: true,
        };
        let question = disconnect_question("shop", work);
        assert_eq!(
            question.text,
            "Disconnect shop? Any uncommitted transaction will be rolled back. Active query, fetch, or export work will be cancelled."
        );
        assert_eq!(question.action, "Roll back and disconnect");
        assert_eq!(
            close_connections_question(work).action,
            "Roll back and close"
        );
        let idle = disconnect_question("logs", ClosingWork::default());
        assert_eq!(
            (idle.text.as_str(), idle.action),
            ("Disconnect logs?", "Disconnect")
        );
    }
}
