use crate::ffi;
use choscordb_core::row_panel_machine::{RowPanelEffect, RowPanelEvent, RowPanelState, step};

pub struct RustRowPanel(RowPanelState);

fn event(dto: ffi::RowPanelEventDto) -> Result<RowPanelEvent, String> {
    use ffi::RowPanelEventDto as D;
    Ok(match dto {
        D::OpenWithRow => RowPanelEvent::OpenWithRow,
        D::OpenWithoutRow => RowPanelEvent::OpenWithoutRow,
        D::Close => RowPanelEvent::Close,
        D::RowChosen => RowPanelEvent::RowChosen,
        D::RowLost => RowPanelEvent::RowLost,
        D::EditStarted => RowPanelEvent::EditStarted,
        D::EditEnded => RowPanelEvent::EditEnded,
        _ => return Err(format!("Unknown row panel event {}.", dto.repr)),
    })
}

fn effect_dto(effect: RowPanelEffect) -> ffi::RowPanelEffectDto {
    use ffi::RowPanelEffectDto as D;
    match effect {
        RowPanelEffect::None => D::None,
        RowPanelEffect::ShowRow => D::ShowRow,
        RowPanelEffect::ShowEmpty => D::ShowEmpty,
        RowPanelEffect::Hide => D::Hide,
        RowPanelEffect::SaveDraftThenShowRow => D::SaveDraftThenShowRow,
        RowPanelEffect::SaveDraftThenHide => D::SaveDraftThenHide,
        RowPanelEffect::DropDraftThenShowEmpty => D::DropDraftThenShowEmpty,
    }
}

pub fn row_panel_new() -> Box<RustRowPanel> {
    Box::new(RustRowPanel(RowPanelState::Closed))
}

pub fn row_panel_step(
    panel: &mut RustRowPanel,
    dto: ffi::RowPanelEventDto,
) -> ffi::RowPanelStepDto {
    let result =
        event(dto).and_then(|event| step(&panel.0, &event).map_err(|error| error.to_string()));
    let (allowed, effect, error) = match result {
        Ok((next, effect)) => {
            panel.0 = next;
            (true, effect_dto(effect), String::new())
        }
        Err(error) => (false, ffi::RowPanelEffectDto::None, error),
    };
    ffi::RowPanelStepDto {
        allowed,
        effect,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffi::{RowPanelEffectDto as Effect, RowPanelEventDto as Event};

    #[test]
    fn an_event_that_the_state_does_not_allow_changes_nothing() {
        let mut panel = row_panel_new();
        let refused = row_panel_step(&mut panel, Event::EditStarted);
        assert!(!refused.allowed);
        assert!(!refused.error.is_empty());
        assert!(!row_panel_step(&mut panel, Event { repr: 200 }).allowed);
        let opened = row_panel_step(&mut panel, Event::OpenWithRow);
        assert!(opened.allowed && opened.effect == Effect::ShowRow);
    }

    #[test]
    fn an_open_draft_is_saved_before_another_row_is_shown() {
        let mut panel = row_panel_new();
        let mut fire = |event| row_panel_step(&mut panel, event).effect;
        assert!(fire(Event::OpenWithRow) == Effect::ShowRow);
        assert!(fire(Event::EditStarted) == Effect::None);
        assert!(fire(Event::RowChosen) == Effect::SaveDraftThenShowRow);
        assert!(fire(Event::EditStarted) == Effect::None);
        assert!(fire(Event::Close) == Effect::SaveDraftThenHide);
    }
}
