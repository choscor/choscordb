#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchPhase {
    #[default]
    Ready,
    Listing,
    Choosing,
    Searching,
    Reopening,
    Complete,
    Incomplete,
    Cancelled,
    Failed,
}

impl SearchPhase {
    pub fn is_ended(self) -> bool {
        matches!(
            self,
            Self::Complete | Self::Incomplete | Self::Cancelled | Self::Failed
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchCoverage {
    #[default]
    Full,
    Partial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchEvent {
    Start,
    Listed,
    Next,
    Searched,
    Unfinished,
    Lost,
    Reopened,
    Exhausted,
    Capped,
    Cancel,
    Broken,
}

pub fn step(
    coverage: SearchCoverage,
    phase: SearchPhase,
    event: SearchEvent,
) -> Option<(SearchPhase, SearchCoverage)> {
    use SearchCoverage as C;
    use SearchEvent as E;
    use SearchPhase as P;
    match (phase, event) {
        (P::Ready, E::Start) => Some((P::Listing, coverage)),
        (P::Listing, E::Listed) => Some((P::Choosing, coverage)),
        (P::Choosing, E::Next) => Some((P::Searching, coverage)),
        (P::Choosing, E::Exhausted) if coverage == C::Full => Some((P::Complete, coverage)),
        (P::Choosing, E::Exhausted) => Some((P::Incomplete, coverage)),
        (P::Choosing, E::Capped) => Some((P::Incomplete, C::Partial)),
        (P::Searching, E::Searched) => Some((P::Choosing, coverage)),
        (P::Searching, E::Unfinished) => Some((P::Choosing, C::Partial)),
        (P::Searching, E::Lost) => Some((P::Reopening, C::Partial)),
        (P::Reopening, E::Reopened) => Some((P::Choosing, coverage)),
        (_, E::Cancel) if !phase.is_ended() => Some((P::Cancelled, coverage)),
        (_, E::Broken) if !phase.is_ended() => Some((P::Failed, coverage)),
        _ => None,
    }
}
