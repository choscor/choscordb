use crate::BackupFamily;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const SHARED_FOLDERS: [&str; 3] = ["opt/homebrew/bin", "usr/local/bin", "opt/local/bin"];
const HOMEBREW: [&str; 2] = ["opt/homebrew/opt", "usr/local/opt"];

#[derive(Clone, Debug)]
pub struct ToolLocations {
    pub root: PathBuf,
    pub programs: Option<PathBuf>,
}

impl ToolLocations {
    pub fn for_system() -> Self {
        Self {
            root: PathBuf::from("/"),
            programs: std::env::var_os("ProgramFiles").map(PathBuf::from),
        }
    }

    pub fn folders(&self, family: BackupFamily, path: Option<&OsStr>) -> Vec<PathBuf> {
        let from_path = path.into_iter().flat_map(std::env::split_paths);
        let shared = SHARED_FOLDERS.iter().map(|folder| self.root.join(folder));
        from_path
            .chain(self.installed(family))
            .chain(shared)
            .collect()
    }

    fn installed(&self, family: BackupFamily) -> Vec<PathBuf> {
        let (system, programs, homebrew): (&[_], _, &[_]) = match family {
            BackupFamily::Postgres => (
                &[
                    ("Library/PostgreSQL", ""),
                    ("Applications/Postgres.app/Contents/Versions", ""),
                    ("usr/lib/postgresql", ""),
                ],
                ("PostgreSQL", ""),
                &["postgresql@", "libpq"],
            ),
            BackupFamily::Mysql => (
                &[("usr/local", "mysql")],
                ("MySQL", "MySQL Server "),
                &["mysql"],
            ),
            BackupFamily::Mariadb => (&[], ("", "MariaDB "), &["mariadb"]),
            BackupFamily::Sqlite
            | BackupFamily::Duckdb
            | BackupFamily::Oracle
            | BackupFamily::SqlServer
            | BackupFamily::ClickHouse
            | BackupFamily::Store(_) => return Vec::new(),
        };
        let mut found: Vec<(Vec<u64>, PathBuf)> = Vec::new();
        for (folder, prefix) in system {
            found.extend(versions(&self.root.join(folder), prefix));
        }
        if let Some(root) = &self.programs {
            found.extend(versions(&root.join(programs.0), programs.1));
        }
        for prefix in homebrew {
            for folder in HOMEBREW {
                found.extend(versions(&self.root.join(folder), prefix));
            }
        }
        found.sort_by(|left, right| right.0.cmp(&left.0));
        found.into_iter().map(|(_, folder)| folder).collect()
    }
}

fn versions(parent: &Path, prefix: &str) -> Vec<(Vec<u64>, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let version = name.strip_prefix(prefix)?;
            Some((numbers(version), entry.path().join("bin")))
        })
        .collect()
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|character: char| !character.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}
