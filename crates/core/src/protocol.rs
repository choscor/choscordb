use choscordb_driver_api::*;
use std::time::Duration;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditHistory {
    pub sql: String,
    pub profile_id: Option<String>,
}
#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub storage_path: Option<std::path::PathBuf>,
    pub page_memory: crate::PageMemoryConfig,
    pub command_capacity: usize,
    pub event_capacity: usize,
    pub max_connections: usize,
    pub max_queries: usize,
    pub cancellation_grace: Duration,
    pub result_store_directory: Option<std::path::PathBuf>,
    pub result_store: choscordb_result_store::StoreConfig,
}
impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            storage_path: None,
            page_memory: Default::default(),
            command_capacity: 64,
            event_capacity: 128,
            max_connections: 32,
            max_queries: 256,
            cancellation_grace: Duration::from_secs(2),
            result_store: Default::default(),
            result_store_directory: None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SubmitError {
    #[error("invalid command input")]
    InvalidInput,
    #[error("too many pending requests; retry after pending requests finish")]
    QueueFull,
    #[error("The result is no longer available. Run the query again.")]
    StaleHandle,
    #[error("connection is disconnected")]
    Disconnected,
    #[error("driver is not registered")]
    UnknownDriver,
    #[error("engine resource limit reached")]
    ResourceLimit,
    #[error("ChoscorDB cannot copy tables with this database.")]
    Unsupported,
    #[error("The connection is moving to another database. Wait until it ends, then try again.")]
    DatabaseSwitching,
    #[error("engine is shutting down")]
    ShuttingDown,
}
pub use crate::query_machine::QueryState;
pub type ExportId = Handle;
pub use choscordb_export::{
    CLIPBOARD_SQL_TABLE_REQUIRED, ClipboardFormat, CsvOptions, ExportFormat, LineBreak, SqlDialect,
    render_clipboard, sql_export_table_error,
};

pub enum Event {
    SshHostKeysInspected {
        request_token: u64,
        candidates: Vec<choscordb_driver_api::SshHostKeyCandidate>,
    },
    SshHostKeyApproved {
        request_token: u64,
        outcome: choscordb_driver_api::SshHostKeyApproval,
    },
    SshHostKeyFailed {
        request_token: u64,
        error: DriverError,
    },
    SessionSqlMode {
        connection: ConnectionId,
        mode: String,
        request_token: u64,
    },
    EditQuery {
        connection: ConnectionId,
        request_token: u64,
        query: EditQueryTarget,
    },
    EditQueryFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    ResultCells {
        connection: ConnectionId,
        request_token: u64,
        columns: Vec<ResultCellMetadata>,
    },
    ResultCellsFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    EditTarget {
        connection: ConnectionId,
        request_token: u64,
        target: EditTarget,
    },
    EditTargetFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    EditApplied {
        connection: ConnectionId,
        request_token: u64,
        summary: EditBatchSummary,
    },
    EditFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    ExplainReady {
        connection: ConnectionId,
        request_token: u64,
        plan: crate::PlanReport,
    },
    ExplainFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    AppearanceLayout {
        request_token: u64,
        appearance: Option<crate::AppearanceLayout>,
    },
    Assistant(crate::AssistantNotice),
    QueryPreferences {
        request_token: u64,
        preferences: crate::QueryPreferences,
    },
    ResultColumns {
        request_token: u64,
        context: String,
        hidden: Vec<String>,
    },
    EditorPreferences {
        request_token: u64,
        preferences: crate::EditorPreferences,
    },
    HistoryFlushed {
        request_token: u64,
    },
    HistoryWriteFailed {
        query: QueryId,
        error: DriverError,
    },
    WorkspaceSaved {
        request_token: u64,
    },
    WorkspaceRestored {
        request_token: u64,
        documents: Vec<crate::EditorDocument>,
    },
    WorkspaceTabsRestored {
        request_token: u64,
        snapshot: crate::WorkspaceSnapshot,
    },
    HistoryListed {
        request_token: u64,
        entries: Vec<crate::HistoryEntry>,
    },
    HistorySearched {
        request_token: u64,
        entries: Vec<crate::HistoryEntry>,
        incomplete: bool,
        next_offset: u64,
    },
    HistoryCleared {
        request_token: u64,
    },
    HistoryPolicy {
        request_token: u64,
        policy: crate::HistoryPolicy,
    },
    HistoryRecorded {
        request_token: u64,
        recorded: bool,
    },
    RecoveryFailed {
        request_token: u64,
        error: DriverError,
    },
    Profiles {
        request_token: u64,
        profiles: Vec<crate::ConnectionProfile>,
        folders: Vec<crate::ProfileFolder>,
    },
    ProfileFoldersChanged {
        request_token: u64,
    },
    ProfilesImported {
        request_token: u64,
        imported: crate::ImportedIds,
    },
    ProfileSaved {
        warning: Option<String>,
        request_token: u64,
        profile: Box<crate::ConnectionProfile>,
    },
    ProfileDeleted {
        warning: Option<String>,
        request_token: u64,
        id: String,
    },
    ProfileTested {
        request_token: u64,
    },
    ProfileFailed {
        request_token: u64,
        error: DriverError,
    },
    DataSearch {
        search: ExportId,
        update: Box<crate::DataSearchUpdate>,
    },
    TableExportProgress {
        export: ExportId,
        completed: u64,
        total: u64,
        rows: u64,
    },
    TableExportFinished {
        export: ExportId,
        tables: u64,
        rows: u64,
    },
    TableExportFailed {
        export: ExportId,
        table: String,
        error: DriverError,
    },
    TableImportProgress {
        import: ExportId,
        rows: u64,
        total: u64,
    },
    SqlFileProgress {
        run: ExportId,
        statements: u64,
        failed: u64,
        bytes: u64,
        total_bytes: u64,
    },
    SqlFileFinished {
        run: ExportId,
        statements: u64,
        failed: u64,
        errors: Vec<String>,
    },
    SqlFileFailed {
        run: ExportId,
        statements: u64,
        error: DriverError,
    },
    TableImportFinished {
        import: ExportId,
        rows: u64,
    },
    BackupOutput {
        run: ExportId,
        line: String,
    },
    BackupFinished {
        run: ExportId,
        saved: Option<std::path::PathBuf>,
        kept: Option<std::path::PathBuf>,
        left_out: Vec<String>,
    },
    BackupFailed {
        run: ExportId,
        error: DriverError,
    },
    MigrationProgress {
        run: ExportId,
        table: String,
        completed: u64,
        total: u64,
        rows: u64,
    },
    MigrationFinished {
        run: ExportId,
        tables: u64,
        rows: u64,
        notes: Vec<String>,
    },
    MigrationFailed {
        run: ExportId,
        error: DriverError,
    },
    TableImportFailed {
        import: ExportId,
        row: Option<u64>,
        error: DriverError,
    },
    ExportProgress {
        export: ExportId,
        query: QueryId,
        rows: u64,
        bytes: u64,
    },
    ExportFinished {
        export: ExportId,
        query: QueryId,
        rows: u64,
        bytes: u64,
    },
    ExportFailed {
        export: ExportId,
        query: QueryId,
        error: DriverError,
    },
    ValueChunk {
        query: QueryId,
        handle: Handle,
        chunk: ValueChunk,
        lease: crate::PageLease,
    },
    ValueChunkFailed {
        query: QueryId,
        handle: Handle,
        offset: u64,
        error: DriverError,
    },
    Value {
        query: QueryId,
        handle: Handle,
        value: Value,
    },
    ValueSaved {
        query: QueryId,
        handle: Handle,
        bytes: u64,
    },
    ValueSaveFailed {
        query: QueryId,
        handle: Handle,
        error: DriverError,
    },
    Ddl {
        connection: ConnectionId,
        object: ObjectId,
        ddl: String,
        request_token: u64,
    },
    DdlFailed {
        connection: ConnectionId,
        object: ObjectId,
        request_token: u64,
        error: DriverError,
    },
    Databases {
        connection: ConnectionId,
        request_token: u64,
        databases: choscordb_driver_api::DatabaseList,
    },
    DatabasesFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    ObjectGraph {
        connection: ConnectionId,
        object: ObjectId,
        request_token: u64,
        graph: ObjectGraph,
    },
    ObjectGraphFailed {
        connection: ConnectionId,
        object: ObjectId,
        request_token: u64,
        error: DriverError,
    },
    Connected {
        connection: ConnectionId,
        capabilities: DriverCapabilities,
        transaction_active: Option<bool>,
        notices: Vec<String>,
    },
    Disconnected {
        connection: ConnectionId,
    },
    ConnectionFailed {
        connection: ConnectionId,
        error: DriverError,
    },
    DatabaseSwitched {
        connection: ConnectionId,
        request_token: u64,
        transaction_active: Option<bool>,
        notices: Vec<String>,
    },
    DatabaseSwitchFailed {
        connection: ConnectionId,
        request_token: u64,
        error: DriverError,
    },
    QueryState {
        query: QueryId,
        state: QueryState,
    },
    ResultViewProgress {
        query: QueryId,
        scanned_rows: u64,
        buffered_rows: u64,
    },
    ResultViewApplied {
        query: QueryId,
        rows: u64,
    },
    ResultViewFailed {
        query: QueryId,
        error: DriverError,
    },
    Schema {
        query: QueryId,
        columns: Vec<Column>,
        lease: crate::PageLease,
    },
    StoredPage {
        query: QueryId,
        first_row: u64,
        page: std::sync::Arc<ResultPage>,
        lease: crate::PageLease,
        elapsed: Option<std::time::Duration>,
    },
    Page {
        query: QueryId,
        page: std::sync::Arc<ResultPage>,
        lease: crate::PageLease,
    },
    QueryFinished {
        query: QueryId,
        duration: Duration,
        summary: QuerySummary,
    },
    QueryFailed {
        query: QueryId,
        error: DriverError,
    },
    TransactionState {
        connection: ConnectionId,
        active: bool,
    },
    Metadata {
        connection: ConnectionId,
        parent: Option<ObjectId>,
        request_token: u64,
        objects: Vec<SchemaObject>,
        offset: u64,
        next_offset: Option<u64>,
        cached: bool,
    },
    MetadataFailed {
        connection: ConnectionId,
        parent: Option<ObjectId>,
        request_token: u64,
        error: DriverError,
    },
    OperationFailed {
        connection: ConnectionId,
        error: DriverError,
    },
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Event")
            .field("kind", &std::mem::discriminant(self))
            .finish_non_exhaustive()
    }
}
