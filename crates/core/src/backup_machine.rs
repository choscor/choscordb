use crate::BackupDirection;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RestoreSafety {
    Undone,
    OneTransaction,
    InPlace,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackupJob {
    Backup,
    Restore {
        copy_first: bool,
        safety: RestoreSafety,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackupPhase {
    #[default]
    Ready,
    Writing,
    Publishing,
    Restoring,
    Finished,
    Unchanged,
    AllOrNone,
    Partial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackupEvent {
    Start,
    Done,
    Refused,
    Stopped,
    Lost,
}

impl RestoreSafety {
    pub const ALL: [Self; 4] = [
        Self::Undone,
        Self::OneTransaction,
        Self::InPlace,
        Self::Removed,
    ];

    fn after_failure(self, event: BackupEvent) -> BackupPhase {
        match (self, event) {
            (Self::Removed, BackupEvent::Lost) => BackupPhase::Partial,
            (Self::Undone, BackupEvent::Lost) | (Self::OneTransaction, _) => BackupPhase::AllOrNone,
            (Self::Undone | Self::Removed, _) => BackupPhase::Unchanged,
            (Self::InPlace, _) => BackupPhase::Partial,
        }
    }
}

impl BackupPhase {
    pub const ALL: [Self; 8] = [
        Self::Ready,
        Self::Writing,
        Self::Publishing,
        Self::Restoring,
        Self::Finished,
        Self::Unchanged,
        Self::AllOrNone,
        Self::Partial,
    ];

    pub fn ended(self) -> bool {
        matches!(
            self,
            Self::Finished | Self::Unchanged | Self::AllOrNone | Self::Partial
        )
    }

    pub fn failure_note(self, direction: BackupDirection) -> &'static str {
        match (direction, self) {
            (BackupDirection::Backup, _) => "No backup file was written.",
            (_, Self::AllOrNone) => {
                "The restore is one transaction, so the database has all of the backup or none of it."
            }
            (_, Self::Partial) => "The database can contain part of the backup.",
            _ => "The database did not change.",
        }
    }
}

impl BackupEvent {
    pub const ALL: [Self; 5] = [
        Self::Start,
        Self::Done,
        Self::Refused,
        Self::Stopped,
        Self::Lost,
    ];
}

pub fn step(job: BackupJob, phase: BackupPhase, event: BackupEvent) -> Option<BackupPhase> {
    use BackupEvent as E;
    use BackupJob as J;
    use BackupPhase as P;
    match (job, phase, event) {
        (
            J::Restore {
                copy_first: false, ..
            },
            P::Ready,
            E::Start,
        ) => Some(P::Restoring),
        (
            J::Restore {
                copy_first: false, ..
            },
            P::Writing | P::Publishing,
            _,
        ) => None,
        (_, P::Ready, E::Start) => Some(P::Writing),
        (_, P::Writing, E::Done) => Some(P::Publishing),
        (J::Backup, P::Publishing, E::Done) => Some(P::Finished),
        (J::Restore { .. }, P::Publishing, E::Done) => Some(P::Restoring),
        (_, P::Writing | P::Publishing, E::Refused | E::Stopped | E::Lost) => Some(P::Unchanged),
        (J::Restore { .. }, P::Restoring, E::Done) => Some(P::Finished),
        (J::Restore { safety, .. }, P::Restoring, E::Refused | E::Stopped | E::Lost) => {
            Some(safety.after_failure(event))
        }
        _ => None,
    }
}
