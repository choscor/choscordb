#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SignalPhase {
    #[default]
    Idle,
    Raised,
    Delivered,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignalEvent {
    Raise,
    Wake,
    Acknowledge,
    Close,
}

pub(crate) fn step(phase: SignalPhase, event: SignalEvent) -> Option<SignalPhase> {
    use SignalEvent as E;
    use SignalPhase as P;
    match (phase, event) {
        (P::Idle, E::Raise) => Some(P::Raised),
        (P::Raised, E::Wake) => Some(P::Delivered),
        (P::Raised | P::Delivered, E::Acknowledge) => Some(P::Idle),
        (P::Idle | P::Raised | P::Delivered, E::Close) => Some(P::Closed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const PHASES: [SignalPhase; 4] = [
        SignalPhase::Idle,
        SignalPhase::Raised,
        SignalPhase::Delivered,
        SignalPhase::Closed,
    ];
    const EVENTS: [SignalEvent; 4] = [
        SignalEvent::Raise,
        SignalEvent::Wake,
        SignalEvent::Acknowledge,
        SignalEvent::Close,
    ];

    #[test]
    fn step_matches_the_spec_transition_table() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../../specs/signal/transitions.json")).unwrap();
        let expected: BTreeSet<String> = table["transitions"]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        let actual: BTreeSet<String> = PHASES
            .into_iter()
            .flat_map(|phase| EVENTS.map(|event| (phase, event)))
            .filter_map(|(phase, event)| {
                let next = step(phase, event)?;
                Some(
                    serde_json::json!([
                        format!("{phase:?}"),
                        format!("{event:?}"),
                        format!("{next:?}")
                    ])
                    .to_string(),
                )
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
