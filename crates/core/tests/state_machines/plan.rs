use choscordb_core::{
    SafetyLevel,
    plan_machine::{PlanEvent, PlanPhase, gate, present, step},
};
use std::collections::BTreeSet;

#[test]
fn plan_step_and_presentation_match_the_spec() {
    let table = crate::table::load("plan");
    table.assert_step(&PlanPhase::ALL, &PlanEvent::ALL, step);
    table.assert_present(&PlanPhase::ALL, |phase| present(phase, "detail"));
}

#[test]
fn plan_gate_matches_the_spec() {
    let actual: BTreeSet<String> = SafetyLevel::ALL
        .into_iter()
        .flat_map(|level| [("Read", true), ("Write", false)].map(|kind| (level, kind)))
        .map(|(level, (kind, reads_only))| {
            let gate = gate(level, reads_only);
            serde_json::json!([format!("{level:?}"), kind, format!("{gate:?}")]).to_string()
        })
        .collect();
    assert_eq!(actual, crate::table::load("plan").rows("gates"));
}
