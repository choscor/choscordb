#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionMode {
    Own,
    OnDemand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionPhase {
    Empty,
    Connecting,
    Ready,
    Working,
    Stopping,
    Lost,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionEvent {
    Start,
    Connected,
    ConnectFail,
    Done,
    StoreLost,
    Interrupt,
    Stopped,
    StopFail,
    Close,
}

pub(crate) fn step(
    mode: SessionMode,
    phase: SessionPhase,
    event: SessionEvent,
) -> Option<SessionPhase> {
    use SessionEvent as E;
    use SessionPhase as P;
    let without_store = match mode {
        SessionMode::Own => P::Lost,
        SessionMode::OnDemand => P::Empty,
    };
    match (phase, event) {
        (P::Empty, E::Start) if mode == SessionMode::OnDemand => Some(P::Connecting),
        (P::Ready, E::Start) | (P::Connecting, E::Connected) => Some(P::Working),
        (P::Connecting, E::ConnectFail | E::Interrupt) => Some(P::Empty),
        (P::Working, E::Done) | (P::Stopping, E::Stopped) => Some(P::Ready),
        (P::Working, E::StoreLost) | (P::Stopping, E::StopFail) => Some(without_store),
        (P::Working, E::Interrupt) => Some(P::Stopping),
        (P::Empty | P::Ready | P::Lost, E::Close) => Some(P::Closed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const MODES: [SessionMode; 2] = [SessionMode::Own, SessionMode::OnDemand];
    const PHASES: [SessionPhase; 7] = [
        SessionPhase::Empty,
        SessionPhase::Connecting,
        SessionPhase::Ready,
        SessionPhase::Working,
        SessionPhase::Stopping,
        SessionPhase::Lost,
        SessionPhase::Closed,
    ];
    const EVENTS: [SessionEvent; 9] = [
        SessionEvent::Start,
        SessionEvent::Connected,
        SessionEvent::ConnectFail,
        SessionEvent::Done,
        SessionEvent::StoreLost,
        SessionEvent::Interrupt,
        SessionEvent::Stopped,
        SessionEvent::StopFail,
        SessionEvent::Close,
    ];

    #[test]
    fn step_matches_the_spec_transition_table() {
        let table: serde_json::Value = serde_json::from_str(include_str!(
            "../../../specs/store_session/transitions.json"
        ))
        .unwrap();
        let expected: BTreeSet<String> = table["transitions"]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        let mut actual = BTreeSet::new();
        for mode in MODES {
            for phase in PHASES {
                for event in EVENTS {
                    if let Some(next) = step(mode, phase, event) {
                        let row = serde_json::json!([
                            format!("{mode:?}"),
                            format!("{phase:?}"),
                            format!("{event:?}"),
                            format!("{next:?}")
                        ]);
                        actual.insert(row.to_string());
                    }
                }
            }
        }
        assert_eq!(actual, expected);
    }
}
