use crate::{BridgeEngine, ffi, pack, submit, table_export::export_object, unpack};
use choscordb_core::{MigrationLimit, MigrationRequest};

fn request(tables: &[ffi::TableExportObjectDto]) -> MigrationRequest {
    MigrationRequest {
        tables: tables.iter().map(export_object).collect(),
    }
}

pub fn migration_limits() -> Vec<String> {
    MigrationLimit::ALL
        .iter()
        .map(|limit| limit.text().into())
        .collect()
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
