#![cfg(target_os = "linux")]

mod seeds;

use choscordb_core::{HistoryEntry, HistoryStatus};
use choscordb_crash_tests::{
    documents,
    engine::{Saved, Session, Step, plan, possible},
    random::Random,
};
use choscordb_driver_api::DISK_FULL;
use choscordb_storage::Storage;
use seeds::seeds;
use std::{
    fs::File,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

const DISK_VARIABLE: &str = "CHOSCORDB_SMALL_DISK";
const LARGEST_DISK: u64 = 16 * 1024 * 1024;
const PAGE: u64 = 4096;
const DISKS_FOR_EACH_SEED: u64 = 8;
const YEAR_IN_SECONDS: i64 = 365 * 24 * 60 * 60;

fn disk_seeds() -> impl Iterator<Item = u64> {
    seeds().flat_map(|seed| (0..DISKS_FOR_EACH_SEED).map(move |disk| seed * 1000 + disk))
}

static DISK: Mutex<()> = Mutex::new(());

struct SmallDisk {
    folder: tempfile::TempDir,
    _lock: MutexGuard<'static, ()>,
}

impl SmallDisk {
    fn new() -> Self {
        let lock = DISK.lock().unwrap_or_else(PoisonError::into_inner);
        let disk = std::env::var_os(DISK_VARIABLE)
            .map(PathBuf::from)
            .expect("set CHOSCORDB_SMALL_DISK to a small disk; the crash-tests stage makes one");
        Self {
            folder: tempfile::tempdir_in(disk).unwrap(),
            _lock: lock,
        }
    }

    fn data(&self) -> PathBuf {
        let data = self.folder.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        data
    }

    fn ballast(&self) -> PathBuf {
        self.folder.path().join("ballast")
    }

    fn fill(&self, free: u64) {
        let mut ballast = File::create(self.ballast()).unwrap();
        let mut written = 0;
        for size in [PAGE as usize, 1] {
            let block = vec![0; size];
            loop {
                assert!(written < LARGEST_DISK, "the disk is not small");
                match ballast.write(&block) {
                    Ok(bytes) => written += bytes as u64,
                    Err(error) if error.kind() == ErrorKind::StorageFull => break,
                    Err(error) => panic!("{error}"),
                }
            }
        }
        ballast.set_len(written.saturating_sub(free)).unwrap();
    }

    fn empty(&self) {
        std::fs::remove_file(self.ballast()).unwrap();
    }
}

fn check_message(message: &str) {
    assert!(message.ends_with(DISK_FULL), "{message}");
}

fn after_each_step(session: &mut Session, steps: &[Step], states: Vec<Saved>) -> Vec<Saved> {
    steps.iter().fold(states, |states, step| {
        let answer = session.run(step);
        if let Err(message) = &answer
            && message != "Connection no longer exists"
        {
            check_message(message);
        }
        possible(states, step, answer.is_ok())
    })
}

#[test]
#[ignore = "needs a small disk; run the crash-tests stage"]
fn a_full_disk_keeps_the_saved_work_and_saves_again_after_space_is_free() {
    let mut failures = 0;
    for seed in disk_seeds() {
        let disk = SmallDisk::new();
        let mut random = Random::new(seed);
        let steps = plan(seed);
        let (before, during) = steps.split_at(1 + random.below(steps.len() - 1));
        let mut session = Session::open(&disk.data()).unwrap();
        let states = after_each_step(&mut session, before, vec![Saved::default()]);
        disk.fill(PAGE * random.below(12) as u64);
        let states = after_each_step(&mut session, during, states);
        failures += usize::from(states.len() > 1);

        let saved = session.saved().unwrap();
        assert!(states.contains(&saved), "seed {seed}");
        drop(session);
        let mut session = Session::open(&disk.data()).unwrap();
        assert_eq!(session.saved().unwrap(), saved, "seed {seed}");

        disk.empty();
        for step in &steps {
            if saved.after(step).is_some() {
                session.run(step).unwrap();
                break;
            }
        }
    }
    assert!(failures > 0, "no save met the full disk");
}

#[test]
#[ignore = "needs a small disk; run the crash-tests stage"]
fn an_app_with_expired_history_starts_on_a_full_disk() {
    let disk = SmallDisk::new();
    let mut session = Session::open(&disk.data()).unwrap();
    let steps = plan(1);
    session.run(&steps[0]).unwrap();
    drop(session);
    let old = i64::from(i32::MAX) / 2 - YEAR_IN_SECONDS;
    let mut storage = Storage::open(disk.data().join("choscordb.sqlite")).unwrap();
    for index in 0..50 {
        let entry = HistoryEntry {
            id: format!("old-{index}"),
            profile_id: None,
            sql: "SELECT 1;".repeat(200),
            timestamp: old,
            duration_ms: 1,
            status: HistoryStatus::Completed,
            row_count: None,
            assistant: false,
        };
        assert!(storage.record_history(&entry, old).unwrap());
    }
    drop(storage);
    disk.fill(0);
    let saved = Session::open(&disk.data()).unwrap().saved().unwrap();
    assert_eq!(saved.profiles.len(), 1);
}

fn write_on_a_full_disk(kind: documents::Kind, seed: u64) -> bool {
    let disk = SmallDisk::new();
    let root: &Path = &disk.data();
    let steps = documents::plan(kind, seed);
    documents::prepare(root, steps).unwrap();
    let old = documents::files(root).unwrap();
    disk.fill(PAGE * Random::new(seed).below(8) as u64);
    let answer = documents::run(root, steps[1]);
    let found = documents::files(root).unwrap();
    match answer {
        Ok(()) => {
            let reference = tempfile::tempdir().unwrap();
            documents::prepare(reference.path(), steps).unwrap();
            documents::run(reference.path(), steps[1]).unwrap();
            assert_eq!(
                found,
                documents::files(reference.path()).unwrap(),
                "{kind:?} with seed {seed} reports a false success"
            );
            false
        }
        Err(message) => {
            check_message(&message);
            assert_eq!(found, old, "{kind:?} with seed {seed} changed the files");
            true
        }
    }
}

#[test]
#[ignore = "needs a small disk; run the crash-tests stage"]
fn a_file_or_an_export_on_a_full_disk_fails_clearly_and_keeps_the_old_file() {
    for kind in documents::KINDS {
        let failures = disk_seeds()
            .filter(|seed| write_on_a_full_disk(kind, *seed))
            .count();
        assert!(failures > 0, "{kind:?} did not meet the full disk");
    }
}
