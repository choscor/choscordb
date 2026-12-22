use choscordb_core::{GridHistory, GridHistoryAction, MAX_GRID_HISTORY_BYTES};
use std::collections::{HashMap, hash_map::Entry};

const LIMIT: u64 = 3;
const UNIT: u64 = MAX_GRID_HISTORY_BYTES / LIMIT;

#[derive(Clone, Copy, Debug)]
enum HistoryEvent {
    Record1,
    Record2,
    Record3,
    Record4,
    Undo,
    Redo,
    Clear,
}

const EVENTS: [HistoryEvent; 7] = [
    HistoryEvent::Record1,
    HistoryEvent::Record2,
    HistoryEvent::Record3,
    HistoryEvent::Record4,
    HistoryEvent::Undo,
    HistoryEvent::Redo,
    HistoryEvent::Clear,
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Steps {
    done: Vec<u64>,
    undone: Vec<u64>,
}

#[derive(Default)]
struct Run {
    history: GridHistory,
    sizes: HashMap<u64, u64>,
}

impl Run {
    fn fire(&mut self, event: HistoryEvent) -> bool {
        match event {
            HistoryEvent::Record1 => self.record(1),
            HistoryEvent::Record2 => self.record(2),
            HistoryEvent::Record3 => self.record(3),
            HistoryEvent::Record4 => self.record(4),
            HistoryEvent::Undo => self.history.undo().is_some(),
            HistoryEvent::Redo => self.history.redo().is_some(),
            HistoryEvent::Clear => {
                self.history.clear();
                self.sizes.clear();
                true
            }
        }
    }

    fn record(&mut self, size: u64) -> bool {
        let recorded = self
            .history
            .record(GridHistoryAction::EditCell, size * UNIT);
        for dropped in recorded.dropped {
            assert!(self.sizes.remove(&dropped).is_some(), "dropped twice");
        }
        if let Some(id) = recorded.id {
            assert!(self.sizes.insert(id, size).is_none(), "an id came back");
        }
        true
    }

    fn after(path: &[HistoryEvent]) -> Self {
        let mut run = Self::default();
        for event in path {
            run.fire(*event);
        }
        run
    }

    fn steps(path: &[HistoryEvent]) -> Steps {
        let mut back = Self::after(path);
        let mut forward = Self::after(path);
        let mut done: Vec<_> = std::iter::from_fn(|| back.history.undo())
            .map(|id| back.sizes[&id])
            .collect();
        let mut undone: Vec<_> = std::iter::from_fn(|| forward.history.redo())
            .map(|id| forward.sizes[&id])
            .collect();
        done.reverse();
        undone.reverse();
        assert_eq!(done.len() + undone.len(), back.sizes.len());
        Steps { done, undone }
    }
}

fn paths() -> HashMap<Steps, Vec<HistoryEvent>> {
    let mut known = HashMap::from([(Steps::default(), Vec::new())]);
    let mut open = vec![Vec::new()];
    while let Some(path) = open.pop() {
        for event in EVENTS {
            let mut longer = path.clone();
            longer.push(event);
            let steps = Run::steps(&longer);
            if let Entry::Vacant(new) = known.entry(steps) {
                new.insert(longer.clone());
                open.push(longer);
            }
        }
    }
    known
}

#[test]
fn undo_steps_match_the_spec_transition_table() {
    let paths = paths();
    let states: Vec<_> = paths.keys().cloned().collect();
    crate::table::load("history").assert_step(&states, &EVENTS, |from, event| {
        let mut path = paths[from].clone();
        if !Run::after(&path).fire(*event) {
            return Err("nothing to undo or redo");
        }
        path.push(*event);
        Ok(Run::steps(&path))
    });
}
