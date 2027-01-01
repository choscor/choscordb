use crate::{BridgeEngine, code_label, ffi, pack, sql_edit::sql_dialect, submit, unpack};
use choscordb_core::{
    SqlFileMode, SqlFileRun, sql_file_failure, sql_file_progress, sql_file_result,
};

use choscordb_driver_api::readable_file_problem;
use std::path::Path;

pub fn sql_file_modes(driver: &str) -> Vec<ffi::CodeLabelDto> {
    SqlFileMode::available(sql_dialect(driver, ""))
        .map(|mode| code_label(mode.code(), mode.label()))
        .collect()
}

const NO_FILE: &str = "Choose a SQL file to run.";

pub fn sql_file_path_error(path: &str) -> String {
    match path.trim() {
        "" => NO_FILE.into(),
        path => readable_file_problem(Path::new(path)).unwrap_or_default(),
    }
}

pub fn run_sql_file(
    engine: &mut BridgeEngine,
    connection: u64,
    path: &str,
    driver: &str,
    sql_mode: &str,
    mode: &str,
) -> ffi::Submit {
    let request = match (path.trim(), SqlFileMode::from_code(mode)) {
        ("", _) => Err(NO_FILE.to_owned()),
        (_, None) => Err(format!("Unknown SQL file run mode: {mode}")),
        (path, Some(mode)) => Ok(SqlFileRun {
            file: path.into(),
            dialect: sql_dialect(driver, sql_mode),
            mode,
        }),
    };
    submit(engine, |e| {
        e.run_sql_file(unpack(connection), request?)
            .map(pack)
            .map_err(|error| error.to_string())
    })
}

pub fn sql_file_report(event: &ffi::BridgeEvent) -> ffi::SqlFileReportDto {
    let (statements, failed) = (event.exported_rows, event.exported_tables);
    let report = match event.kind.as_str() {
        "sql_file_progress" => {
            sql_file_progress(statements, event.exported_bytes, event.total_bytes)
        }
        "sql_file_finished" => sql_file_result(statements, failed),
        _ => sql_file_failure(statements, &event.error),
    };
    ffi::SqlFileReportDto {
        failed: report.failed,
        message: report.message,
    }
}
