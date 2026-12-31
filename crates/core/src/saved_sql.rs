use crate::document_io::{
    DocumentIoError, is_sql_path, open_saved_root, read_saved_sql_document, read_sql_document,
    write_sql_document,
};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::Dir;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

pub const MAX_SAVED_SQL_DOCUMENTS: usize = 1000;
pub const MAX_SAVED_SQL_SCAN_ENTRIES: usize = 100_000;
pub const MAX_SNIPPET_FILE_BYTES: u64 = 64 * 1024;
pub const MAX_SNIPPET_TOTAL_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_SNIPPET_KEYWORD_CHARS: usize = 64;
pub const SAVED_SQL_DRAG_EXPAND_MILLISECONDS: u32 = 600;
const KEYWORD_PREFIX: &str = "-- keyword:";
const KEYWORD_RULE: &str = "A keyword has 1 to 64 letters, digits or underscores.";
const FOLDER_NAME_RULE: &str = "Enter a folder name without slashes. It cannot start with a dot.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedSqlSort {
    Name,
    Modified,
}

impl SavedSqlSort {
    pub const ALL: [Self; 2] = [Self::Name, Self::Modified];
    pub fn code(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Modified => "modified",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Sort by name",
            Self::Modified => "Sort by date modified",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.code() == code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSqlNode {
    pub path: PathBuf,
    pub relative_path: PathBuf,
    pub folder: bool,
    pub keyword: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSqlSnippet {
    pub keyword: String,
    pub sql: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedSqlTree {
    pub nodes: Vec<SavedSqlNode>,
    pub snippets: Vec<SavedSqlSnippet>,
    pub errors: Vec<String>,
    pub has_more: bool,
}

struct Entry {
    relative_path: PathBuf,
    folder: bool,
    modified: Option<SystemTime>,
    head: Option<Result<String, String>>,
}

fn valid_keyword(keyword: &str) -> bool {
    (1..=MAX_SNIPPET_KEYWORD_CHARS).contains(&keyword.chars().count())
        && keyword.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn split_keyword(text: &str) -> Option<(&str, &str)> {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let first = first.trim_end_matches('\r');
    let keyword = first
        .get(..KEYWORD_PREFIX.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(KEYWORD_PREFIX))
        .map(|_| first[KEYWORD_PREFIX.len()..].trim())?;
    Some((keyword, rest))
}

fn read_head(file: cap_std::fs::File, size: u64) -> Option<Result<String, String>> {
    let limit = if size <= MAX_SNIPPET_FILE_BYTES {
        size
    } else {
        KEYWORD_PREFIX.len() as u64 + MAX_SNIPPET_KEYWORD_CHARS as u64 * 4 + 2
    };
    let mut bytes = Vec::new();
    if let Err(error) = file.take(limit).read_to_end(&mut bytes) {
        return Some(Err(error.to_string()));
    }
    let text = String::from_utf8_lossy(&bytes);
    split_keyword(&text)?;
    if size > MAX_SNIPPET_FILE_BYTES {
        return Some(Err(format!(
            "A snippet file is limited to {} KiB.",
            MAX_SNIPPET_FILE_BYTES / 1024
        )));
    }
    Some(String::from_utf8(bytes).map_err(|_| "The file is not UTF-8 text.".to_owned()))
}

fn scan(root: &Path) -> Result<(Vec<Entry>, bool), DocumentIoError> {
    let root_directory = match open_saved_root(root) {
        Ok(directory) => directory,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), false));
        }
        Err(error) => return Err(error.into()),
    };
    let mut entries = Vec::new();
    let mut pending: Vec<(Dir, PathBuf)> = vec![(root_directory, PathBuf::new())];
    while let Some((directory, relative_dir)) = pending.pop() {
        let listing = match directory.entries() {
            Ok(listing) => listing,
            Err(_) if !relative_dir.as_os_str().is_empty() => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in listing {
            if entries.len() >= MAX_SAVED_SQL_SCAN_ENTRIES {
                return Ok((entries, true));
            }
            let entry = entry?;
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let relative_path = relative_dir.join(&name);
            if file_type.is_dir() {
                if let Ok(child) = directory.open_dir_nofollow(&name) {
                    entries.push(Entry {
                        relative_path: relative_path.clone(),
                        folder: true,
                        modified: None,
                        head: None,
                    });
                    pending.push((child, relative_path));
                }
            } else if file_type.is_file() && is_sql_path(&relative_path) {
                let mut options = cap_std::fs::OpenOptions::new();
                options.read(true).follow(FollowSymlinks::No).nonblock(true);
                let opened = directory
                    .open_with(&name, &options)
                    .and_then(|file| file.metadata().map(|metadata| (file, metadata)));
                let (file, metadata) = match opened {
                    Ok(opened) => opened,
                    Err(error) => {
                        entries.push(Entry {
                            relative_path,
                            folder: false,
                            modified: None,
                            head: Some(Err(error.to_string())),
                        });
                        continue;
                    }
                };
                if !metadata.is_file() {
                    continue;
                }
                let (modified, head) = match metadata.modified() {
                    Ok(time) => (Some(time.into_std()), read_head(file, metadata.len())),
                    Err(error) => (None, Some(Err(error.to_string()))),
                };
                entries.push(Entry {
                    relative_path,
                    folder: false,
                    modified,
                    head,
                });
            }
        }
    }
    Ok((entries, false))
}

fn compare_names(left: &Path, right: &Path) -> Ordering {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    name(left).cmp(&name(right)).then_with(|| left.cmp(right))
}

pub fn saved_sql_suggested_path(folder: &Path, title: &str) -> PathBuf {
    let name: String = title
        .chars()
        .map(|letter| match letter {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            letter if letter.is_control() => '-',
            letter => letter,
        })
        .collect();
    let name = match name.trim().trim_matches('.') {
        "" => "Query",
        name => name,
    };
    (1_u32..)
        .map(|number| match number {
            1 => folder.join(format!("{name}.sql")),
            _ => folder.join(format!("{name} {number}.sql")),
        })
        .find(|path| !path.exists())
        .unwrap_or_else(|| folder.join(format!("{name}.sql")))
}

pub fn next_document_number(titles: &[String], last: u32) -> u32 {
    let used: HashSet<u32> = titles
        .iter()
        .filter_map(|title| title.rsplit(' ').next()?.parse().ok())
        .collect();
    (last.saturating_add(1)..)
        .find(|number| !used.contains(number))
        .unwrap_or(last)
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn a_new_document_skips_the_numbers_of_the_open_ones() {
        let titles = ["Untitled query 3", "History query 4", "report.sql"].map(String::from);
        assert_eq!(next_document_number(&titles, 0), 1);
        assert_eq!(next_document_number(&titles, 2), 5);
        assert_eq!(next_document_number(&[], 5), 6);
    }

    #[test]
    fn a_suggested_name_is_free_and_valid() {
        let folder = tempfile::tempdir().unwrap();
        let suggested = |title| saved_sql_suggested_path(folder.path(), title);
        assert_eq!(suggested("a/b?"), folder.path().join("a-b-.sql"));
        assert_eq!(suggested(" "), folder.path().join("Query.sql"));
        std::fs::write(folder.path().join("Query.sql"), "").unwrap();
        assert_eq!(suggested(""), folder.path().join("Query 2.sql"));
    }
}

pub fn saved_sql_tree(root: &Path, sort: SavedSqlSort) -> Result<SavedSqlTree, DocumentIoError> {
    let (entries, truncated) = scan(root)?;
    let mut children: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        let parent = entry
            .relative_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        children.entry(parent).or_default().push(index);
    }
    for list in children.values_mut() {
        list.sort_by(|&a, &b| {
            let (a, b) = (&entries[a], &entries[b]);
            b.folder
                .cmp(&a.folder)
                .then_with(|| match sort {
                    SavedSqlSort::Modified if !a.folder => b.modified.cmp(&a.modified),
                    _ => Ordering::Equal,
                })
                .then_with(|| compare_names(&a.relative_path, &b.relative_path))
        });
    }
    let mut tree = SavedSqlTree {
        has_more: truncated,
        ..SavedSqlTree::default()
    };
    let (mut files, mut snippet_bytes) = (0usize, 0usize);
    let mut stack: Vec<usize> = children
        .get(Path::new(""))
        .map(|list| list.iter().rev().copied().collect())
        .unwrap_or_default();
    while let Some(index) = stack.pop() {
        let entry = &entries[index];
        if !entry.folder {
            if files == MAX_SAVED_SQL_DOCUMENTS {
                tree.has_more = true;
                break;
            }
            files += 1;
        }
        let shown = entry.relative_path.to_string_lossy().into_owned();
        let mut keyword = None;
        match &entry.head {
            Some(Ok(text)) => match split_keyword(text) {
                Some((word, _)) if !valid_keyword(word) => {
                    tree.errors.push(format!("{shown}: {KEYWORD_RULE}"));
                }
                Some((word, sql)) if snippet_bytes + sql.len() > MAX_SNIPPET_TOTAL_BYTES => {
                    keyword = Some(word.to_owned());
                    tree.errors.push(format!(
                        "{shown}: Keyword snippets are limited to {} MiB in total.",
                        MAX_SNIPPET_TOTAL_BYTES >> 20
                    ));
                }
                Some((word, sql)) => {
                    snippet_bytes += sql.len();
                    keyword = Some(word.to_owned());
                    tree.snippets.push(SavedSqlSnippet {
                        keyword: word.to_owned(),
                        sql: sql.to_owned(),
                    });
                }
                None => {}
            },
            Some(Err(error)) => tree.errors.push(format!("{shown}: {error}")),
            None => {}
        }
        tree.nodes.push(SavedSqlNode {
            path: root.join(&entry.relative_path),
            relative_path: entry.relative_path.clone(),
            folder: entry.folder,
            keyword,
        });
        if entry.folder
            && let Some(list) = children.get(&entry.relative_path)
        {
            stack.extend(list.iter().rev().copied());
        }
    }
    Ok(tree)
}

pub fn set_saved_sql_keyword(root: &Path, path: &Path, keyword: &str) -> Result<(), String> {
    let keyword = keyword.trim();
    if !keyword.is_empty() && !valid_keyword(keyword) {
        return Err(KEYWORD_RULE.into());
    }
    let bytes = read_saved_sql_document(root, path).map_err(|error| error.to_string())?;
    let text = String::from_utf8(bytes).map_err(|_| "The file is not UTF-8 text.".to_owned())?;
    let body = split_keyword(&text).map_or(text.as_str(), |(_, rest)| rest);
    let updated = if keyword.is_empty() {
        body.to_owned()
    } else {
        format!("{KEYWORD_PREFIX} {keyword}\n{body}")
    };
    write_sql_document(path, updated.as_bytes()).map_err(|error| error.to_string())
}

pub fn create_saved_sql_folder(root: &Path, parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', '\0'])
        || Path::new(name).components().count() != 1
    {
        return Err(FOLDER_NAME_RULE.into());
    }
    let directory = relative_entry(parent)
        .and_then(|parent| {
            let root = open_saved_root(root)?;
            open_saved_folder(&root, parent).map_err(|_| SavedSqlMoveError::TargetMissing)
        })
        .map_err(|_| "The parent folder is not in the saved SQL folder.".to_owned())?;
    match directory.create_dir(name) {
        Ok(()) => Ok(root.join(parent).join(name)),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err("A folder or file with this name exists.".into())
        }
        Err(error) => Err(choscordb_driver_api::disk_failure(&error)),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SavedSqlMoveError {
    #[error("The path is not in the saved SQL folder.")]
    OutsideRoot,
    #[error("{0} does not exist.")]
    SourceMissing(String),
    #[error("The target folder does not exist.")]
    TargetMissing,
    #[error("A folder cannot move into itself or into a folder in it.")]
    IntoItself,
    #[error("A file or folder with the name {0} is in the target folder.")]
    NameConflict(String),
    #[error("{0} is not a .sql file or a folder.")]
    NotSavedEntry(String),
    #[error("{0}")]
    Document(#[from] DocumentIoError),
    #[error("{}", choscordb_driver_api::disk_failure(.0))]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSqlMove {
    pub from: PathBuf,
    pub to: PathBuf,
}

impl SavedSqlMove {
    pub fn relocate(&self, path: &Path) -> Option<PathBuf> {
        let rest = path.strip_prefix(&self.from).ok()?;
        Some(if rest.as_os_str().is_empty() {
            self.to.clone()
        } else {
            self.to.join(rest)
        })
    }
}

fn relative_entry(path: &Path) -> Result<&Path, SavedSqlMoveError> {
    if path
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        Ok(path)
    } else {
        Err(SavedSqlMoveError::OutsideRoot)
    }
}

fn open_saved_folder(root: &Dir, relative: &Path) -> std::io::Result<Dir> {
    let mut directory = root.try_clone()?;
    for component in relative.components() {
        directory = directory.open_dir_nofollow(component.as_os_str())?;
    }
    Ok(directory)
}

fn shown_name(name: &OsStr) -> String {
    name.to_string_lossy().into_owned()
}

fn ensure_free(directory: &Dir, name: &OsStr) -> Result<(), SavedSqlMoveError> {
    match directory.symlink_metadata(name) {
        Ok(_) => Err(SavedSqlMoveError::NameConflict(shown_name(name))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_without_replace(
    from: &Dir,
    old_name: &OsStr,
    to: &Dir,
    name: &OsStr,
) -> Result<(), SavedSqlMoveError> {
    use rustix::fs::{RenameFlags, renameat_with};
    renameat_with(from, old_name, to, name, RenameFlags::NOREPLACE).map_err(|error| {
        if error == rustix::io::Errno::EXIST {
            SavedSqlMoveError::NameConflict(shown_name(name))
        } else {
            std::io::Error::from(error).into()
        }
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn rename_without_replace(
    from: &Dir,
    old_name: &OsStr,
    to: &Dir,
    name: &OsStr,
) -> Result<(), SavedSqlMoveError> {
    ensure_free(to, name)?;
    from.rename(old_name, to, name)?;
    Ok(())
}

pub fn move_saved_sql_entry(
    root: &Path,
    source: &Path,
    target_folder: &Path,
) -> Result<SavedSqlMove, SavedSqlMoveError> {
    let source = relative_entry(source)?;
    let target_folder = relative_entry(target_folder)?;
    let name = source.file_name().ok_or(SavedSqlMoveError::OutsideRoot)?;
    if target_folder.starts_with(source) {
        return Err(SavedSqlMoveError::IntoItself);
    }
    let missing = || SavedSqlMoveError::SourceMissing(source.to_string_lossy().into_owned());
    let source_parent = source.parent().unwrap_or(Path::new(""));
    let root_directory = open_saved_root(root)?;
    let from = open_saved_folder(&root_directory, source_parent).map_err(|_| missing())?;
    let metadata = match from.symlink_metadata(name) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(missing()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() && !(metadata.is_file() && is_sql_path(source)) {
        return Err(SavedSqlMoveError::NotSavedEntry(shown_name(name)));
    }
    let moved = SavedSqlMove {
        from: root.join(source),
        to: root.join(target_folder).join(name),
    };
    if source_parent == target_folder {
        return Ok(moved);
    }
    let to = open_saved_folder(&root_directory, target_folder)
        .map_err(|_| SavedSqlMoveError::TargetMissing)?;
    rename_without_replace(&from, name, &to, name)?;
    Ok(moved)
}

fn import_document(to: &Dir, name: &OsStr, bytes: &[u8]) -> Result<(), SavedSqlMoveError> {
    let partial = OsString::from(format!(".choscordb-import-{}", uuid::Uuid::new_v4()));
    let mut options = cap_std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    let mut file = to.open_with(&partial, &options)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written
        .map_err(SavedSqlMoveError::from)
        .and_then(|()| rename_without_replace(to, &partial, to, name));
    if result.is_err() {
        to.remove_file(&partial)?;
    }
    result
}

pub fn import_saved_sql_files(
    root: &Path,
    target_folder: &Path,
    files: &[PathBuf],
) -> Result<Vec<PathBuf>, SavedSqlMoveError> {
    let target_folder = relative_entry(target_folder)?;
    let root_directory = open_saved_root(root)?;
    let to = open_saved_folder(&root_directory, target_folder)
        .map_err(|_| SavedSqlMoveError::TargetMissing)?;
    let mut names = HashSet::new();
    let mut documents = Vec::with_capacity(files.len());
    for file in files {
        let name = file.file_name().ok_or(SavedSqlMoveError::OutsideRoot)?;
        if !is_sql_path(file) {
            return Err(SavedSqlMoveError::NotSavedEntry(shown_name(name)));
        }
        if !names.insert(name) {
            return Err(SavedSqlMoveError::NameConflict(shown_name(name)));
        }
        ensure_free(&to, name)?;
        documents.push((name, read_sql_document(file)?));
    }
    let mut imported = Vec::with_capacity(documents.len());
    for (name, bytes) in documents {
        import_document(&to, name, &bytes)?;
        imported.push(root.join(target_folder).join(name));
    }
    Ok(imported)
}
