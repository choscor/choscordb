use crate::code_label;
use crate::ffi::{
    self, DocumentIoResultDto, SavedSqlEntryDto, SavedSqlListingDto, SavedSqlMoveDto,
    SavedSqlPathDto,
};
use choscordb_core::SavedSqlSort;
use std::path::{Path, PathBuf};

pub fn saved_sql_sorts() -> Vec<ffi::CodeLabelDto> {
    SavedSqlSort::ALL
        .into_iter()
        .map(|sort| code_label(sort.code(), sort.label()))
        .collect()
}

pub fn saved_sql_list_directory(root: &str, sort: &str) -> SavedSqlListingDto {
    let limit = choscordb_core::MAX_SAVED_SQL_DOCUMENTS as u32;
    let failed = |error: String| SavedSqlListingDto {
        limit,
        error,
        ..SavedSqlListingDto::default()
    };
    let Some(sort) = SavedSqlSort::from_code(sort) else {
        return failed(format!("Unknown saved SQL sort: {sort}"));
    };
    match choscordb_core::saved_sql_tree(Path::new(root), sort) {
        Ok(tree) => SavedSqlListingDto {
            entries: tree
                .nodes
                .into_iter()
                .map(|node| SavedSqlEntryDto {
                    path: node.path.to_string_lossy().into_owned(),
                    relative_path: node.relative_path.to_string_lossy().into_owned(),
                    folder: node.folder,
                    keyword: node.keyword.unwrap_or_default(),
                })
                .collect(),
            snippets: tree
                .snippets
                .into_iter()
                .map(|snippet| ffi::SqlCompletionDto {
                    label: snippet.keyword,
                    insert_text: snippet.sql,
                    kind: "snippet".into(),
                })
                .collect(),
            errors: tree.errors,
            has_more: tree.has_more,
            limit,
            error: String::new(),
        },
        Err(error) => failed(error.to_string()),
    }
}

pub fn saved_sql_set_keyword(root: &str, path: &str, keyword: &str) -> String {
    choscordb_core::set_saved_sql_keyword(Path::new(root), Path::new(path), keyword)
        .err()
        .unwrap_or_default()
}

pub fn saved_sql_create_folder(root: &str, parent: &str, name: &str) -> String {
    choscordb_core::create_saved_sql_folder(Path::new(root), Path::new(parent), name)
        .err()
        .unwrap_or_default()
}

pub fn saved_sql_move(
    root: &str,
    source: &str,
    target_folder: &str,
    open_paths: Vec<String>,
) -> SavedSqlMoveDto {
    match choscordb_core::move_saved_sql_entry(
        Path::new(root),
        Path::new(source),
        Path::new(target_folder),
    ) {
        Ok(moved) => SavedSqlMoveDto {
            path: moved.to.to_string_lossy().into_owned(),
            open_paths: open_paths
                .into_iter()
                .map(|path| match moved.relocate(Path::new(&path)) {
                    Some(relocated) => relocated.to_string_lossy().into_owned(),
                    None => path,
                })
                .collect(),
            error: String::new(),
        },
        Err(error) => SavedSqlMoveDto {
            error: error.to_string(),
            ..SavedSqlMoveDto::default()
        },
    }
}

pub fn saved_sql_import(root: &str, target_folder: &str, files: Vec<String>) -> String {
    let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
    choscordb_core::import_saved_sql_files(Path::new(root), Path::new(target_folder), &files)
        .err()
        .map_or_else(String::new, |error| error.to_string())
}

pub fn saved_sql_drag_expand_milliseconds() -> u32 {
    choscordb_core::SAVED_SQL_DRAG_EXPAND_MILLISECONDS
}

pub fn next_document_number(titles: Vec<String>, last: u32) -> u32 {
    choscordb_core::next_document_number(&titles, last)
}

pub fn saved_sql_suggested_path(folder: &str, title: &str) -> String {
    choscordb_core::saved_sql_suggested_path(Path::new(folder), title)
        .to_string_lossy()
        .into_owned()
}

pub fn saved_sql_root(storage_path: &str, default_data_directory: &str) -> String {
    choscordb_core::saved_sql_root(Path::new(storage_path), Path::new(default_data_directory))
        .to_string_lossy()
        .into_owned()
}

pub fn saved_sql_prepare_directory(root: &str) -> String {
    choscordb_core::ensure_saved_sql_directory(Path::new(root))
        .err()
        .map_or_else(String::new, |error| error.to_string())
}

pub fn saved_sql_document_identity(path: &str) -> SavedSqlPathDto {
    match choscordb_core::saved_sql_document_identity(Path::new(path)) {
        Ok(path) => SavedSqlPathDto {
            path: path.to_string_lossy().into_owned(),
            error: String::new(),
        },
        Err(error) => SavedSqlPathDto {
            path: String::new(),
            error: error.to_string(),
        },
    }
}

pub fn saved_sql_read_file(root: &str, path: &str) -> DocumentIoResultDto {
    match choscordb_core::read_saved_sql_document(Path::new(root), Path::new(path)) {
        Ok(bytes) => DocumentIoResultDto {
            bytes,
            error: String::new(),
        },
        Err(error) => DocumentIoResultDto {
            bytes: Vec::new(),
            error: error.to_string(),
        },
    }
}
