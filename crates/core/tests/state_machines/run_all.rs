use choscordb_core::run_all_machine::{
    RunAll, RunAllEffect, RunAllEvent, RunAllState, RunAllStatement, step,
};
use std::collections::BTreeSet;

fn statements(count: usize) -> Vec<RunAllStatement> {
    (1..=count)
        .map(|number| RunAllStatement {
            sql: format!("SELECT {number}"),
            label: format!("Query {number}"),
        })
        .collect()
}

#[test]
fn run_all_step_matches_the_spec() {
    let mut actual = BTreeSet::new();
    for state in RunAllState::ALL {
        for event in RunAllEvent::ALL {
            for waiting in [true, false] {
                for stop in [true, false] {
                    if let Ok((next, effect)) = step(state, event, waiting, stop) {
                        actual.insert(
                            serde_json::json!([
                                format!("{state:?}"),
                                format!("{event:?}"),
                                if waiting { "Waiting" } else { "Last" },
                                if stop {
                                    "StopOnError"
                                } else {
                                    "ContinueOnError"
                                },
                                format!("{next:?}"),
                                format!("{effect:?}"),
                            ])
                            .to_string(),
                        );
                    }
                }
            }
        }
    }
    assert_eq!(actual, crate::table::load("run_all").rows("transitions"));
}

#[test]
fn each_statement_runs_one_time_and_in_order() {
    let mut run = RunAll::default();
    let mut step = run.start(statements(3)).unwrap();
    for number in 1..=3 {
        assert_eq!(step.effect, RunAllEffect::Submit);
        assert_eq!(step.statement.unwrap().sql, format!("SELECT {number}"));
        assert!(run.is_active());
        step = run.report(RunAllEvent::Succeeded, true).unwrap();
    }
    assert_eq!(step.effect, RunAllEffect::End);
    assert!(!run.is_active());
}

#[test]
fn a_second_run_cannot_replace_the_waiting_statements() {
    let mut run = RunAll::default();
    run.start(statements(3)).unwrap();
    assert!(run.start(statements(1)).is_err());
    let next = run.report(RunAllEvent::Succeeded, true).unwrap();
    assert_eq!(next.statement.unwrap().sql, "SELECT 2");
}

#[test]
fn a_result_with_more_rows_is_read_before_the_next_statement() {
    let mut run = RunAll::default();
    run.start(statements(2)).unwrap();
    let read = run.report(RunAllEvent::MoreRows, true).unwrap();
    assert_eq!(read.effect, RunAllEffect::ReadRest);
    let next = run.report(RunAllEvent::Succeeded, true).unwrap();
    assert_eq!(next.statement.unwrap().sql, "SELECT 2");
    let last = run.report(RunAllEvent::MoreRows, true).unwrap();
    assert_eq!(last.effect, RunAllEffect::End);
}

#[test]
fn an_early_end_says_how_many_statements_did_not_run() {
    let end = |count, event| {
        let mut run = RunAll::default();
        run.start(statements(count)).unwrap();
        let step = run.report(event, true).unwrap();
        assert_eq!(step.effect, RunAllEffect::EndEarly);
        assert!(!run.is_active());
        step.message
    };
    assert_eq!(
        end(2, RunAllEvent::Failed),
        "Run all stopped at the failed statement. 1 statement did not run."
    );
    assert_eq!(
        end(4, RunAllEvent::Interrupted),
        "Run all stopped. 3 statements did not run."
    );
}

#[test]
fn a_stop_wins_over_a_statement_that_just_completed() {
    let mut run = RunAll::default();
    run.start(statements(3)).unwrap();
    assert!(run.can_stop());
    run.report(RunAllEvent::StopRequested, true).unwrap();
    assert!(run.is_active() && !run.can_stop());
    let end = run.report(RunAllEvent::Succeeded, false).unwrap();
    assert_eq!(end.effect, RunAllEffect::EndEarly);
    assert_eq!(end.message, "Run all stopped. 2 statements did not run.");
}
