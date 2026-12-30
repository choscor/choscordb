use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelatedRowsState {
    Hidden,
    Loading,
    Shown,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelatedRowsEvent {
    NewTable,
    SameTable,
    NoTable,
    Loaded,
    LoadFailed,
    StaleReply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelatedRowsEffect {
    None,
    Request,
    ShowTables,
    ShowRow,
    ShowFailure,
    Hide,
}

pub type RelatedRowsTransitionError = TransitionError<RelatedRowsState, RelatedRowsEvent>;

impl RelatedRowsState {
    pub const ALL: [Self; 4] = [Self::Hidden, Self::Loading, Self::Shown, Self::Failed];
}

impl RelatedRowsEvent {
    pub const ALL: [Self; 6] = [
        Self::NewTable,
        Self::SameTable,
        Self::NoTable,
        Self::Loaded,
        Self::LoadFailed,
        Self::StaleReply,
    ];
}

pub fn step(
    state: &RelatedRowsState,
    event: &RelatedRowsEvent,
) -> Result<(RelatedRowsState, RelatedRowsEffect), RelatedRowsTransitionError> {
    use RelatedRowsEffect as F;
    use RelatedRowsEvent as E;
    use RelatedRowsState as S;
    Ok(match (*state, *event) {
        (_, E::NewTable) => (S::Loading, F::Request),
        (S::Hidden, E::NoTable) => (S::Hidden, F::None),
        (_, E::NoTable) => (S::Hidden, F::Hide),
        (S::Shown, E::SameTable) => (S::Shown, F::ShowRow),
        (S::Loading | S::Failed, E::SameTable) => (*state, F::None),
        (S::Loading, E::Loaded) => (S::Shown, F::ShowTables),
        (S::Loading, E::LoadFailed) => (S::Failed, F::ShowFailure),
        (_, E::StaleReply) => (*state, F::None),
        _ => {
            return Err(TransitionError {
                state: *state,
                event: *event,
            });
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSource {
    pub connection: u64,
    pub object: String,
    pub result: u64,
}

#[derive(Debug)]
pub struct RelatedRowsPanel {
    state: RelatedRowsState,
    source: Option<RowSource>,
    token: u64,
}

impl Default for RelatedRowsPanel {
    fn default() -> Self {
        Self {
            state: RelatedRowsState::Hidden,
            source: None,
            token: 0,
        }
    }
}

impl RelatedRowsPanel {
    pub fn state(&self) -> RelatedRowsState {
        self.state
    }

    pub fn token(&self) -> u64 {
        self.token
    }

    pub fn choose(
        &mut self,
        source: Option<RowSource>,
    ) -> Result<RelatedRowsEffect, RelatedRowsTransitionError> {
        let event = match (&self.source, &source) {
            (_, None) => RelatedRowsEvent::NoTable,
            (Some(known), Some(next))
                if known.connection == next.connection
                    && known.object == next.object
                    && (self.state != RelatedRowsState::Failed || known.result == next.result) =>
            {
                RelatedRowsEvent::SameTable
            }
            _ => RelatedRowsEvent::NewTable,
        };
        let effect = self.fire(event)?;
        if event != RelatedRowsEvent::SameTable {
            self.token += 1;
        }
        self.source = source;
        Ok(effect)
    }

    pub fn reply(
        &mut self,
        token: u64,
        loaded: bool,
    ) -> Result<RelatedRowsEffect, RelatedRowsTransitionError> {
        self.fire(
            if token != self.token || self.state != RelatedRowsState::Loading {
                RelatedRowsEvent::StaleReply
            } else if loaded {
                RelatedRowsEvent::Loaded
            } else {
                RelatedRowsEvent::LoadFailed
            },
        )
    }

    fn fire(
        &mut self,
        event: RelatedRowsEvent,
    ) -> Result<RelatedRowsEffect, RelatedRowsTransitionError> {
        let (next, effect) = step(&self.state, &event)?;
        self.state = next;
        Ok(effect)
    }
}
