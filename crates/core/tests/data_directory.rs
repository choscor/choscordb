use choscordb_core::{
    DATA_DIRECTORY_OVERRIDE, DataDirectory, DataDirectoryError, resolve_data_directory,
};
use std::{ffi::OsStr, fs, path::Path};

#[test]
fn uses_the_platform_default_when_the_override_is_not_set() {
    let platform = tempfile::tempdir().unwrap();
    let default = platform.path().join("com.choscor.ChoscorDB");
    assert_eq!(
        resolve_data_directory(None, &default).unwrap(),
        DataDirectory {
            path: default.clone(),
            overridden: false,
        }
    );
    assert!(!default.exists());
}

#[test]
fn uses_and_creates_the_override_folder() {
    let root = tempfile::tempdir().unwrap();
    let platform = root.path().join("platform");
    let isolated = root.path().join("isolated/data");
    let resolved = resolve_data_directory(Some(isolated.as_os_str()), &platform).unwrap();
    assert_eq!(
        resolved,
        DataDirectory {
            path: isolated.clone(),
            overridden: true,
        }
    );
    assert!(isolated.is_dir());
    assert!(!platform.exists());
}

#[test]
fn rejects_an_unusable_override_and_never_falls_back() {
    let root = tempfile::tempdir().unwrap();
    let platform = root.path().join("platform");

    let empty = resolve_data_directory(Some(OsStr::new("")), &platform).unwrap_err();
    assert!(matches!(empty, DataDirectoryError::EmptyOverride));
    assert_eq!(
        empty.to_string(),
        format!("{DATA_DIRECTORY_OVERRIDE} is set but empty.")
    );

    let relative = resolve_data_directory(Some(OsStr::new("relative/data")), &platform);
    assert!(matches!(
        relative,
        Err(DataDirectoryError::RelativeOverride(ref path)) if path == Path::new("relative/data")
    ));

    let file = root.path().join("file");
    fs::write(&file, b"x").unwrap();
    let unusable = resolve_data_directory(Some(file.as_os_str()), &platform).unwrap_err();
    assert!(matches!(
        unusable,
        DataDirectoryError::UnusableOverride { ref path, .. } if path == &file
    ));
    assert!(unusable.to_string().starts_with(&format!(
        "{DATA_DIRECTORY_OVERRIDE} folder {} cannot be used: ",
        file.display()
    )));

    let below_file = file.join("data");
    assert!(matches!(
        resolve_data_directory(Some(below_file.as_os_str()), &platform),
        Err(DataDirectoryError::UnusableOverride { .. })
    ));
    assert!(!platform.exists());
}

#[cfg(unix)]
#[test]
fn rejects_an_override_that_is_not_unicode() {
    use std::os::unix::ffi::OsStrExt;
    let platform = tempfile::tempdir().unwrap();
    let value = OsStr::from_bytes(b"/tmp/choscordb-\xff");
    assert!(matches!(
        resolve_data_directory(Some(value), platform.path()),
        Err(DataDirectoryError::NonUnicodeOverride)
    ));
}

#[test]
fn rejects_a_relative_platform_default() {
    assert!(matches!(
        resolve_data_directory(None, Path::new("com.choscor.ChoscorDB")),
        Err(DataDirectoryError::RelativeDefault(_))
    ));
    assert!(matches!(
        resolve_data_directory(None, Path::new("")),
        Err(DataDirectoryError::RelativeDefault(_))
    ));
}
