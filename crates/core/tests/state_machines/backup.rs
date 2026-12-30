use choscordb_core::backup_machine::{
    BackupEvent as E, BackupJob as J, BackupPhase as P, RestoreSafety, step,
};
use std::collections::BTreeSet;

fn jobs() -> Vec<(String, J)> {
    let mut jobs = vec![("Backup".to_owned(), J::Backup)];
    for safety in RestoreSafety::ALL {
        for (name, copy_first) in [("Restore", false), ("CopyThenRestore", true)] {
            jobs.push((
                format!("{name}{safety:?}"),
                J::Restore { copy_first, safety },
            ));
        }
    }
    jobs
}

#[test]
fn backup_step_matches_the_spec() {
    let table = crate::table::load("backup");
    let mut actual = BTreeSet::new();
    let mut ends = BTreeSet::new();
    for phase in P::ALL {
        if phase.ended() {
            ends.insert(format!("\"{phase:?}\""));
        }
        for event in E::ALL {
            for (name, job) in jobs() {
                if let Some(next) = step(job, phase, event) {
                    let row = [
                        name,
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
