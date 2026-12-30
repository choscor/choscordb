use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPanelState {
    Closed,
    Empty,
    Showing,
    Editing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPanelEvent {
    OpenWithRow,
    OpenWithoutRow,
    Close,
    RowChosen,
    RowLost,
    EditStarted,
    EditEnded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPanelEffect {
    None,
    ShowRow,
    ShowEmpty,
    Hide,
    SaveDraftThenShowRow,
    SaveDraftThenHide,
    DropDraftThenShowEmpty,
}

pub type RowPanelTransitionError = TransitionError<RowPanelState, RowPanelEvent>;

impl RowPanelState {
    pub const ALL: [Self; 4] = [Self::Closed, Self::Empty, Self::Showing, Self::Editing];
}

impl RowPanelEvent {
    pub const ALL: [Self; 7] = [
        Self::OpenWithRow,
        Self::OpenWithoutRow,
        Self::Close,
        Self::RowChosen,
        Self::RowLost,
        Self::EditStarted,
        Self::EditEnded,
    ];
}

pub fn step(
    state: &RowPanelState,
    event: &RowPanelEvent,
) -> Result<(RowPanelState, RowPanelEffect), RowPanelTransitionError> {
    use RowPanelEffect as F;
    use RowPanelEvent as E;
    use RowPanelState as S;
    Ok(match (*state, *event) {
        (S::Closed, E::OpenWithRow) => (S::Showing, F::ShowRow),
        (S::Closed, E::OpenWithoutRow) => (S::Empty, F::ShowEmpty),
        (S::Closed, E::Close | E::RowChosen | E::RowLost) => (S::Closed, F::None),
        (S::Empty | S::Showing, E::Close) => (S::Closed, F::Hide),
        (S::Empty | S::Showing, E::RowChosen) => (S::Showing, F::ShowRow),
        (S::Empty, E::RowLost) => (S::Empty, F::None),
        (S::Showing, E::RowLost) => (S::Empty, F::ShowEmpty),
        (S::Showing, E::EditStarted) => (S::Editing, F::None),
        (S::Editing, E::EditEnded) => (S::Showing, F::None),
        (S::Editing, E::Close) => (S::Closed, F::SaveDraftThenHide),
        (S::Editing, E::RowChosen) => (S::Showing, F::SaveDraftThenShowRow),
        (S::Editing, E::RowLost) => (S::Empty, F::DropDraftThenShowEmpty),
        _ => {
            return Err(TransitionError {
                state: *state,
                event: *event,
            });
        }
    })
}
