use choscordb_core::assistant_machine::{
    AssistantEvent, AssistantGrant, AssistantPhase, AssistantRuling, SessionLock, holds, rule, step,
};
use choscordb_core::{AssistantAccess, SafetyLevel};
use choscordb_sql_language::AssistantStatement;
use std::collections::BTreeSet;

#[test]
fn assistant_step_matches_the_spec() {
    crate::table::load("assistant").assert_step(&AssistantPhase::ALL, &AssistantEvent::ALL, step);
}

#[test]
fn assistant_rulings_match_the_spec() {
    let mut actual = BTreeSet::new();
    for enabled in [false, true] {
        for access in AssistantAccess::ALL {
            for safety in SafetyLevel::ALL {
                for statement in [AssistantStatement::Read, AssistantStatement::Change] {
                    for lock in [SessionLock::Available, SessionLock::Unavailable] {
                        let grant = AssistantGrant {
                            enabled,
                            access,
                            safety,
                        };
                        let row = serde_json::json!([
                            enabled,
                            format!("{access:?}"),
                            format!("{safety:?}"),
                            format!("{statement:?}"),
                            format!("{lock:?}"),
                            format!("{:?}", rule(grant, statement, lock)),
                        ]);
                        actual.insert(row.to_string());
                    }
                }
            }
        }
    }
    assert_eq!(actual, crate::table::load("assistant").rows("rulings"));
}

#[test]
fn assistant_holding_matches_the_spec() {
    let mut actual = BTreeSet::new();
    for phase in AssistantPhase::ALL {
        for ruling in AssistantRuling::ALL {
            for approved in [false, true] {
                let row = serde_json::json!([
                    format!("{phase:?}"),
                    format!("{ruling:?}"),
                    approved,
                    holds(phase, ruling, approved),
                ]);
                actual.insert(row.to_string());
            }
        }
    }
    assert_eq!(actual, crate::table::load("assistant").rows("holding"));
}
