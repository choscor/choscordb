use std::collections::BTreeMap;

mod date;
mod memory;
mod service;
mod watchdog;
mod zip;
pub use memory::return_unused_memory;
pub use service::Service;

pub const MEMORY_SAMPLE_INTERVAL_SECONDS: u64 = 60;
pub const WATCHDOG_TICK_MILLISECONDS: u32 = 250;
const HANG_THRESHOLD_MILLISECONDS: u32 = 2_000;
pub const CANCEL_POLL_MILLISECONDS: u32 = 5;

pub fn export_destination(path: &str) -> String {
    let path = path.trim();
    let zip = path
        .len()
        .checked_sub(4)
        .and_then(|start| path.get(start..))
        .is_some_and(|extension| extension.eq_ignore_ascii_case(".zip"));
    if zip {
        path.to_owned()
    } else {
        format!("{path}.zip")
    }
}

#[derive(Clone, Copy, Debug)]
pub enum EngineBoundaryEvent {
    QueryQueued(u64),
    QueryFinished { id: u64, duration_ms: u64 },
    QueryFailed { id: u64, cancelled: bool },
    StoredPage,
    ExportFinished,
    ExportFailed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Event {
    Startup,
    Shutdown,
    ConnectionSucceeded,
    ConnectionFailed,
    QuerySucceeded,
    QueryFailed,
    ResultPage,
    ExportSucceeded,
    ExportFailed,
    Cancelled,
    UiHangStart,
    UiHangEnd,
    UncleanExit,
    #[default]
    Error,
    MemorySample,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Driver {
    #[default]
    Unknown,
    SQLite,
    PostgreSQL,
    MySQL,
    MariaDB,
    Oracle,
    SQLServer,
    DuckDB,
    ClickHouse,
    MongoDB,
    Redis,
    Valkey,
    Cassandra,
    ScyllaDB,
    InfluxDB,
    Elasticsearch,
    DynamoDB,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ErrorClass {
    #[default]
    Unknown,
    Connection,
    Authentication,
    Query,
    Io,
    Internal,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DurationBucket {
    #[default]
    Unknown,
    Under100Ms,
    Under1s,
    Under10s,
    Over10s,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Record {
    pub event: Event,
    pub driver: Driver,
    pub error_class: ErrorClass,
    pub duration_bucket: DurationBucket,
    pub open_tabs: i32,
    pub duration_ms: i32,
    pub force_memory: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub estimated_bytes: u64,
    pub category_counts: BTreeMap<String, u64>,
    pub duration_bucket_counts: BTreeMap<String, u64>,
    pub from_utc: String,
    pub to_utc: String,
    pub unavailable_categories: Vec<String>,
    pub dropped_records: u64,
    pub has_history: bool,
}
#[derive(Clone, Debug, Default)]
pub struct ExportResult {
    pub success: bool,
    pub cancelled: bool,
    pub error: String,
}
