use std::fs::File;
use std::io::{Error, ErrorKind};
use std::path::Path;

pub const DISK_FULL: &str = "The disk is full. Free some space, then try again.";
pub const DISK_NOT_SAVED: &str =
    "The disk did not save the data. Check the disk and its free space, then try again.";

const MISSING_PATH: &str = "The file or folder does not exist.";
const FOLDER: &str = "This is a folder. Choose a file.";
const DENIED_PATH: &str = "ChoscorDB has no permission to use this file or folder.";

fn without_code(text: &str) -> &str {
    text.rsplit_once(" (os error ")
        .map_or(text, |(reason, _)| reason)
}

pub fn disk_failure(error: &Error) -> String {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => DISK_FULL.into(),
        ErrorKind::NotFound => MISSING_PATH.into(),
        ErrorKind::PermissionDenied => DENIED_PATH.into(),
        _ => without_code(&error.to_string()).into(),
    }
}

pub fn readable_file_problem(path: &Path) -> Option<String> {
    match File::open(path).and_then(|file| file.metadata()) {
        Ok(found) if found.is_dir() => Some(FOLDER.into()),
        Ok(_) => None,
        Err(error) => Some(disk_failure(&error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_has_a_plain_reason_without_a_system_code() {
        assert_eq!(disk_failure(&ErrorKind::StorageFull.into()), DISK_FULL);
        assert_eq!(disk_failure(&ErrorKind::QuotaExceeded.into()), DISK_FULL);
        let denied = Error::from(ErrorKind::PermissionDenied);
        assert_eq!(disk_failure(&denied), DENIED_PATH);
        assert_eq!(disk_failure(&Error::from_raw_os_error(2)), MISSING_PATH);
        assert_eq!(disk_failure(&Error::other("busy (os error 16)")), "busy");
    }
    #[test]
    fn a_file_that_cannot_be_read_gives_its_reason_before_the_work_starts() {
        let folder = std::env::temp_dir();
        let missing = folder.join("choscordb-no-such-file.sql");
        assert_eq!(readable_file_problem(&missing), Some(MISSING_PATH.into()));
        assert_eq!(readable_file_problem(&folder), Some(FOLDER.into()));
        let itself = std::env::current_exe().unwrap();
        assert_eq!(readable_file_problem(&itself), None);
    }
}
