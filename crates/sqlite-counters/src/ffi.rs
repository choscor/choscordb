use crate::StepCounters;
use rusqlite::{Connection, Statement, ffi};
use std::ffi::{CStr, c_char, c_int};

struct Reader(*mut ffi::sqlite3_stmt);

impl Reader {
    fn read<T: Copy>(&self, step: c_int, counter: c_int, empty: T) -> Option<T> {
        let mut value = empty;
        // SAFETY: the statement is alive for the life of the reader, and each caller below asks
        // for the type that SQLite writes for that counter.
        let status = unsafe {
            ffi::sqlite3_stmt_scanstatus_v2(
                self.0,
                step,
                counter,
                ffi::SQLITE_SCANSTAT_COMPLEX,
                (&raw mut value).cast(),
            )
        };
        (status == 0).then_some(value)
    }

    fn integer(&self, step: c_int, counter: c_int) -> Option<i64> {
        self.read::<i64>(step, counter, -1)
            .filter(|value| *value >= 0)
    }

    fn text(&self, step: c_int, counter: c_int) -> Option<String> {
        let text = self.read::<*const c_char>(step, counter, std::ptr::null())?;
        if text.is_null() {
            return None;
        }
        // SAFETY: SQLite returns a terminated string that it owns until the statement ends.
        let text = unsafe { CStr::from_ptr(text) };
        Some(text.to_string_lossy().into_owned())
    }

    fn step(&self, step: c_int) -> Option<StepCounters> {
        let id = self.read::<c_int>(step, ffi::SQLITE_SCANSTAT_SELECTID, -1)?;
        let named = self.text(step, ffi::SQLITE_SCANSTAT_NAME).is_some();
        Some(StepCounters {
            id,
            parent: self.read::<c_int>(step, ffi::SQLITE_SCANSTAT_PARENTID, -1)?,
            text: self
                .text(step, ffi::SQLITE_SCANSTAT_EXPLAIN)
                .unwrap_or_default(),
            estimated_rows: self
                .read::<f64>(step, ffi::SQLITE_SCANSTAT_EST, 0.0)
                .filter(|_| named),
            loops: self.integer(step, ffi::SQLITE_SCANSTAT_NLOOP),
            rows: self.integer(step, ffi::SQLITE_SCANSTAT_NVISIT),
            cycles: self.integer(step, ffi::SQLITE_SCANSTAT_NCYCLE),
        })
    }
}

pub(crate) fn counters(db: &Connection, _statement: &Statement<'_>) -> (Vec<StepCounters>, i64) {
    // SAFETY: the connection is open and stays on this thread. SQLite puts the newest statement
    // first in its list, and the borrowed statement keeps that entry alive.
    let newest = unsafe { ffi::sqlite3_next_stmt(db.handle(), std::ptr::null_mut()) };
    if newest.is_null() {
        return (Vec::new(), 0);
    }
    let reader = Reader(newest);
    let steps = (0..).map_while(|step| reader.step(step)).collect();
    let cycles = reader.integer(-1, ffi::SQLITE_SCANSTAT_NCYCLE);
    (steps, cycles.unwrap_or_default())
}
