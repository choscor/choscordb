use crate::ffi::Api;
use choscordb_driver_api::{DriverError, ErrorKind, Result, lowercase_hex};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineRelease {
    pub version: &'static str,
    pub url: &'static str,
    pub archive_bytes: u64,
    pub archive_sha256: &'static str,
    pub archive_member: &'static str,
    pub library_name: &'static str,
    pub library_bytes: u64,
    pub library_sha256: &'static str,
}

const LINUX_X64: EngineRelease = EngineRelease {
    version: "2.0.1",
    url: "https://registry.npmjs.org/@duckdb/node-bindings-linux-x64/-/node-bindings-linux-x64-2.0.1-r.2.tgz",
    archive_bytes: 28_537_581,
    archive_sha256: "54e7d80e9a4ff43c1b630bba24b9c5a60720797bc1d7ea3d4aa1644ba090cd54",
    archive_member: "package/libduckdb.so",
    library_name: "libduckdb.so",
    library_bytes: 96_530_664,
    library_sha256: "8c21ed8e6016bda56658332f00cc3c36c9fe37950a18ce5fd25d963d848e2b8b",
};

const MACOS_ARM64: EngineRelease = EngineRelease {
    version: "2.0.1",
    url: "https://registry.npmjs.org/@duckdb/node-bindings-darwin-arm64/-/node-bindings-darwin-arm64-2.0.1-r.2.tgz",
    archive_bytes: 19_828_878,
    archive_sha256: "4dbec0ba48f9c69edb6c1daa79e9f4ee7ce176b5c75c3040df67f388ab2a5449",
    archive_member: "package/libduckdb.dylib",
    library_name: "libduckdb.dylib",
    library_bytes: 65_463_344,
    library_sha256: "3a6cdbca6264639ac578f0a7ec34cc5548f4fe2094e6270c8292ca8c8e86a57f",
};

const WINDOWS_X64: EngineRelease = EngineRelease {
    version: "2.0.1",
    url: "https://registry.npmjs.org/@duckdb/node-bindings-win32-x64/-/node-bindings-win32-x64-2.0.1-r.2.tgz",
    archive_bytes: 20_773_588,
    archive_sha256: "f69ed8dc8f49693d11745a31e6eb82349a266c894c77c52bbbb32daab462b2d4",
    archive_member: "package/duckdb.dll",
    library_name: "duckdb.dll",
    library_bytes: 61_957_416,
    library_sha256: "b20c708edfa245f313701d2a97be5c04d4c8fa1a12ae685d0db5f354fcff665d",
};

impl EngineRelease {
    pub fn for_platform(os: &str, arch: &str) -> Option<Self> {
        match (os, arch) {
            ("linux", "x86_64") => Some(LINUX_X64),
            ("macos", "aarch64") => Some(MACOS_ARM64),
            ("windows", "x86_64") => Some(WINDOWS_X64),
            _ => None,
        }
    }

    pub fn current() -> Option<Self> {
        Self::for_platform(std::env::consts::OS, std::env::consts::ARCH)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstalledFile {
    path: PathBuf,
    bytes: u64,
    modified: Option<SystemTime>,
}

impl InstalledFile {
    fn at(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        metadata.is_file().then(|| Self {
            path: path.to_path_buf(),
            bytes: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

static REFUSED: Mutex<Option<InstalledFile>> = Mutex::new(None);

fn refused() -> MutexGuard<'static, Option<InstalledFile>> {
    REFUSED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn installed(path: &Path, release: &EngineRelease) -> bool {
    InstalledFile::at(path).is_some_and(|file| {
        file.bytes == release.library_bytes && refused().as_ref() != Some(&file)
    })
}

pub fn engine_installed(path: &Path) -> bool {
    EngineRelease::current().is_some_and(|release| installed(path, &release))
}

static LOADED: Mutex<Option<&'static Api>> = Mutex::new(None);

fn unusable(reason: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Unsupported,
        format!(
            "The DuckDB engine cannot be used: {reason} Download it again in the connection dialog."
        ),
    )
}

pub(crate) struct VerifiedEngine<'a>(&'a Path);

impl VerifiedEngine<'_> {
    pub(crate) fn path(&self) -> &Path {
        self.0
    }
}

fn verify<'a>(path: &'a Path, release: &EngineRelease) -> Result<VerifiedEngine<'a>> {
    let mut file = std::fs::File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            missing()
        } else {
            unusable(&format!("{error}."))
        }
    })?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| unusable(&format!("{error}.")))?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    if lowercase_hex(&digest.finalize()) != release.library_sha256 {
        *refused() = InstalledFile::at(path);
        return Err(unusable("the file on this computer is damaged."));
    }
    Ok(VerifiedEngine(path))
}

pub fn missing() -> DriverError {
    DriverError::new(
        ErrorKind::Unsupported,
        "The DuckDB engine is not on this computer. Download it in the connection dialog.",
    )
}

pub fn unsupported_platform() -> DriverError {
    DriverError::new(
        ErrorKind::Unsupported,
        "ChoscorDB has no DuckDB engine for this computer.",
    )
}

pub(crate) fn engine(path: &Path) -> Result<&'static Api> {
    let release = EngineRelease::current().ok_or_else(unsupported_platform)?;
    let mut loaded = LOADED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(api) = *loaded {
        return Ok(api);
    }
    let verified = verify(path, &release)?;
    let api = Api::load(&verified).map_err(|error| unusable(&format!("{error}.")))?;
    if api
        .version()
        .as_deref()
        .map(|text| text.trim_start_matches('v'))
        != Some(release.version)
    {
        return Err(unusable("the file has an unexpected version."));
    }
    let api: &'static Api = Box::leak(Box::new(api));
    *loaded = Some(api);
    Ok(api)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_damaged_engine_is_a_typed_error() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(LINUX_X64.library_name);
        assert_eq!(
            verify(&path, &LINUX_X64).err().unwrap().message,
            missing().message
        );
        std::fs::write(&path, b"not an engine").unwrap();
        let release = EngineRelease {
            library_bytes: 13,
            ..LINUX_X64
        };
        assert!(installed(&path, &release));
        let error = verify(&path, &release).err().unwrap();
        assert!(!installed(&path, &release));
        assert_eq!(error.kind, ErrorKind::Unsupported);
        assert!(error.message.contains("damaged"));
    }

    #[test]
    fn each_release_platform_has_one_pinned_engine() {
        for (os, arch) in [
            ("linux", "x86_64"),
            ("macos", "aarch64"),
            ("windows", "x86_64"),
        ] {
            let release = EngineRelease::for_platform(os, arch).unwrap();
            assert!(release.url.contains(release.version));
            assert!(release.archive_member.ends_with(release.library_name));
            assert_eq!(release.archive_sha256.len(), 64);
            assert_eq!(release.library_sha256.len(), 64);
        }
        assert_eq!(EngineRelease::for_platform("linux", "aarch64"), None);
    }
}
