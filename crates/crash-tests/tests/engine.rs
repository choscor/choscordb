#![cfg(target_os = "linux")]
mod faults;
mod seeds;

use choscordb_crash_tests::{
    acknowledge,
    engine::{Saved, Session, plan, possible},
};
use choscordb_driver_api::{DISK_FULL, DISK_NOT_SAVED};
use faults::{Fault, Point, Run, check, points, run};

fn no_files(_: &std::path::Path, _: u64) {}

fn read_back(run: &Run) -> Result<(Saved, usize), String> {
    let mut session = Session::open(&run.root).map_err(|error| error.to_string())?;
    let saved = session.saved()?;
    let passwords = session
        .stored_passwords()
        .map_err(|error| error.to_string())?;
    Ok((saved, passwords))
}

fn verify(point: Point) -> Result<(), String> {
    let run = run("engine", point, no_files);
    let steps = plan(point.seed);
    let mut answers = acknowledge::read(&run.answers).map_err(|error| error.to_string())?;
    if point.fault == Fault::Stop {
        if run.output.status.success() {
            return Err("the worker was not stopped".into());
        }
        if answers.len() < steps.len() {
            answers.push(Err("stopped".into()));
        }
    } else {
        if answers.len() != steps.len() + 1 {
            return Err(format!("the worker ended early: {:?}", run.output));
        }
        if let Err(error) = answers.pop().unwrap_or(Ok(())) {
            return Err(format!("the same session cannot read its data: {error}"));
        }
        let failures: Vec<&String> = answers.iter().filter_map(|a| a.as_ref().err()).collect();
        if let Some(message) = failures.iter().find(|message| {
            !message.ends_with(DISK_FULL)
                && !message.ends_with(DISK_NOT_SAVED)
                && message.as_str() != "Connection no longer exists"
        }) {
            return Err(format!(
                "the message does not name the full disk: {message}"
            ));
        }
    }
    let (saved, passwords) = read_back(&run)?;
    let states = steps
        .iter()
        .zip(&answers)
        .fold(vec![Saved::default()], |states, (step, answer)| {
            possible(states, step, answer.is_ok())
        });
    if !states.contains(&saved) {
        return Err(format!("the data is not a confirmed state: {answers:?}"));
    }
    let expected = saved
        .profiles
        .values()
        .filter(|(_, secret)| secret.is_some())
        .count();
    if passwords != expected {
        return Err(format!("{passwords} stored passwords, {expected} in use"));
    }
    Ok(())
}

#[test]
#[ignore = "needs strace; run the crash-tests stage"]
fn a_stop_at_each_write_keeps_the_confirmed_tabs_and_connections() {
    let calls = ["pwrite64", "fdatasync", "fsync", "unlink"];
    check(&points("engine", Fault::Stop, &calls, no_files), verify);
}

#[test]
#[ignore = "needs strace; run the crash-tests stage"]
fn a_failure_of_each_write_gives_one_clear_error_and_no_false_success() {
    let calls = ["pwrite64", "fdatasync", "fsync"];
    check(&points("engine", Fault::Fail, &calls, no_files), verify);
}
