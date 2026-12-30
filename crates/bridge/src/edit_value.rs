use super::{convert, ffi};
use choscordb_driver_api::{NosqlEngine, parse_grid_edit_value_checked};
use choscordb_sql_language::parse_nosql_value;

pub fn parse_grid_edit_value_policy(
    driver: &str,
    database_type: &str,
    text: &str,
) -> ffi::ParsedGridEditValueDto {
    let parsed = match NosqlEngine::from_id(driver) {
        Some(engine) => parse_nosql_value(engine, database_type, text),
        None => parse_grid_edit_value_checked(database_type, text),
    };
    match parsed {
        Ok(value) => ffi::ParsedGridEditValueDto {
            valid: true,
            cell: convert::cell(value),
            error: String::new(),
        },
        Err(error) => ffi::ParsedGridEditValueDto {
            error,
            ..Default::default()
        },
    }
}
