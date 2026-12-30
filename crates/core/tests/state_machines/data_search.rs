use choscordb_core::data_search_machine::{
    SearchCoverage as C, SearchEvent as E, SearchPhase as P, step,
};
use std::collections::BTreeSet;

const PHASES: [P; 9] = [
    P::Ready,
    P::Listing,
    P::Choosing,
    P::Searching,
    P::Reopening,
    P::Complete,
    P::Incomplete,
    P::Cancelled,
    P::Failed,
];
const EVENTS: [E; 11] = [
    E::Start,
    E::Listed,
    E::Next,
    E::Searched,
    E::Unfinished,
    E::Lost,
    E::Reopened,
    E::Exhausted,
    E::Capped,
    E::Cancel,
    E::Broken,
];

#[test]
fn data_search_step_matches_the_spec() {
    let table = crate::table::load("data_search");
    let mut actual = BTreeSet::new();
    for coverage in [C::Full, C::Partial] {
        for phase in PHASES {
            for event in EVENTS {
                if let Some((next, left)) = step(coverage, phase, event) {
                    let row = [
                        format!("{coverage:?}"),
                        format!("{phase:?}"),
                        format!("{event:?}"),
                        format!("{next:?}"),
                        format!("{left:?}"),
                    ];
                    actual.insert(serde_json::json!(row).to_string());
                }
            }
        }
    }
    assert_eq!(actual, table.rows("transitions"));
}
