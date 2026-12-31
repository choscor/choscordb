use crate::{BridgeEngine, ffi, pack, submit, table_export::export_object, unpack};
use choscordb_core::{MigrationLimit, MigrationRequest};
use choscordb_driver_api::Dataset;

fn request(tables: &[ffi::TableExportObjectDto]) -> MigrationRequest {
    MigrationRequest {
        tables: tables.iter().map(export_object).collect(),
    }
}

pub fn migration_form(source: &str) -> ffi::MigrationFormDto {
    let dataset = Dataset::of(source);
    ffi::MigrationFormDto {
        one: dataset.one.into(),
        many: dataset.many.into(),
        label: dataset.label.into(),
        limits: MigrationLimit::ALL
            .iter()
            .map(|limit| limit.text(source).into())
            .collect(),
    }
}

pub fn migration_blocked(source: &str, target: &str) -> String {
    MigrationRequest::blocked(source, target).unwrap_or_default()
}

pub fn migration_copies(object: &ffi::TableExportObjectDto) -> bool {
    MigrationRequest::copyable(&export_object(object))
}

pub fn migration_error(tables: &[ffi::TableExportObjectDto]) -> String {
    request(tables).error().unwrap_or_default()
}

pub fn start_migration(
    engine: &mut BridgeEngine,
    source: u64,
    target: u64,
    tables: &[ffi::TableExportObjectDto],
) -> ffi::Submit {
    let request = request(tables);
    submit(engine, |e| match request.error() {
        Some(error) => Err(error),
        None => e
            .start_migration(unpack(source), unpack(target), request)
            .map(pack)
            .map_err(|error| error.to_string()),
    })
}
