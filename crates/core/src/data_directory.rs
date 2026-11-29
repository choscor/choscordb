use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

pub const DATA_DIRECTORY_OVERRIDE: &str = "CHOSCORDB_TEST_DATA_DIR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDirectory {
    pub path: PathBuf,
    pub overridden: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum DataDirectoryError {
    #[error("{DATA_DIRECTORY_OVERRIDE} is set but empty.")]
    EmptyOverride,
    #[error("{DATA_DIRECTORY_OVERRIDE} is not valid Unicode.")]
    NonUnicodeOverride,
    #[error("{DATA_DIRECTORY_OVERRIDE} must be an absolute path: {}", .0.display())]
    RelativeOverride(PathBuf),
    #[error("{DATA_DIRECTORY_OVERRIDE} folder {} cannot be used: {source}", .path.display())]
    UnusableOverride { path: PathBuf, source: io::Error },
    #[error("The default data folder is not an absolute path: {}", .0.display())]
    RelativeDefault(PathBuf),
}

pub fn resolve_data_directory(
    override_value: Option<&OsStr>,
    platform_default: &Path,
) -> Result<DataDirectory, DataDirectoryError> {
    let Some(value) = override_value else {
        if !platform_default.is_absolute() {
            return Err(DataDirectoryError::RelativeDefault(
                platform_default.to_path_buf(),
            ));
        }
        return Ok(DataDirectory {
            path: platform_default.to_path_buf(),
            overridden: false,
        });
    };
    if value.is_empty() {
        return Err(DataDirectoryError::EmptyOverride);
    }
    let Some(text) = value.to_str() else {
        return Err(DataDirectoryError::NonUnicodeOverride);
    };
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err(DataDirectoryError::RelativeOverride(path));
    }
    if let Err(source) = fs::create_dir_all(&path) {
        return Err(DataDirectoryError::UnusableOverride { path, source });
    }
    Ok(DataDirectory {
        path,
        overridden: true,
    })
}
