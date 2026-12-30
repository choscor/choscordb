use crate::error::invalid;
use crate::object::quote;
use crate::session::Db;
use choscordb_driver_api::{DriverError, ErrorKind, Result};
use std::path::{Path, PathBuf};

const TARGET: &str = "choscordb_backup";

fn remove_partial(file: &Path) -> Result<()> {
    let mut log = file.as_os_str().to_owned();
    log.push(".wal");
    for leftover in [file.to_path_buf(), PathBuf::from(log)] {
        match std::fs::remove_file(&leftover) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(DriverError::new(
                    ErrorKind::Internal,
                    format!(
                        "The incomplete backup {} cannot be removed: {error}",
                        leftover.display()
                    ),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn current_database(db: &Db) -> Result<String> {
    db.first("SELECT current_database()", &[])?
        .and_then(|row| row.into_iter().next().flatten())
        .ok_or_else(|| DriverError::new(ErrorKind::Internal, "DuckDB did not name its database"))
}

pub(crate) fn copy_database(db: &mut Db, file: &Path) -> Result<()> {
    let path = file
        .to_str()
        .ok_or_else(|| invalid("The backup path must be UTF-8 text."))?;
    if file.exists() {
        return Err(invalid(
            "Choose a new file. DuckDB cannot back up into an existing file.",
        ));
    }
    let source = current_database(db)?;
    db.run(&format!(
        "ATTACH '{}' AS {TARGET} (READ_WRITE)",
        path.replace('\'', "''")
    ))?;
    let copied = db.run(&format!(
        "COPY FROM DATABASE {} TO {TARGET}",
        quote(&source)
    ));
    let detached = db.run(&format!("DETACH {TARGET}"));
    match copied.and(detached) {
        Ok(()) => Ok(()),
        Err(error) => {
            remove_partial(file)?;
            Err(error)
        }
    }
}
