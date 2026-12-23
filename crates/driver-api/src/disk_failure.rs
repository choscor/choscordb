use std::io::{Error, ErrorKind};

pub const DISK_FULL: &str = "The disk is full. Free some space, then try again.";
pub const DISK_NOT_SAVED: &str =
    "The disk did not save the data. Check the disk and its free space, then try again.";

pub fn disk_failure(error: &Error) -> String {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => DISK_FULL.into(),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_gives_the_remedy_and_other_failures_keep_their_text() {
        assert_eq!(disk_failure(&ErrorKind::StorageFull.into()), DISK_FULL);
        assert_eq!(disk_failure(&ErrorKind::QuotaExceeded.into()), DISK_FULL);
        let denied = Error::from(ErrorKind::PermissionDenied);
        assert_eq!(disk_failure(&denied), denied.to_string());
    }
}
