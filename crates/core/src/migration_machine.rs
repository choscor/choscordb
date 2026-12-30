#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MigrationSafety {
    OneTransaction,
    DropCreated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MigrationPhase {
    #[default]
    Ready,
    Reading,
    Creating,
    Copying,
    Checking,
    Linking,
    Committing,
    Undoing,
    Finished,
    Unchanged,
    Partial,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MigrationEvent {
    Start,
    Done,
    Refused,
    Stopped,
    Lost,
}

impl MigrationSafety {
    pub const ALL: [Self; 2] = [Self::OneTransaction, Self::DropCreated];

    fn after_loss(self, phase: MigrationPhase) -> MigrationPhase {
        match (self, phase) {
            (Self::OneTransaction, MigrationPhase::Committing) => MigrationPhase::Unknown,
            (Self::OneTransaction, _) => MigrationPhase::Unchanged,
            (Self::DropCreated, _) => MigrationPhase::Partial,
        }
    }

    fn after_failed_undo(self) -> MigrationPhase {
        match self {
            Self::OneTransaction => MigrationPhase::Unchanged,
            Self::DropCreated => MigrationPhase::Partial,
        }
    }
}

impl MigrationPhase {
    pub const ALL: [Self; 12] = [
        Self::Ready,
        Self::Reading,
        Self::Creating,
        Self::Copying,
        Self::Checking,
        Self::Linking,
        Self::Committing,
        Self::Undoing,
        Self::Finished,
        Self::Unchanged,
        Self::Partial,
        Self::Unknown,
    ];

    pub fn ended(self) -> bool {
        matches!(
            self,
            Self::Finished | Self::Unchanged | Self::Partial | Self::Unknown
        )
    }

    fn after_success(self) -> Option<Self> {
        match self {
            Self::Reading => Some(Self::Creating),
            Self::Creating => Some(Self::Copying),
            Self::Copying => Some(Self::Checking),
            Self::Checking => Some(Self::Linking),
            Self::Linking => Some(Self::Committing),
            Self::Committing => Some(Self::Finished),
            Self::Undoing => Some(Self::Unchanged),
            Self::Ready | Self::Finished | Self::Unchanged | Self::Partial | Self::Unknown => None,
        }
    }
}

impl MigrationEvent {
    pub const ALL: [Self; 5] = [
        Self::Start,
        Self::Done,
        Self::Refused,
        Self::Stopped,
        Self::Lost,
    ];
}

pub fn step(
    safety: MigrationSafety,
    phase: MigrationPhase,
    event: MigrationEvent,
) -> Option<MigrationPhase> {
    use MigrationEvent as E;
    use MigrationPhase as P;
    match (phase, event) {
        (P::Ready, E::Start) => Some(P::Reading),
        (P::Ready, _) | (_, E::Start) => None,
        (phase, E::Done) => phase.after_success(),
        (phase, _) if phase.ended() => None,
        (P::Reading, _) => Some(P::Unchanged),
        (phase, E::Lost) => Some(safety.after_loss(phase)),
        (P::Undoing, _) => Some(safety.after_failed_undo()),
        (_, E::Refused | E::Stopped) => Some(P::Undoing),
    }
}
