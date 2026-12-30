use choscordb_core::row_panel_machine::{RowPanelEffect, RowPanelEvent, RowPanelState, step};
use std::collections::BTreeSet;

#[test]
fn step_matches_the_spec_transition_table() {
    crate::table::load("row_panel").assert_step(
        &RowPanelState::ALL,
        &RowPanelEvent::ALL,
        |s, e| step(s, e).map(|(next, _)| next),
    );
}

#[test]
fn effects_match_the_spec_table() {
    let actual: BTreeSet<_> = RowPanelState::ALL
        .iter()
        .flat_map(|from| RowPanelEvent::ALL.map(|event| (*from, event)))
        .filter_map(|(from, event)| {
            let (_, effect) = step(&from, &event).ok()?;
            Some(
                serde_json::json!([
                    format!("{from:?}"),
                    format!("{event:?}"),
                    format!("{effect:?}")
                ])
                .to_string(),
            )
        })
        .collect();
    assert_eq!(actual, crate::table::load("row_panel").rows("effects"));
}

#[test]
fn a_draft_is_never_open_when_the_panel_shows_another_row() {
    for event in [
        RowPanelEvent::RowChosen,
        RowPanelEvent::RowLost,
        RowPanelEvent::Close,
    ] {
        let (next, effect) = step(&RowPanelState::Editing, &event).unwrap();
        assert_ne!(next, RowPanelState::Editing);
        assert!(matches!(
            effect,
            RowPanelEffect::SaveDraftThenShowRow
                | RowPanelEffect::SaveDraftThenHide
                | RowPanelEffect::DropDraftThenShowEmpty
        ));
    }
}
