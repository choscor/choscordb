use choscordb_core::migration_machine::{MigrationEvent, MigrationPhase, MigrationSafety, step};
use std::collections::BTreeSet;

#[test]
fn migration_step_matches_the_spec() {
    let table = crate::table::load("migration");
    let mut actual = BTreeSet::new();
    let mut ends = BTreeSet::new();
    for phase in MigrationPhase::ALL {
        if phase.ended() {
            ends.insert(format!("\"{phase:?}\""));
        }
        for event in MigrationEvent::ALL {
            for safety in MigrationSafety::ALL {
                if let Some(next) = step(safety, phase, event) {
                    let row = [
                        format!("{safety:?}"),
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
    assert_eq!(ends, table.rows("ends"));
}
