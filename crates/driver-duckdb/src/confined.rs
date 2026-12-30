use crate::error::OPEN_WITH_OTHER_SETTINGS;
use choscordb_driver_api::{DriverError, ErrorKind, Result};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub(crate) const SETTINGS: [(&str, &str); 2] = [
    ("enable_external_access", "false"),
    ("lock_configuration", "true"),
];
const LIMIT: Duration = Duration::from_secs(25);

struct Sessions {
    open: usize,
    closed: u64,
}

static SESSIONS: Mutex<Sessions> = Mutex::new(Sessions { open: 0, closed: 0 });
static CLOSED: Condvar = Condvar::new();

fn sessions() -> MutexGuard<'static, Sessions> {
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Confined(());

impl Confined {
    pub(crate) fn new() -> Self {
        sessions().open += 1;
        Self(())
    }
}

impl Drop for Confined {
    fn drop(&mut self) {
        let mut sessions = sessions();
        sessions.open -= 1;
        sessions.closed += 1;
        CLOSED.notify_all();
    }
}

pub(crate) fn in_use(error: DriverError) -> DriverError {
    if error.message != OPEN_WITH_OTHER_SETTINGS {
        return error;
    }
    DriverError::new(
        ErrorKind::Unsupported,
        "This DuckDB file is open in ChoscorDB, and DuckDB does not allow a limited connection beside it. The person must disconnect it in ChoscorDB first.",
    )
}

pub(crate) fn data_file_refused() -> DriverError {
    DriverError::new(
        ErrorKind::Unsupported,
        "A limited connection cannot read a CSV or Parquet file, because DuckDB must then block all files. Load the file into a DuckDB database first.",
    )
}

pub(crate) fn open_beside_confined<T>(open: impl Fn() -> Result<T>) -> Result<T> {
    let deadline = Instant::now() + LIMIT;
    loop {
        let (busy, seen) = {
            let sessions = sessions();
            (sessions.open > 0, sessions.closed)
        };
        let opened = open();
        let left = deadline.saturating_duration_since(Instant::now());
        match opened {
            Err(error) if busy && error.message == OPEN_WITH_OTHER_SETTINGS && !left.is_zero() => {
                drop(
                    CLOSED
                        .wait_timeout_while(sessions(), left, |sessions| sessions.closed == seen)
                        .unwrap_or_else(PoisonError::into_inner),
                );
            }
            opened => return opened,
        }
    }
}
