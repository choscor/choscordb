use choscordb_driver_api::{DriverError, ErrorKind, Result, data_file_format, data_file_patterns};
use choscordb_storage::{ConnectionProfile, ProfileConfiguration, SafetyLevel};
use std::path::Path;

const PROFILE_PREFIX: &str = "file:";
const MAX_PROFILE_ID_BYTES: usize = 256;

fn unusable(message: String) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

fn profile_id(path: &str) -> String {
    let id = format!("{PROFILE_PREFIX}{path}");
    if id.len() <= MAX_PROFILE_ID_BYTES {
        id
    } else {
        uuid::Uuid::new_v4().to_string()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn data_file_profile(path: &str) -> Result<ConnectionProfile> {
    let file = Path::new(path);
    if !file.is_absolute() {
        return Err(unusable("Enter the full path of the data file.".into()));
    }
    if data_file_format(file).is_none() {
        return Err(unusable(format!(
            "ChoscorDB opens these data files: {}.",
            data_file_patterns().join(", ")
        )));
    }
    if std::fs::metadata(file).is_ok_and(|found| found.len() == 0) {
        return Err(unusable(
            "The file is empty. Choose a file with rows.".into(),
        ));
    }
    Ok(ConnectionProfile {
        id: profile_id(path),
        name: file_name(file),
        group_id: None,
        credential_ref: None,
        proxy_credential_ref: None,
        ssh_jump_credential_refs: Default::default(),
        ssh_jump_private_key_refs: Default::default(),
        environment: Default::default(),
        environment_label: None,
        color: Default::default(),
        safety: SafetyLevel::ReadOnly,
        assistant: Default::default(),
        tls_credential_ref: None,
        ssh_credential_ref: None,
        ssh_private_key_ref: None,
        configuration: ProfileConfiguration::Duckdb {
            path: path.into(),
            read_only: true,
        },
        row_limit: 0,
    })
}

pub fn data_file_of_profile(profile_id: &str) -> Option<&str> {
    let path = profile_id.strip_prefix(PROFILE_PREFIX)?;
    data_file_format(Path::new(path)).map(|_| path)
}

pub fn data_file_name(profile_id: &str) -> Option<String> {
    data_file_of_profile(profile_id).map(|path| file_name(Path::new(path)))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_data_file_gives_a_read_only_profile_that_names_its_file() {
        let profile = data_file_profile("/data/sales 2026.csv").unwrap();
        assert_eq!(profile.name, "sales 2026.csv");
        assert_eq!(profile.safety, SafetyLevel::ReadOnly);
        assert_eq!(
            data_file_of_profile(&profile.id),
            Some("/data/sales 2026.csv")
        );
        assert_eq!(
            data_file_name(&profile.id).as_deref(),
            Some("sales 2026.csv")
        );
        profile.validate().unwrap();
    }

    #[test]
    fn an_empty_file_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("empty.csv");
        std::fs::write(&file, "").unwrap();
        let refused = data_file_profile(file.to_str().unwrap()).unwrap_err();
        assert_eq!(
            refused.message,
            "The file is empty. Choose a file with rows."
        );
    }

    #[test]
    fn a_long_path_opens_without_a_lasting_identity() {
        let path = format!("/{}/a.csv", "folder/".repeat(60));
        let profile = data_file_profile(&path).unwrap();
        assert_eq!(data_file_of_profile(&profile.id), None);
        profile.validate().unwrap();
    }

    #[test]
    fn another_file_or_a_partial_path_is_refused() {
        for path in ["sales.csv", "", "/data/sales.xlsx", "/data"] {
            assert_eq!(
                data_file_profile(path).unwrap_err().kind,
                ErrorKind::InvalidInput,
                "{path}"
            );
        }
        assert_eq!(data_file_of_profile("file:/data/sales.xlsx"), None);
        assert_eq!(data_file_of_profile("5a1f"), None);
    }
}
