#![cfg(target_os = "linux")]
mod faults;
mod seeds;

use choscordb_crash_tests::{
    acknowledge,
    documents::{KINDS, Kind, files, plan, prepare, run as run_step},
};
use choscordb_driver_api::DISK_FULL;
use faults::{Fault, Point, check, points, run};
use std::path::Path;

const CALLS: &[&str] = &["write", "fsync", "rename", "renameat2"];

fn prepared(kind: Kind) -> impl Fn(&Path, u64) {
    move |root, seed| prepare(root, plan(kind, seed)).unwrap()
}

fn verify(kind: Kind, point: Point) -> Result<(), String> {
    let steps = plan(kind, point.seed);
    let reference = tempfile::tempdir().map_err(|error| error.to_string())?;
    prepare(reference.path(), steps)?;
    let old = files(reference.path()).map_err(|error| error.to_string())?;
    run_step(reference.path(), steps[1])?;
    let new = files(reference.path()).map_err(|error| error.to_string())?;

    let run = run(&format!("{kind:?}"), point, prepared(kind));
    let answers = acknowledge::read(&run.answers).map_err(|error| error.to_string())?;
    let mut found = files(&run.root).map_err(|error| error.to_string())?;
    match (point.fault, answers.first()) {
        (Fault::Stop, None) => found.retain(|path, _| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            !name.starts_with('.')
        }),
        (Fault::Stop, Some(_)) => return Err("the worker was not stopped".into()),
        (_, None) => return Err(format!("the worker gave no answer: {:?}", run.output)),
        (_, Some(Ok(()))) => return Err("the write failed but the app reports success".into()),
        (_, Some(Err(message))) if !message.ends_with(DISK_FULL) => {
            return Err(format!(
                "the message does not name the full disk: {message}"
            ));
        }
        (_, Some(Err(_))) => {}
    }
    if found != old && found != new {
        let sizes: Vec<_> = found
            .iter()
            .map(|(path, bytes)| (path, bytes.len()))
            .collect();
        return Err(format!("the files are not one complete version: {sizes:?}"));
    }
    Ok(())
}

fn check_kinds(fault: Fault) {
    for kind in KINDS {
        println!("{kind:?}");
        let points = points(&format!("{kind:?}"), fault, CALLS, prepared(kind));
        check(&points, |point| verify(kind, point));
    }
}

#[test]
#[ignore = "needs strace; run the crash-tests stage"]
fn a_stop_at_each_write_leaves_only_complete_files() {
    check_kinds(Fault::Stop);
}

#[test]
#[ignore = "needs strace; run the crash-tests stage"]
fn a_failure_of_each_write_gives_one_clear_error_and_keeps_the_old_file() {
    check_kinds(Fault::Fail);
}
