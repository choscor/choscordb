use crate::Target;
use std::backtrace::Backtrace;
use std::panic::{AssertUnwindSafe, catch_unwind, set_hook, take_hook};
use std::sync::{Arc, Mutex, PoisonError};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub fn check(target: &Target, data: &[u8]) -> Result<(), String> {
    let turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let previous = take_hook();
    set_hook(Box::new(move |panic| {
        sink.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{panic}\n{}", Backtrace::capture()));
    }));
    let outcome = catch_unwind(AssertUnwindSafe(|| (target.run)(data)));
    set_hook(previous);
    drop(turn);
    let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    let reason = match outcome {
        Ok(Err(error)) => format!("the check itself failed: {error}"),
        Ok(Ok(())) if target.recovers_from_panics || seen.is_empty() => return Ok(()),
        _ => seen.join("\n"),
    };
    Err(format!("{}: {reason}", target.name))
}
