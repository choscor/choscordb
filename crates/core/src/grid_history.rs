use std::collections::VecDeque;

pub const MAX_GRID_HISTORY_STEPS: usize = 200;
pub const MAX_GRID_HISTORY_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridHistoryAction {
    EditCell,
    SetNull,
    Paste,
    AddRow,
    DuplicateRow,
    DeleteRows,
    RestoreRows,
    Discard,
    ChangeStructure,
}

impl GridHistoryAction {
    fn noun(self) -> &'static str {
        match self {
            Self::EditCell => "cell edit",
            Self::SetNull => "set NULL",
            Self::Paste => "paste",
            Self::AddRow => "add row",
            Self::DuplicateRow => "duplicate row",
            Self::DeleteRows => "delete rows",
            Self::RestoreRows => "restore rows",
            Self::Discard => "discard",
            Self::ChangeStructure => "structure change",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    id: u64,
    action: GridHistoryAction,
    bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordedStep {
    pub id: Option<u64>,
    pub dropped: Vec<u64>,
}

#[derive(Debug, Default)]
pub struct GridHistory {
    done: VecDeque<Step>,
    undone: Vec<Step>,
    last_id: u64,
}

impl GridHistory {
    pub fn record(&mut self, action: GridHistoryAction, bytes: u64) -> RecordedStep {
        let mut dropped: Vec<u64> = self.undone.drain(..).map(|step| step.id).collect();
        if bytes > MAX_GRID_HISTORY_BYTES {
            dropped.extend(self.done.drain(..).map(|step| step.id));
            return RecordedStep { id: None, dropped };
        }
        let mut held = self.done.iter().map(|step| step.bytes).sum::<u64>() + bytes;
        while self.done.len() >= MAX_GRID_HISTORY_STEPS || held > MAX_GRID_HISTORY_BYTES {
            let Some(oldest) = self.done.pop_front() else {
                break;
            };
            held -= oldest.bytes;
            dropped.push(oldest.id);
        }
        self.last_id += 1;
        self.done.push_back(Step {
            id: self.last_id,
            action,
            bytes,
        });
        RecordedStep {
            id: Some(self.last_id),
            dropped,
        }
    }

    pub fn undo(&mut self) -> Option<u64> {
        let step = self.done.pop_back()?;
        self.undone.push(step);
        Some(step.id)
    }

    pub fn redo(&mut self) -> Option<u64> {
        let step = self.undone.pop()?;
        self.done.push_back(step);
        Some(step.id)
    }

    pub fn undo_label(&self) -> Option<String> {
        self.done
            .back()
            .map(|step| format!("Undo {}", step.action.noun()))
    }

    pub fn redo_label(&self) -> Option<String> {
        self.undone
            .last()
            .map(|step| format!("Redo {}", step.action.noun()))
    }

    pub fn clear(&mut self) {
        self.done.clear();
        self.undone.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(history: &mut GridHistory, action: GridHistoryAction, bytes: u64) -> u64 {
        history.record(action, bytes).id.unwrap()
    }

    #[test]
    fn undo_and_redo_walk_the_steps_in_order() {
        let mut history = GridHistory::default();
        assert_eq!((history.undo(), history.redo()), (None, None));
        let paste = id(&mut history, GridHistoryAction::Paste, 10);
        let null = id(&mut history, GridHistoryAction::SetNull, 10);
        assert_eq!(history.undo_label().as_deref(), Some("Undo set NULL"));
        assert_eq!(history.redo_label(), None);
        assert_eq!(history.undo(), Some(null));
        assert_eq!(history.undo_label().as_deref(), Some("Undo paste"));
        assert_eq!(history.redo_label().as_deref(), Some("Redo set NULL"));
        assert_eq!(history.undo(), Some(paste));
        assert_eq!(history.undo(), None);
        assert_eq!(history.redo(), Some(paste));
        assert_eq!(history.redo(), Some(null));
        assert_eq!(history.redo(), None);
    }

    #[test]
    fn a_new_step_drops_the_undone_steps() {
        let mut history = GridHistory::default();
        id(&mut history, GridHistoryAction::EditCell, 1);
        let second = id(&mut history, GridHistoryAction::EditCell, 1);
        history.undo();
        let recorded = history.record(GridHistoryAction::AddRow, 1);
        assert_eq!(recorded.dropped, [second]);
        assert_eq!(history.redo(), None);
        assert_eq!(history.undo(), recorded.id);
    }

    #[test]
    fn the_oldest_steps_leave_at_the_step_and_byte_limits() {
        let mut history = GridHistory::default();
        let first = id(&mut history, GridHistoryAction::EditCell, 1);
        for _ in 1..MAX_GRID_HISTORY_STEPS {
            assert!(
                history
                    .record(GridHistoryAction::EditCell, 1)
                    .dropped
                    .is_empty()
            );
        }
        let recorded = history.record(GridHistoryAction::EditCell, 1);
        assert_eq!(recorded.dropped, [first]);

        history.clear();
        let small = id(&mut history, GridHistoryAction::Paste, 1);
        let large = history.record(GridHistoryAction::Paste, MAX_GRID_HISTORY_BYTES);
        assert_eq!(large.dropped, [small]);
        assert_eq!(history.undo(), large.id);
        assert_eq!(history.undo(), None);
    }

    #[test]
    fn a_step_over_the_byte_limit_leaves_nothing_to_undo() {
        let mut history = GridHistory::default();
        let small = id(&mut history, GridHistoryAction::Paste, 1);
        let undone = id(&mut history, GridHistoryAction::Paste, 1);
        history.undo();
        let recorded = history.record(GridHistoryAction::Discard, MAX_GRID_HISTORY_BYTES + 1);
        assert_eq!(recorded.id, None);
        assert_eq!(recorded.dropped, [undone, small]);
        assert_eq!((history.undo_label(), history.redo_label()), (None, None));
    }

    #[test]
    fn clear_forgets_both_directions() {
        let mut history = GridHistory::default();
        id(&mut history, GridHistoryAction::DeleteRows, 1);
        let last = id(&mut history, GridHistoryAction::RestoreRows, 1);
        history.undo();
        history.clear();
        assert_eq!((history.undo(), history.redo()), (None, None));
        assert!(id(&mut history, GridHistoryAction::DuplicateRow, 1) > last);
    }
}
