use bson::{Bson, Document};
use choscordb_driver_api::{DriverError, ErrorKind};
use choscordb_nosql::error::unreadable;

pub(crate) const NAME: &str = "MongoDB";
pub(crate) const UNAUTHORIZED: i64 = 13;
pub(crate) const NAMESPACE_NOT_FOUND: i64 = 26;
pub(crate) const COMMAND_NOT_FOUND: i64 = 59;
pub(crate) const NOT_ON_VIEW: i64 = 166;

fn kind(code: i64) -> ErrorKind {
    match code {
        18 => ErrorKind::Authentication,
        50 | 262 => ErrorKind::Timeout,
        11601 => ErrorKind::Cancelled,
        _ => ErrorKind::Query,
    }
}

pub(crate) fn has_code(error: &DriverError, code: i64) -> bool {
    error
        .vendor_code
        .as_deref()
        .is_some_and(|found| found.parse() == Ok(code))
}

pub(crate) fn whole(value: Option<&Bson>) -> Option<i64> {
    match value {
        Some(Bson::Int32(value)) => Some(i64::from(*value)),
        Some(Bson::Int64(value)) => Some(*value),
        Some(Bson::Double(value)) if value.fract() == 0.0 && value.abs() < 9e15 => {
            Some(*value as i64)
        }
        _ => None,
    }
}

fn failure(details: &Document) -> DriverError {
    let code = whole(details.get("code")).unwrap_or_default();
    match details.get_str("errmsg") {
        Ok(message) => DriverError::new(kind(code), message).with_code(code.to_string()),
        Err(_) => unreadable(NAME),
    }
}

pub(crate) fn checked(reply: Document) -> Result<Document, DriverError> {
    if whole(reply.get("ok")) != Some(1) {
        return Err(failure(&reply));
    }
    let write_error = reply
        .get_array("writeErrors")
        .ok()
        .and_then(|errors| errors.first())
        .and_then(Bson::as_document);
    let concern_error = reply.get_document("writeConcernError").ok();
    match write_error.or(concern_error) {
        Some(details) => Err(failure(details)),
        None => Ok(reply),
    }
}

pub(crate) fn flag(reply: &Document, name: &str) -> bool {
    reply.get_bool(name).unwrap_or(false)
}
