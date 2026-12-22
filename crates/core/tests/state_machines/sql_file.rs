use choscordb_core::{
    SqlFileMode,
    sql_file_machine::{SqlFileEvent as E, SqlFilePhase as P, step},
};
use std::collections::BTreeSet;

const PHASES: [P; 9] = [
    P::Ready,
    P::Beginning,
    P::Running,
    P::Committing,
    P::RollingBack,
    P::Finished,
    P::Failed,
    P::Lost,
    P::Unknown,
];
const EVENTS: [E; 5] = [E::Start, E::Done, E::Refused, E::Stopped, E::Lost];

#[test]
fn sql_file_step_matches_the_spec() {
    let table = crate::table::load("sql_file");
    let mut actual = BTreeSet::new();
    for mode in SqlFileMode::ALL {
        for phase in PHASES {
            for event in EVENTS {
                if let Some(next) = step(mode, phase, event) {
                    let row = [
                        format!("{mode:?}"),
                        format!("{phase:?}"),
                        format!("{event:?}"),
                        format!("{next:?}"),
                    ];
                    actual.insert(serde_json::json!(row).to_string());
                }
            }
        }
    }
    assert_eq!(actual, table.rows("transitions"));
}
