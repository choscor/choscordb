use crate::normalize;
use choscordb_driver_api::{DriverError, EDITS_NEED_NO_TRANSACTION, ErrorKind, Result};
use rusqlite::{
    Connection as Db, MAIN_DB, OpenFlags,
    backup::{Backup, StepResult},
};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const PAGES_PER_STEP: i32 = 256;
const FILE_HEADER: &[u8; 16] = b"SQLite format 3\0";

fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

fn check_header(file: &Path) -> Result<()> {
    let mut header = Vec::with_capacity(FILE_HEADER.len());
    std::fs::File::open(file)
        .and_then(|source| {
            source
                .take(FILE_HEADER.len() as u64)
                .read_to_end(&mut header)
        })
        .map_err(|error| {
            DriverError::new(
                ErrorKind::Io,
                format!("{} cannot be read: {error}", file.display()),
            )
        })?;
    if header == FILE_HEADER {
        Ok(())
    } else {
        Err(invalid("The backup file is not a SQLite database."))
    }
}

fn check_target(db: &Db, file: &Path) -> Result<()> {
    if !db.is_autocommit() {
        return Err(invalid(EDITS_NEED_NO_TRANSACTION));
    }
    let locked: bool = db
        .query_row("PRAGMA query_only", [], |row| row.get(0))
        .map_err(normalize)?;
    if locked || db.is_readonly(MAIN_DB).map_err(normalize)? {
        return Err(DriverError::new(
            ErrorKind::Unsupported,
            "This connection is read-only. A restore can change data.",
        ));
    }
    let open = db.path().filter(|path| !path.is_empty()).map(Path::new);
    let same = open
        .and_then(|open| open.canonicalize().ok())
        .is_some_and(|open| file.canonicalize().is_ok_and(|file| file == open));
    if same {
        return Err(invalid(
            "The backup file is the open database. Choose a different file.",
        ));
    }
    Ok(())
}

fn open_source(file: &Path) -> Result<Db> {
    check_header(file)?;
    let source = Db::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(choscordb_sqlite_counters::quiet)
        .map_err(normalize)?;
    let damage: String = source
        .query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))
        .map_err(normalize)?;
    if damage != "ok" {
        return Err(invalid(&format!("The backup file is damaged: {damage}")));
    }
    Ok(source)
}

pub(crate) fn restore(db: &mut Db, file: &Path, cancelled: &AtomicBool) -> Result<()> {
    check_target(db, file)?;
    let source = open_source(file)?;
    let backup = Backup::new(&source, db).map_err(normalize)?;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(DriverError::new(
                ErrorKind::Cancelled,
                "The restore was cancelled.",
            ));
        }
        match backup.step(PAGES_PER_STEP).map_err(normalize)? {
            StepResult::Done => return Ok(()),
            StepResult::More => {}
            _ => {
                return Err(DriverError::new(
                    ErrorKind::Query,
                    "Another program uses the database. Close it, then try again.",
                ));
            }
        }
    }
}
