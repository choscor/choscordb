use choscordb_core::related_rows_machine::{
    RelatedRowsEffect, RelatedRowsEvent, RelatedRowsPanel, RelatedRowsState, RowSource, step,
};
use std::collections::BTreeSet;

fn source(object: &str, result: u64) -> Option<RowSource> {
    Some(RowSource {
        connection: 1,
        object: object.into(),
        result,
    })
}

#[test]
fn step_matches_the_spec_transition_table() {
    crate::table::load("related_rows").assert_step(
        &RelatedRowsState::ALL,
        &RelatedRowsEvent::ALL,
        |s, e| step(s, e).map(|(next, _)| next),
    );
}

#[test]
fn effects_match_the_spec_table() {
    let actual: BTreeSet<_> = RelatedRowsState::ALL
        .iter()
        .flat_map(|from| RelatedRowsEvent::ALL.map(|event| (*from, event)))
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
    assert_eq!(actual, crate::table::load("related_rows").rows("effects"));
}

#[test]
fn a_late_reply_never_fills_the_list_of_another_table() {
    let mut panel = RelatedRowsPanel::default();
    assert_eq!(
        panel.choose(source("orders", 1)),
        Ok(RelatedRowsEffect::Request)
    );
    let late = panel.token();
    assert_eq!(
        panel.choose(source("customers", 1)),
        Ok(RelatedRowsEffect::Request)
    );
    assert_eq!(panel.reply(late, true), Ok(RelatedRowsEffect::None));
    assert_eq!(panel.state(), RelatedRowsState::Loading);
    assert_eq!(
        panel.reply(panel.token(), true),
        Ok(RelatedRowsEffect::ShowTables)
    );
    assert_eq!(
        panel.choose(source("customers", 2)),
        Ok(RelatedRowsEffect::ShowRow)
    );
}

#[test]
fn a_failed_load_is_tried_again_only_for_a_new_result() {
    let mut panel = RelatedRowsPanel::default();
    panel.choose(source("orders", 1)).unwrap();
    assert_eq!(
        panel.reply(panel.token(), false),
        Ok(RelatedRowsEffect::ShowFailure)
    );
    assert_eq!(
        panel.choose(source("orders", 1)),
        Ok(RelatedRowsEffect::None)
    );
    assert_eq!(
        panel.choose(source("orders", 2)),
        Ok(RelatedRowsEffect::Request)
    );
}

#[test]
fn a_row_without_a_table_hides_the_list_and_drops_the_reply() {
    let mut panel = RelatedRowsPanel::default();
    panel.choose(source("orders", 1)).unwrap();
    let late = panel.token();
    assert_eq!(panel.choose(None), Ok(RelatedRowsEffect::Hide));
    assert_eq!(panel.reply(late, true), Ok(RelatedRowsEffect::None));
    assert_eq!(panel.choose(None), Ok(RelatedRowsEffect::None));
}
