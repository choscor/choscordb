use choscordb_driver_api::{
    Body, EDITS_NEED_NO_TRANSACTION, Presentation, RecoveryHint, TransitionError, counted,
    detail_or, transaction_guard,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPhase {
    Clean,
    Pending,
    Planning,
    Reviewing,
    Applying,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionPhase {
    Inactive,
    Active,
    Ending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridEditState {
    pub edits: EditPhase,
    pub transaction: TransactionPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEditEvent {
    Edit,
    Plan,
    Planned,
    PlanFailed,
    Decline,
    Apply,
    Applied,
    ApplyFailed,
    ApplyUnknown,
    Discard,
    Undo,
    Begin,
    Commit,
    Rollback,
    Ended,
    EndFailed,
    Disconnect,
}

impl EditPhase {
    pub const ALL: [Self; 7] = [
        Self::Clean,
        Self::Pending,
        Self::Planning,
        Self::Reviewing,
        Self::Applying,
        Self::Failed,
        Self::Unknown,
    ];
}

impl TransactionPhase {
    pub const ALL: [Self; 3] = [Self::Inactive, Self::Active, Self::Ending];
}

impl GridEditState {
    pub const ALL: [Self; 21] = {
        let mut all = [Self {
            edits: EditPhase::Clean,
            transaction: TransactionPhase::Inactive,
        }; 21];
        let mut index = 0;
        while index < 21 {
            all[index] = Self {
                edits: EditPhase::ALL[index / 3],
                transaction: TransactionPhase::ALL[index % 3],
            };
            index += 1;
        }
        all
    };
}

impl GridEditEvent {
    pub const ALL: [Self; 17] = [
        Self::Edit,
        Self::Plan,
        Self::Planned,
        Self::PlanFailed,
        Self::Decline,
        Self::Apply,
        Self::Applied,
        Self::ApplyFailed,
        Self::ApplyUnknown,
        Self::Discard,
        Self::Undo,
        Self::Begin,
        Self::Commit,
        Self::Rollback,
        Self::Ended,
        Self::EndFailed,
        Self::Disconnect,
    ];
}

pub type GridEditTransitionError = TransitionError<GridEditState, GridEditEvent>;

fn edit_step(state: &GridEditState, event: GridEditEvent) -> Option<EditPhase> {
    use EditPhase as P;
    use GridEditEvent as E;
    Some(match (state.edits, event) {
        (P::Clean | P::Pending | P::Reviewing | P::Failed | P::Unknown, E::Edit) => P::Pending,
        (P::Pending, E::Plan) => P::Planning,
        (P::Planning, E::Planned) => P::Reviewing,
        (P::Planning, E::PlanFailed) => P::Failed,
        (P::Reviewing, E::Decline) => P::Pending,
        (P::Reviewing, E::Apply) if state.transaction == TransactionPhase::Inactive => P::Applying,
        (P::Applying, E::Applied) => P::Clean,
        (P::Applying, E::ApplyFailed) => P::Failed,
        (P::Applying, E::ApplyUnknown) => P::Unknown,
        (P::Pending | P::Reviewing | P::Failed | P::Unknown, E::Discard) => P::Clean,
        (P::Clean | P::Pending | P::Failed, E::Undo)
            if state.transaction == TransactionPhase::Inactive =>
        {
            P::Reviewing
        }
        _ => return None,
    })
}

fn transaction_step(state: &GridEditState, event: GridEditEvent) -> Option<TransactionPhase> {
    use GridEditEvent as E;
    use TransactionPhase as T;
    let applying = state.edits == EditPhase::Applying;
    Some(match (state.transaction, event) {
        (T::Inactive, E::Begin) if !applying => T::Active,
        (T::Active, E::Commit | E::Rollback) if !applying => T::Ending,
        (T::Ending, E::Ended) => T::Inactive,
        (T::Ending, E::EndFailed) => T::Active,
        _ => return None,
    })
}

fn disconnected(edits: EditPhase) -> EditPhase {
    match edits {
        EditPhase::Planning => EditPhase::Failed,
        EditPhase::Reviewing => EditPhase::Pending,
        EditPhase::Applying => EditPhase::Unknown,
        kept => kept,
    }
}

pub fn step(
    state: &GridEditState,
    event: &GridEditEvent,
) -> Result<GridEditState, GridEditTransitionError> {
    if *event == GridEditEvent::Disconnect {
        return Ok(GridEditState {
            edits: disconnected(state.edits),
            transaction: TransactionPhase::Inactive,
        });
    }
    let edits = edit_step(state, *event).map(|edits| GridEditState { edits, ..*state });
    edits
        .or_else(|| {
            transaction_step(state, *event).map(|transaction| GridEditState {
                transaction,
                ..*state
            })
        })
        .ok_or(TransitionError {
            state: *state,
            event: *event,
        })
}

pub fn present(state: &GridEditState, detail: &str) -> Presentation {
    use EditPhase as P;
    use TransactionPhase as T;
    match (state.edits, state.transaction) {
        (P::Planning, _) => Presentation::busy(detail_or(detail, "Checking the changes…")),
        (P::Applying, _) => Presentation::busy(detail_or(detail, "Applying the changes…")),
        (_, T::Ending) => Presentation::busy(detail_or(detail, "Ending the transaction…")),
        (P::Failed, _) => Presentation {
            body: Body::None,
            ..Presentation::failed(
                "Could not apply the grid changes",
                detail,
                RecoveryHint::CorrectChanges,
            )
        },
        (P::Unknown, _) => Presentation {
            body: Body::None,
            ..Presentation::failed(
                "Could not confirm that all grid changes are saved",
                detail,
                RecoveryHint::CheckDataFirst,
            )
        },
        (P::Pending | P::Reviewing, T::Active) => Presentation::idle(EDITS_NEED_NO_TRANSACTION),
        (P::Pending | P::Reviewing, T::Inactive) => {
            Presentation::idle(detail_or(detail, "Changes pending."))
        }
        (P::Clean, _) => Presentation::idle(detail.trim()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppliedChanges {
    pub shown: bool,
    pub connected: bool,
    pub busy: bool,
    pub staged: bool,
    pub transaction_active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UndoRule {
    pub offered: bool,
    pub refusal: Option<&'static str>,
}

pub fn undo_rule(applied: AppliedChanges) -> UndoRule {
    let refusal = if !applied.connected || applied.busy {
        Some("Finish the active work, then undo the applied changes.")
    } else if applied.staged {
        Some("Apply or discard the staged changes, then undo.")
    } else {
        transaction_guard(applied.transaction_active).apply_edits
    };
    UndoRule {
        offered: applied.shown && applied.connected && !applied.staged,
        refusal,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedReport {
    pub title: &'static str,
    pub text: String,
}

pub fn applied_report(undone: bool, affected: &[u64], undo_error: &str) -> AppliedReport {
    let (title, verb) = if undone {
        ("Changes undone", "Undid")
    } else {
        ("Changes applied", "Applied")
    };
    let rows = affected.iter().copied().fold(0, u64::saturating_add);
    let mut text = format!(
        "{verb} {} ({} affected).",
        change_count_text(affected.len() as u64),
        counted(rows as usize, "row")
    );
    if !undo_error.is_empty() {
        text.push_str(&format!(" Undo is not available. {undo_error}"));
    }
    AppliedReport { title, text }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEditNote {
    PlanUnfinished,
    WorkspaceClosed,
    ReadOnly,
    NeedsConnection,
    ConnectedAgain,
    LockedCell,
}

pub fn change_count_text(count: u64) -> String {
    match count {
        0 => "No changes yet".to_owned(),
        _ => counted(count as usize, "change"),
    }
}

pub fn pending_changes_text(edited: u64, added: u64, deleted: u64) -> String {
    let parts: Vec<String> = [(edited, "edited"), (added, "added"), (deleted, "deleted")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, kind)| format!("{count} {kind}"))
        .collect();
    if parts.is_empty() {
        return "No unsaved changes".to_owned();
    }
    let total = edited.saturating_add(added).saturating_add(deleted);
    format!("{} · {}", change_count_text(total), parts.join(", "))
}

pub fn note(note: GridEditNote) -> &'static str {
    match note {
        GridEditNote::PlanUnfinished => "The change check did not finish.",
        GridEditNote::WorkspaceClosed => "The workspace closed.",
        GridEditNote::ReadOnly => "This result is read only.",
        GridEditNote::NeedsConnection => {
            "The connection is closed. Your changes are kept. Reconnect, then apply them."
        }
        GridEditNote::ConnectedAgain => "Connected again. Your changes are kept.",
        GridEditNote::LockedCell => {
            "Key values and computed values of an existing row cannot be changed here."
        }
    }
}
