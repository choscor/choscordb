use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum KeyState {
    #[default]
    Foreign,
    Ours,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyEvent {
    Send,
    Refuse,
    Delete,
}

pub(crate) fn step(state: KeyState, event: KeyEvent) -> Option<KeyState> {
    match (state, event) {
        (KeyState::Foreign, KeyEvent::Send) => Some(KeyState::Ours),
        (KeyState::Ours, KeyEvent::Refuse | KeyEvent::Delete) => Some(KeyState::Foreign),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewKey {
    pub(crate) name: Vec<u8>,
    pub(crate) expires: bool,
}

#[derive(Default)]
pub(crate) struct KeyLedger(HashMap<String, HashMap<Vec<u8>, bool>>);

impl KeyLedger {
    fn state(&self, group: &str, key: &[u8]) -> KeyState {
        match self.0.get(group).and_then(|keys| keys.get(key)) {
            Some(_) => KeyState::Ours,
            None => KeyState::Foreign,
        }
    }

    pub(crate) fn record(&mut self, group: &str, key: NewKey, event: KeyEvent) -> bool {
        let Some(next) = step(self.state(group, &key.name), event) else {
            return false;
        };
        let keys = self.0.entry(group.to_owned()).or_default();
        match next {
            KeyState::Ours => keys.insert(key.name, key.expires),
            KeyState::Foreign => keys.remove(&key.name),
        };
        true
    }

    pub(crate) fn keys(&self, group: &str, limit: usize) -> Vec<NewKey> {
        let keys = self.0.get(group).into_iter().flatten().take(limit);
        keys.map(|(name, expires)| NewKey {
            name: name.clone(),
            expires: *expires,
        })
        .collect()
    }

    pub(crate) fn forget(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_ledger_moves_as_the_specification_says() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../../specs/key_restore/transitions.json"))
                .unwrap();
        let expected: BTreeSet<String> = table["transitions"]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        let mut observed = BTreeSet::new();
        for state in [KeyState::Foreign, KeyState::Ours] {
            for event in [KeyEvent::Send, KeyEvent::Refuse, KeyEvent::Delete] {
                let key = NewKey {
                    name: b"key".to_vec(),
                    expires: false,
                };
                let mut ledger = KeyLedger::default();
                if state == KeyState::Ours {
                    assert!(ledger.record("group", key.clone(), KeyEvent::Send));
                }
                let known = ledger.record("group", key.clone(), event);
                assert_eq!(known, step(state, event).is_some());
                let next = ledger.state("group", &key.name);
                if known {
                    observed.insert(format!("[\"{state:?}\",\"{event:?}\",\"{next:?}\"]"));
                } else {
                    assert_eq!(next, state);
                }
                assert_eq!(ledger.state("another group", &key.name), KeyState::Foreign);
            }
        }
        assert_eq!(observed, expected);
    }
}
