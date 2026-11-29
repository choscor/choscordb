use crate::ffi::DataDirectoryDto;
use choscordb_core::{DATA_DIRECTORY_OVERRIDE, resolve_data_directory};
use std::path::Path;

pub fn application_data_directory(platform_default: &str) -> DataDirectoryDto {
    let override_value = std::env::var_os(DATA_DIRECTORY_OVERRIDE);
    match resolve_data_directory(override_value.as_deref(), Path::new(platform_default)) {
        Ok(directory) => DataDirectoryDto {
            path: directory.path.to_string_lossy().into_owned(),
            overridden: directory.overridden,
            error: String::new(),
        },
        Err(error) => DataDirectoryDto {
            path: String::new(),
            overridden: override_value.is_some(),
            error: error.to_string(),
        },
    }
}
