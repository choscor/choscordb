use crate::ffi::DocumentIoResultDto;
use std::path::Path;

pub fn read_sql_document_file(path: &str) -> DocumentIoResultDto {
    match choscordb_core::open_sql_document(Path::new(path)) {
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

pub fn write_sql_document_file(path: &str, bytes: &[u8]) -> DocumentIoResultDto {
    let error = choscordb_core::write_sql_document(Path::new(path), bytes)
        .err()
        .map_or_else(String::new, |error| error.to_string());
    DocumentIoResultDto {
        bytes: Vec::new(),
        error,
    }
}

pub fn document_path_status(path: &str) -> crate::ffi::DocumentPathStatusDto {
    match choscordb_core::document_path_exists(Path::new(path)) {
        Ok(exists) => crate::ffi::DocumentPathStatusDto {
            exists,
            error: String::new(),
        },
        Err(error) => crate::ffi::DocumentPathStatusDto {
            exists: false,
            error: error.to_string(),
        },
    }
}

pub fn read_cell_file(path: &str) -> DocumentIoResultDto {
    match choscordb_core::read_cell_file(Path::new(path)) {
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

pub fn write_cell_file(path: &str, bytes: &[u8]) -> DocumentIoResultDto {
    let error = choscordb_core::write_cell_file(Path::new(path), bytes)
        .err()
        .map_or_else(String::new, |error| error.to_string());
    DocumentIoResultDto {
        bytes: Vec::new(),
        error,
    }
}

pub fn path_not_unicode_text() -> String {
    "Path is not valid Unicode.".into()
}
