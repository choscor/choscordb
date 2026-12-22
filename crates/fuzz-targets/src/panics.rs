use crate::Target;
use std::backtrace::Backtrace;
use std::panic::{AssertUnwindSafe, catch_unwind, set_hook, take_hook};
use std::sync::{Arc, Mutex, PoisonError};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

const HARNESS: [&str; 3] = ["/rustc/", "fuzz-targets/src/panics.rs", "src/main.rs"];

fn outside_harness(path: &&str) -> bool {
    !HARNESS.iter().any(|part| path.contains(part))
}

fn caller(trace: &str) -> Option<&str> {
    trace
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("at "))
        .find(outside_harness)
}

pub fn check(target: &Target, data: &[u8]) -> Result<(), String> {
    let turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let previous = take_hook();
    let contained = target.contained_faults;
    set_hook(Box::new(move |panic| {
        let trace = Backtrace::force_capture().to_string();
        let source = panic
            .location()
            .map(|location| location.file())
            .filter(outside_harness)
            .or_else(|| caller(&trace))
            .unwrap_or_default();
        if contained.is_some_and(|dependency| source.contains(dependency)) {
            return;
        }
        sink.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{panic}\n{trace}"));
    }));
    let outcome = catch_unwind(AssertUnwindSafe(|| (target.run)(data)));
    set_hook(previous);
    drop(turn);
    let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    let reason = match outcome {
        Ok(Err(error)) => format!("the check itself failed: {error}"),
        Ok(Ok(())) if seen.is_empty() => return Ok(()),
        Err(_) if seen.is_empty() => "a fault in a dependency was not contained".into(),
        _ => seen.join("\n"),
    };
    Err(format!("{}: {reason}", target.name))
}
