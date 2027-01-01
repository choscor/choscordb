use crate::ffi;
use choscordb_core::{data_file_name, data_file_of_profile, data_file_profile};
use choscordb_driver_api::{Result, data_file_format};
use choscordb_driver_duckdb::data_file_view;
use std::path::Path;

fn opened(path: &str) -> Result<ffi::DataFileDto> {
    let profile = data_file_profile(path)?;
    let view = data_file_view(Path::new(path))?;
    Ok(ffi::DataFileDto {
        profile: crate::convert::profile(profile),
        object: view.id.0,
        label: view.qualified_name,
        error: String::new(),
    })
}

pub fn data_file(path: &str) -> ffi::DataFileDto {
    opened(path).unwrap_or_else(|error| ffi::DataFileDto {
        error: error.message,
        ..Default::default()
    })
}

pub fn data_file_path(profile_id: &str) -> String {
    data_file_of_profile(profile_id)
        .unwrap_or_default()
        .to_owned()
}

pub fn unsaved_profile_name(profile_id: &str) -> String {
    data_file_name(profile_id).unwrap_or_else(|| "Saved connection".to_owned())
}

pub fn data_file_supported(path: &str) -> bool {
    data_file_format(Path::new(path)).is_some()
}

pub fn data_file_patterns() -> String {
    choscordb_driver_api::data_file_patterns().join(" ")
}
