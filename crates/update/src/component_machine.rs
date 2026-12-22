#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallPhase {
    Idle,
    Downloading,
    Installing,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallEvent {
    Start,
    Fetched,
    Installed,
    Cancelled,
    Fail,
}

pub fn step(phase: InstallPhase, event: InstallEvent) -> Option<InstallPhase> {
    use InstallEvent as E;
    use InstallPhase as P;
    match (phase, event) {
        (P::Idle | P::Failed, E::Start) => Some(P::Downloading),
        (P::Downloading, E::Fetched) => Some(P::Installing),
        (P::Installing, E::Installed) => Some(P::Idle),
        (P::Downloading | P::Installing, E::Cancelled) => Some(P::Idle),
        (P::Downloading | P::Installing, E::Fail) => Some(P::Failed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const PHASES: [InstallPhase; 4] = [
        InstallPhase::Idle,
        InstallPhase::Downloading,
        InstallPhase::Installing,
        InstallPhase::Failed,
    ];
    const EVENTS: [InstallEvent; 5] = [
        InstallEvent::Start,
        InstallEvent::Fetched,
        InstallEvent::Installed,
        InstallEvent::Cancelled,
        InstallEvent::Fail,
    ];

    #[test]
    fn step_matches_the_spec_transition_table() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../../specs/component/transitions.json"))
                .unwrap();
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
