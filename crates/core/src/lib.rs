mod actor;
mod catalog;
mod client_tools;
mod csv_fields;
mod data_directory;
mod data_file;
pub use client_tools::ToolLocations;
pub use data_directory::{
    DATA_DIRECTORY_OVERRIDE, DataDirectory, DataDirectoryError, resolve_data_directory,
};
pub use data_file::{data_file_name, data_file_of_profile, data_file_profile};
mod backup_archive;
pub mod backup_machine;
pub mod connection_import;
pub mod connection_machine;
pub mod connection_url;
mod data_search;
pub mod data_search_machine;
pub use data_search::{
    DataSearchGap, DataSearchMatch, DataSearchRequest, DataSearchScope, DataSearchStatus,
    DataSearchUpdate, MAX_SEARCH_MATCHES, MAX_SEARCH_TEXT_CHARS, SEARCH_ROWS_PER_TABLE,
    SEARCH_TIME_LIMITS, SearchMode, data_search_scopes,
};
mod deferred;
mod deleted_profile;
mod event_channel;
pub use event_channel::EventSignal;
mod document_io;
mod edit_outcome;
mod reviewed_edits;
pub use reviewed_edits::{ReviewChanged, ReviewedEdits};
mod metadata_cache;
mod saved_sql;
pub use document_io::{
    DocumentIoError, MAX_SQL_DOCUMENT_BYTES, document_path_exists, ensure_saved_sql_directory,
    open_saved_sql_document, open_sql_document, read_cell_file, read_saved_sql_document,
    read_sql_document, saved_sql_document_identity, saved_sql_root, write_cell_file,
    write_sql_document,
};
pub use saved_sql::{
    MAX_SAVED_SQL_DOCUMENTS, MAX_SAVED_SQL_SCAN_ENTRIES, MAX_SNIPPET_FILE_BYTES,
    MAX_SNIPPET_KEYWORD_CHARS, MAX_SNIPPET_TOTAL_BYTES, SAVED_SQL_DRAG_EXPAND_MILLISECONDS,
    SavedSqlMove, SavedSqlMoveError, SavedSqlNode, SavedSqlSnippet, SavedSqlSort, SavedSqlTree,
    create_saved_sql_folder, import_saved_sql_files, move_saved_sql_entry, next_document_number,
    saved_sql_suggested_path, saved_sql_tree, set_saved_sql_keyword,
};
mod hot_cache;
mod jobs;
pub use hot_cache::CacheUsage;
mod migration;
pub use migration::{MAX_MIGRATION_TABLES, MigrationLimit, MigrationRequest};
mod memory;
pub mod migration_machine;
pub use memory::{LEASE_BOOKKEEPING_BYTES, MemoryUsage, PageLease, PageMemoryConfig, lease_fits};
mod object_action;
mod result_export;
mod table_export;
mod table_import;
pub use object_action::{
    ObjectAction, ObjectActionGate, ObjectActionRefusal, ObjectActionStatement, ObjectScript,
    ObjectScriptText, SCRIPT_SELECT_ROWS, TruncateTraits, clone_object_name,
    object_action_availability, object_action_refusal, object_display_identity,
    object_display_name, object_script, object_script_availability, prepare_object_action,
    truncate_traits,
};
pub use result_export::{
    RESULT_EXPORT_DESTINATION_REQUIRED, RESULT_EXPORT_DIALECT_UNSUPPORTED,
    RESULT_EXPORT_FORMAT_UNSUPPORTED, ResultExportErrors, plan_result_export,
    result_export_dialect, result_export_dialects,
};
pub use table_export::{
    DEFAULT_TABLE_EXPORT_PATTERN, MAX_TABLE_EXPORT_OBJECTS, TableExportData,
    TableExportDestination, TableExportError, TableExportField, TableExportFormat,
    TableExportObject, TableExportRequest, TableExportSource, TableExportTarget, plan_table_export,
};
pub use table_import::{
    CsvReadOptions, IMPORT_PREVIEW_ROWS, ImportData, ImportEncoding, ImportFile, ImportFileFormat,
    ImportFlow, ImportMapping, ImportRead, ImportRowSink, MAX_IMPORT_COLUMNS,
    MAX_IMPORT_FILE_BYTES, MAX_IMPORT_ROWS, PlannedImport, TableImportRequest, TableImportTarget,
    count_import_rows, import_failure_row, plan_table_import, read_import_file, read_import_rows,
    structure_edit_unavailable, table_import_mapping_error, table_import_unavailable,
};
mod database_action;
pub use database_action::{
    DatabaseActionError, DatabaseActionField, DatabaseActionFields, DatabaseActionKind,
    DatabaseActionOutcome, DatabaseActionRequest, database_action_outcome, database_action_warning,
    database_actions_unavailable, plan_database_action,
};
pub mod appearance_session;
pub mod graph_report;
mod schema_graph_layout;
pub use schema_graph_layout::{GraphCell, schema_graph_layout};
mod closing_question;
pub use closing_question::{
    ClosingQuestion, ClosingWork, close_connections_question, disconnect_question,
};
mod trigger_script;
mod unused_memory;
pub use trigger_script::{TriggerScript, TriggerScriptRequest, has_triggers, trigger_script};
mod value_preview;
pub use value_preview::{
    JsonPreviewNode, MAX_JSON_PREVIEW_NODES, VALUE_PREVIEW_MAX_BYTES, ValuePreview,
    ValuePreviewKind, pdf_page_image, value_preview, value_preview_too_large,
};
mod explain;
pub use explain::{
    ExplainRequest, MAX_PLAN_NODES, PLAN_UNSUPPORTED, PlanNode, PlanReport, PlanSource,
    explain_sql, parse_explain, parse_measured,
};
mod assistant;
pub use assistant::{ASSISTANT_ENDPOINT_FILE, AssistantNotice, AssistantQuestion};
pub mod assistant_machine;
mod mysql_tree;
pub mod navigator_page;
pub mod navigator_search;
pub mod object_lookup;
mod plan_measure;
mod plan_timing;
pub use plan_measure::{MeasureOffer, MeasureRequest};
pub use plan_timing::StepTiming;
mod backup;
pub use backup::{
    BACKUP_OUTPUT_TRUNCATED, BackupDirection, BackupFamily, BackupField, BackupOption, BackupPlan,
    BackupRequest, BackupTarget, MAX_BACKUP_LINE_BYTES, MAX_BACKUP_OUTPUT_LINES, ToolCommand,
    backup_next_step, backup_output_line, kept_copy, plan_backup, restored_with_copy, saved_as,
    saved_without,
};
mod sql_file;
pub mod sql_file_machine;
pub use sql_file::{
    MAX_SQL_FILE_ERRORS, MAX_SQL_FILE_STATEMENT_BYTES, SQL_FILE_PROGRESS_STATEMENTS,
    SQL_FILE_READ_BYTES, SqlFileError, SqlFileMode, SqlFileReport, SqlFileRun, SqlFileSplitter,
    SqlFileStatement, sql_file_failure, sql_file_progress, sql_file_result,
};
mod grid_history;
pub use grid_history::{
    GridHistory, GridHistoryAction, MAX_GRID_HISTORY_BYTES, MAX_GRID_HISTORY_STEPS, RecordedStep,
};
mod grid_paste;
pub use grid_paste::{GridRect, MAX_PASTE_CELLS, PasteCell, plan_grid_paste};
mod operation;
mod preview_capture;
pub use preview_capture::{
    MAX_PREVIEW_CONTROLS, MAX_PREVIEW_PNG_BYTES, PreviewCapture, PreviewCaptureError,
    PreviewControl, write_preview_capture,
};
pub mod profile_draft;
mod profiles;
mod query_history;
pub mod quick_search;
mod recovery;
pub mod secret_prompt;
pub mod text_filter;
pub use profile_import::{ImportedIds, ProfileImport};
pub use profiles::{CredentialUpdate, CredentialUpdates, FolderChange, ProfileSecrets};
pub use recovery::{
    ObjectTabContext, ObjectTabOwner, ObjectTabPlace, database_label, new_document_id,
    object_tab_context, object_tab_place, other_database_note, parse_object_tab_context,
};
pub mod database_switch_machine;
pub mod export_machine;
pub mod grid_edit_machine;
pub mod panel_machine;
mod password_save;
pub mod password_save_machine;
pub mod pin_machine;
pub mod plan_machine;
pub mod profile_form_machine;
mod profile_import;
pub mod profile_test_machine;
mod protocol;
pub mod query_machine;
pub mod quick_filter;
pub mod recovery_machine;
pub mod related_rows;
pub mod related_rows_machine;
mod result_predicate;
mod result_view;
pub mod row_panel_machine;
pub mod run_all_machine;
mod shutdown;
pub mod shutdown_machine;
pub use shutdown::{Shutdown, ShutdownSignal, ShutdownStep};
mod signal_machine;
mod ssh_trust;
pub mod updater_flow;
pub mod updater_machine;
pub mod value_window;
pub use choscordb_storage::{
    APPEARANCE_LAYOUT_VERSION, AppearanceLayout, AssistantAccess, AssistantPreferences,
    ColumnLayoutError, ConnectionColor, ConnectionEnvironment, ConnectionProfile, ConnectionTags,
    ConnectionTone, DEFAULT_CONNECTION_TIMEOUT_SECONDS, DEFAULT_EDITOR_FONT_SIZE,
    DEFAULT_FORMAT_INDENT, DEFAULT_STOP_ON_FIRST_ERROR, EDITOR_PREFERENCES_VERSION, EditorDocument,
    EditorPreferences, ExecutionGate, HistoryEntry, HistoryPolicy, HistoryStatus,
    MAX_APPEARANCE_LAYOUT_BYTES, MAX_COLLECTION_BYTES, MAX_CONNECTION_TIMEOUT_SECONDS,
    MAX_EDITOR_FONT_SIZE, MAX_ENVIRONMENT_LABEL_BYTES, MAX_FONT_FAMILY_BYTES, MAX_FORMAT_INDENT,
    MAX_QUERY_TIMEOUT_SECONDS, MAX_SCREEN_NAME_BYTES, MAX_SHORTCUT_SEQUENCE_BYTES, MAX_SQL_BYTES,
    MAX_WINDOW_DIMENSION, MAX_WORKSPACE_DOCUMENTS, MIN_CONNECTION_TIMEOUT_SECONDS,
    MIN_EDITOR_FONT_SIZE, MIN_FORMAT_INDENT, MIN_HISTORY_DAYS, MIN_HISTORY_RECORDS,
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, ObjectTab, PostgresTls, ProfileConfiguration,
    ProfileFolder, QUERY_PREFERENCES_VERSION, QueryPreferences, ResultColumnWidth, SafetyLevel,
    ShortcutCommand, ShortcutDefault, ShortcutOverride, SidebarTab, ThemeMode, WindowGeometry,
    WorkspaceLayout, WorkspaceSnapshot, WorkspaceTab, WorkspaceTabUpdate, WorkspaceUpdate,
    displaced_shortcut_defaults, profile_folder_name_error, result_columns_context,
    shortcut_blocks_typing, toggle_hidden_column,
};
mod store;
use crate::database_switch_machine::{DatabaseSwitchEvent, DatabaseSwitchState};
use actor::transfer::{Migration, Transfer};
use choscordb_diagnostics::{EngineBoundaryEvent, Service as DiagnosticsService};
use choscordb_driver_api::*;
pub use protocol::*;
pub use result_view::{
    FilterCondition, FilterOperator, MAX_SORT_KEYS, ResultSort, SortDirection, sql_filter_draft,
    toggle_sort, validate_sorts, value_matches,
};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};
use tokio::{
    runtime::Runtime,
    sync::{mpsc, watch},
};

const MIGRATION_PAGES: usize = 4;

struct ConnectionSlot {
    driver: &'static str,
    measured_plan: Option<MeasuredPlanFormat>,
    commands: mpsc::Sender<actor::Request>,
    disconnect: watch::Sender<bool>,
    catalog: Arc<catalog::CatalogRoute>,
    search: Option<&'static dyn SearchDialect>,
}
struct QuerySlot {
    connection: ConnectionId,
    page_size: PageSize,
    cancellation: watch::Sender<bool>,
    released: watch::Sender<bool>,
    view_cancellation: watch::Sender<bool>,
}
type Registry = HashMap<&'static str, Arc<dyn DatabaseDriver>>;
fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
}
fn registry(drivers: Vec<Arc<dyn DatabaseDriver>>) -> std::io::Result<Registry> {
    let mut registry = HashMap::new();
    for driver in drivers {
        if registry.insert(driver.id(), driver).is_some() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "duplicate driver identifier",
            ));
        }
    }
    Ok(registry)
}
pub(crate) type DiagnosticsSlot = Arc<RwLock<Option<Arc<DiagnosticsService>>>>;

pub struct Engine {
    recovery: std::sync::Mutex<recovery::Queue>,
    profiles: mpsc::Sender<profiles::Command>,
    profile_tests: Arc<tokio::sync::Semaphore>,
    runtime: Option<Runtime>,
    drivers: HashMap<&'static str, Arc<dyn DatabaseDriver>>,
    connections: Arena<ConnectionSlot>,
    queries: Arena<QuerySlot>,
    connection_count: usize,
    query_count: usize,
    query_owners: HashMap<QueryId, ConnectionId>,
    released_memory: Arc<tokio::sync::Notify>,
    jobs: jobs::Jobs,
    connection_profiles: HashMap<ConnectionId, String>,
    password_saves: HashMap<ConnectionId, password_save::PasswordSave>,
    profile_backups: HashMap<ConnectionId, Arc<profiles::ProfileBackup>>,
    session_secrets: HashMap<ConnectionId, ProfileSecrets>,
    database_switches: HashMap<ConnectionId, DatabaseSwitchState>,
    plan_stops: HashMap<ConnectionId, (u64, choscordb_export::Cancellation)>,
    events_tx: crate::event_channel::EventSender,
    events: mpsc::Receiver<Event>,
    shutdown: watch::Sender<bool>,
    config: EngineConfig,
    memory: Arc<memory::Memory>,
    cache: Arc<hot_cache::HotCache>,
    diagnostics: DiagnosticsSlot,
    assistant: Arc<assistant::Service>,
}
pub use choscordb_result_cache::DEFAULT_RESULT_BYTES as RESULT_VIEW_BYTES;
const EDIT_HISTORY_QUERY: QueryId = QueryId {
    slot: u32::MAX,
    generation: 0,
};
fn invalid_profile_id(profile_id: &Option<String>) -> bool {
    profile_id
        .as_ref()
        .is_some_and(|id| id.is_empty() || id.len() > 256 || id.contains('\0'))
}
fn cached_memory(
    config: &EngineConfig,
) -> std::io::Result<(Arc<memory::Memory>, Arc<hot_cache::HotCache>)> {
    let memory = memory::Memory::new(config.page_memory.clone())?;
    let cache = hot_cache::HotCache::new(&config.page_memory);
    memory.set_cache(&cache);
    Ok((memory, cache))
}
fn require_capacities(config: &EngineConfig) -> std::io::Result<()> {
    if config.command_capacity == 0
        || config.event_capacity == 0
        || config.max_connections == 0
        || config.max_queries == 0
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "engine capacities must be positive",
        ));
    }
    Ok(())
}
pub const METADATA_PAGE_SIZE: u32 = 1_000;
pub const MAX_METADATA_PAGE: u32 = 10_000;

impl Engine {
    pub fn set_diagnostics(&mut self, service: Arc<DiagnosticsService>) {
        if let Ok(mut slot) = self.diagnostics.write() {
            *slot = Some(service);
        }
    }
    pub fn new(
        config: EngineConfig,
        drivers: Vec<Arc<dyn DatabaseDriver>>,
    ) -> std::io::Result<Self> {
        Self::new_with_credentials(
            config,
            drivers,
            Arc::new(choscordb_credentials::UnavailableStore),
        )
    }
    pub fn new_with_credentials(
        config: EngineConfig,
        drivers: Vec<Arc<dyn DatabaseDriver>>,
        credentials: Arc<dyn choscordb_credentials::CredentialStore>,
    ) -> std::io::Result<Self> {
        require_capacities(&config)?;
        let registry = registry(drivers)?;
        let (memory, cache) = cached_memory(&config)?;
        let runtime = runtime()?;
        let (events_tx, events) = event_channel::event_channel(config.event_capacity);
        let (shutdown, _) = watch::channel(false);
        let (policy, policy_seen) = watch::channel(Arc::default());
        let profiles = profiles::start(
            config.storage_path.clone(),
            config.command_capacity,
            events_tx.clone(),
            shutdown.subscribe(),
            runtime.handle().clone(),
            credentials,
            policy,
        )?;
        let assistant = assistant::Service::start(
            assistant::Parts::new(policy_seen, &profiles, &registry, &events_tx),
            config.storage_path.as_deref(),
            runtime.handle(),
            shutdown.subscribe(),
        );
        Ok(Self {
            assistant,
            recovery: Default::default(),
            profiles,
            profile_tests: Arc::new(tokio::sync::Semaphore::new(config.max_connections)),
            released_memory: unused_memory::start(runtime.handle()),
            runtime: Some(runtime),
            drivers: registry,
            connections: Arena::default(),
            queries: Arena::default(),
            connection_count: 0,
            query_count: 0,
            query_owners: HashMap::new(),
            jobs: jobs::Jobs::default(),
            connection_profiles: HashMap::new(),
            password_saves: HashMap::new(),
            profile_backups: HashMap::new(),
            session_secrets: HashMap::new(),
            database_switches: HashMap::new(),
            plan_stops: HashMap::new(),
            events_tx,
            events,
            shutdown,
            config,
            memory,
            cache,
            diagnostics: Arc::new(RwLock::new(None)),
        })
    }
    pub fn connect(
        &mut self,
        driver: &str,
        options: ConnectionOptions,
    ) -> std::result::Result<ConnectionId, SubmitError> {
        self.ensure_running()?;
        if self.connection_count >= self.config.max_connections {
            return Err(SubmitError::ResourceLimit);
        }
        let driver = self
            .drivers
            .get(driver)
            .cloned()
            .ok_or(SubmitError::UnknownDriver)?;
        self.connect_driver(driver, options)
    }
    fn connect_driver(
        &mut self,
        driver: Arc<dyn DatabaseDriver>,
        options: ConnectionOptions,
    ) -> std::result::Result<ConnectionId, SubmitError> {
        self.connect_driver_with_timeout(driver, options, None)
    }
    fn connect_driver_with_timeout(
        &mut self,
        driver: Arc<dyn DatabaseDriver>,
        options: ConnectionOptions,
        attempt_timeout: Option<std::time::Duration>,
    ) -> std::result::Result<ConnectionId, SubmitError> {
        self.ensure_running()?;
        if self.connection_count >= self.config.max_connections {
            return Err(SubmitError::ResourceLimit);
        }
        let (tx, rx) = mpsc::channel(self.config.command_capacity);
        let (disconnect, disconnected) = watch::channel(false);
        let mut global_shutdown = self.shutdown.subscribe();
        let stop_connection = disconnect.clone();
        self.runtime
            .as_ref()
            .ok_or(SubmitError::ShuttingDown)?
            .spawn(async move {
                tokio::select! {
                    _ = global_shutdown.changed() => { stop_connection.send_replace(true); }
                    _ = stop_connection.closed() => {}
                }
            });
        let route = Arc::new(catalog::CatalogRoute::default());
        let fallback = tx.downgrade();
        let id = self.connections.insert(ConnectionSlot {
            driver: driver.id(),
            measured_plan: driver.measured_plan_format(),
            commands: tx,
            disconnect,
            catalog: route.clone(),
            search: driver.search_dialect(),
        });
        self.connection_count += 1;
        self.runtime
            .as_ref()
            .ok_or(SubmitError::ShuttingDown)?
            .spawn(actor::supervise(
                id,
                self.events_tx.clone(),
                actor::run(
                    id,
                    driver,
                    options,
                    attempt_timeout,
                    rx,
                    self.events_tx.clone(),
                    self.diagnostics.clone(),
                    disconnected,
                    self.config.cancellation_grace,
                    self.config.result_store.clone(),
                    self.config.result_store_directory.clone(),
                    self.memory.clone(),
                    self.cache.clone(),
                    (route, fallback),
                ),
            ));
        Ok(id)
    }
    pub fn execute(
        &mut self,
        connection: ConnectionId,
        sql: String,
        options: QueryOptions,
    ) -> std::result::Result<QueryId, SubmitError> {
        self.execute_with_profile(connection, sql, options, None)
    }
    pub fn open_object_data(
        &mut self,
        connection: ConnectionId,
        object: ObjectId,
        time: ObjectDataTime,
        options: QueryOptions,
    ) -> std::result::Result<QueryId, SubmitError> {
        if object.0.is_empty() || object.0.len() > 16384 {
            return Err(SubmitError::InvalidInput);
        }
        self.execute_source(
            connection,
            String::new(),
            options,
            None,
            Some((object, time)),
        )
    }
    pub fn execute_with_profile(
        &mut self,
        connection: ConnectionId,
        sql: String,
        options: QueryOptions,
        profile_id: Option<String>,
    ) -> std::result::Result<QueryId, SubmitError> {
        self.execute_source(connection, sql, options, profile_id, None)
    }
    fn history_ticket(
        &self,
        query: QueryId,
        sql: Arc<String>,
        profile_id: Option<String>,
    ) -> std::result::Result<crate::query_history::Ticket, SubmitError> {
        let _entered = self
            .runtime
            .as_ref()
            .ok_or(SubmitError::ShuttingDown)?
            .enter();
        Ok(crate::query_history::Ticket::new(
            query,
            sql,
            profile_id,
            self.assistant.history_memory(),
            self.profiles.clone(),
            self.events_tx.clone(),
        ))
    }
    fn execute_source(
        &mut self,
        connection: ConnectionId,
        sql: String,
        options: QueryOptions,
        profile_id: Option<String>,
        object: Option<(ObjectId, ObjectDataTime)>,
    ) -> std::result::Result<QueryId, SubmitError> {
        self.ensure_running()?;
        if invalid_profile_id(&profile_id) {
            return Err(SubmitError::InvalidInput);
        }
        if self.query_count >= self.config.max_queries {
            return Err(SubmitError::ResourceLimit);
        }
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        let tx = slot.commands.clone();
        let command_permit = tx.try_reserve().map_err(map_send)?;
        let event_sender = self.events_tx.clone();
        let event_permit = event_sender.try_reserve().map_err(map_send)?;
        let (id, cancel_rx, released) = self.insert_query(connection, options.page_size);
        event_permit.send(Event::QueryState {
            query: id,
            state: QueryState::Queued,
        });
        if let Some(service) = self
            .diagnostics
            .try_read()
            .ok()
            .and_then(|slot| slot.clone())
        {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "diagnostics are best-effort; a panic in them must not stop the engine"
            )]
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                service.observe_engine_event(
                    EngineBoundaryEvent::QueryQueued(
                        (u64::from(id.generation) << 32) | u64::from(id.slot),
                    ),
                    service.open_tabs(),
                );
            }));
        }
        let sql = Arc::new(sql);
        let history = match object {
            Some(_) => None,
            None => Some(self.history_ticket(id, sql.clone(), profile_id)?),
        };
        command_permit.send(actor::Request {
            command: actor::Command::Execute {
                query: id,
                sql,
                object,
                history,
                options,
                cancellation: cancel_rx,
                released,
            },
        });
        self.query_count += 1;
        self.query_owners.insert(id, connection);
        Ok(id)
    }
    pub fn query_driver(&self, query: QueryId) -> std::result::Result<&'static str, SubmitError> {
        let connection = self
            .queries
            .get(query)
            .ok_or(SubmitError::StaleHandle)?
            .connection;
        self.connections
            .get(connection)
            .map(|slot| slot.driver)
            .ok_or(SubmitError::StaleHandle)
    }
    pub fn start_export(
        &mut self,
        query: QueryId,
        destination: std::path::PathBuf,
        format: ExportFormat,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.ensure_running()?;
        let slot = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        let connection = slot.connection;
        if self.jobs.is_busy(connection, jobs::Lane::Session) {
            return Err(SubmitError::ResourceLimit);
        }
        let released = slot.released.subscribe();
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        let tx = slot.commands.clone();
        let permit = tx.try_reserve().map_err(map_send)?;
        let (id, cancellation) =
            self.jobs
                .start((connection, jobs::Lane::Session), move |export, error| {
                    Event::ExportFailed {
                        export,
                        query,
                        error,
                    }
                });
        permit.send(actor::Request {
            command: actor::Command::Export {
                export: id,
                query,
                destination,
                format,
                cancellation,
                released,
            },
        });
        Ok(id)
    }
    fn start_transfer(
        &mut self,
        connection: ConnectionId,
        failed: impl FnOnce(ExportId, DriverError) -> Event + Send + 'static,
        command: impl FnOnce(ExportId, choscordb_export::Cancellation) -> Transfer,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.ensure_running()?;
        if self.jobs.is_busy(connection, jobs::Lane::Session) {
            return Err(SubmitError::ResourceLimit);
        }
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        let permit = slot
            .commands
            .clone()
            .try_reserve_owned()
            .map_err(map_send)?;
        let (id, cancellation) = self.jobs.start((connection, jobs::Lane::Session), failed);
        permit.send(actor::Request {
            command: actor::Command::Transfer(command(id, cancellation)),
        });
        Ok(id)
    }
    pub fn export_tables(
        &mut self,
        connection: ConnectionId,
        targets: Vec<TableExportTarget>,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.start_transfer(
            connection,
            |export, error| Event::TableExportFailed {
                export,
                table: String::new(),
                error,
            },
            |export, cancellation| Transfer::ExportTables {
                export,
                targets,
                cancellation,
            },
        )
    }
    pub fn import_table(
        &mut self,
        connection: ConnectionId,
        request: TableImportRequest,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.start_transfer(
            connection,
            |import, error| Event::TableImportFailed {
                import,
                row: None,
                error,
            },
            |import, cancellation| Transfer::ImportTable {
                import,
                request: Box::new(request),
                cancellation,
            },
        )
    }
    pub fn run_sql_file(
        &mut self,
        connection: ConnectionId,
        request: SqlFileRun,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.start_transfer(
            connection,
            |run, error| Event::SqlFileFailed {
                run,
                statements: 0,
                error,
            },
            |run, cancellation| Transfer::RunSqlFile {
                run,
                request,
                cancellation,
            },
        )
    }
    pub fn start_backup(
        &mut self,
        connection: ConnectionId,
        request: BackupRequest,
    ) -> std::result::Result<ExportId, SubmitError> {
        let profile = self.profile_backups.get(&connection).cloned();
        self.start_transfer(
            connection,
            |run, error| Event::BackupFailed { run, error },
            |run, cancellation| Transfer::Backup {
                run,
                request: Box::new(request),
                cancellation,
                profile,
            },
        )
    }
    fn migration_pair(
        &self,
        source: ConnectionId,
        target: ConnectionId,
    ) -> std::result::Result<migration::MigrationPair, SubmitError> {
        let driver = |connection| {
            let slot = self.connections.get(connection);
            slot.map(|slot| slot.driver).ok_or(SubmitError::StaleHandle)
        };
        migration::MigrationPair::between(driver(source)?, driver(target)?)
            .map_err(|_| SubmitError::Unsupported)
    }
    pub fn start_migration(
        &mut self,
        source: ConnectionId,
        target: ConnectionId,
        request: MigrationRequest,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.ensure_running()?;
        if source == target || request.error().is_some() {
            return Err(SubmitError::InvalidInput);
        }
        let pair = self.migration_pair(source, target)?;
        if self.jobs.is_busy(source, jobs::Lane::Session) {
            return Err(SubmitError::ResourceLimit);
        }
        let sending = self
            .connections
            .get(source)
            .ok_or(SubmitError::StaleHandle)?
            .commands
            .clone()
            .try_reserve_owned()
            .map_err(map_send)?;
        let (sender, messages) = mpsc::channel(MIGRATION_PAGES);
        let mut stop = None;
        let run = self.start_transfer(
            target,
            |run, error| Event::MigrationFailed { run, error },
            |run, cancellation| {
                stop = Some(cancellation.clone());
                Transfer::Migration(Migration::In {
                    run,
                    pair,
                    messages,
                    cancellation,
                })
            },
        )?;
        self.jobs.lend(source, run);
        sending.send(actor::Request {
            command: actor::Command::Transfer(Transfer::Migration(Migration::Out {
                pair,
                request,
                cancellation: stop.unwrap_or_default(),
                sender,
            })),
        });
        Ok(run)
    }
    pub fn start_data_search(
        &mut self,
        connection: ConnectionId,
        request: DataSearchRequest,
    ) -> std::result::Result<ExportId, SubmitError> {
        self.ensure_running()?;
        request.check().map_err(|_| SubmitError::InvalidInput)?;
        if self.jobs.is_busy(connection, jobs::Lane::Search) {
            return Err(SubmitError::ResourceLimit);
        }
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        let route = slot
            .catalog
            .search_route()
            .ok_or(SubmitError::Disconnected)?;
        let dialect = slot.search;
        let runtime = self.runtime.as_ref().ok_or(SubmitError::ShuttingDown)?;
        let ledger = Arc::new(std::sync::Mutex::new(data_search::Ledger::default()));
        let failing = ledger.clone();
        let (id, cancellation) =
            self.jobs
                .start((connection, jobs::Lane::Search), move |search, error| {
                    let mut ledger = failing
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    ledger.stop(&error);
                    Event::DataSearch {
                        search,
                        update: Box::new(ledger.take_update()),
                    }
                });
        let following = ledger.clone();
        self.jobs.follow(id, move || {
            following
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take_update()
        });
        runtime.spawn(data_search::run(data_search::Search {
            id,
            dialect,
            opener: route.opener,
            request,
            ledger,
            stops: operation::Stops {
                cancellation,
                shutdown: route.shutdown,
                grace: route.grace,
            },
            events: route.events,
        }));
        Ok(id)
    }
    pub fn cancel_export(&self, export: ExportId) -> std::result::Result<(), SubmitError> {
        self.ensure_running()?;
        self.jobs
            .cancellation(export)
            .ok_or(SubmitError::StaleHandle)?
            .cancel();
        Ok(())
    }
    pub fn cancel(&self, query: QueryId) -> std::result::Result<(), SubmitError> {
        self.ensure_running()?;
        let slot = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        slot.cancellation.send_replace(true);
        Ok(())
    }
    pub fn refresh_sql_mode(
        &self,
        connection: ConnectionId,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        self.submit(connection, actor::Command::SqlMode { request_token })
    }
    fn insert_query(
        &mut self,
        connection: ConnectionId,
        page_size: PageSize,
    ) -> (QueryId, watch::Receiver<bool>, watch::Receiver<bool>) {
        let (cancellation, cancel_rx) = watch::channel(false);
        let (released, released_rx) = watch::channel(false);
        let (view_cancellation, _) = watch::channel(false);
        let id = self.queries.insert(QuerySlot {
            connection,
            page_size,
            cancellation,
            released,
            view_cancellation,
        });
        (id, cancel_rx, released_rx)
    }
    pub fn next_result_set(&mut self, query: QueryId) -> std::result::Result<QueryId, SubmitError> {
        self.ensure_running()?;
        let source = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        let (connection, page_size) = (source.connection, source.page_size);
        if self.query_count >= self.config.max_queries {
            return Err(SubmitError::ResourceLimit);
        }
        let permit = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?
            .commands
            .clone()
            .try_reserve_owned()
            .map_err(map_send)?;
        let (into, cancel_rx, released) = self.insert_query(connection, page_size);
        permit.send(actor::Request {
            command: actor::Command::NextResult {
                from: query,
                into,
                cancellation: cancel_rx,
                released,
            },
        });
        self.query_count += 1;
        self.query_owners.insert(into, connection);
        Ok(into)
    }
    pub fn fetch_page(&self, query: QueryId) -> std::result::Result<(), SubmitError> {
        let slot = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        let (owner, size) = (slot.connection, slot.page_size);
        self.submit(
            owner,
            actor::Command::Fetch {
                query,
                size,
                index: None,
                released: self
                    .queries
                    .get(query)
                    .ok_or(SubmitError::StaleHandle)?
                    .released
                    .subscribe(),
            },
        )
    }
    pub fn apply_result_view(
        &mut self,
        query: QueryId,
        filters: Vec<FilterCondition>,
        sort: Vec<ResultSort>,
    ) -> std::result::Result<(), SubmitError> {
        result_view::validate_sorts(&sort).map_err(|_| SubmitError::InvalidInput)?;
        let slot = self
            .queries
            .get_mut(query)
            .ok_or(SubmitError::StaleHandle)?;
        slot.view_cancellation.send_replace(false);
        let (owner, page_size) = (slot.connection, slot.page_size);
        let cancellation = slot.view_cancellation.subscribe();
        self.submit(
            owner,
            actor::Command::ApplyResultView {
                query,
                filters,
                sort,
                page_size,
                cancellation,
            },
        )
    }
    pub fn cancel_result_view(&self, query: QueryId) -> std::result::Result<(), SubmitError> {
        self.queries
            .get(query)
            .ok_or(SubmitError::StaleHandle)?
            .view_cancellation
            .send_replace(true);
        Ok(())
    }
    pub fn clear_result_view(&self, query: QueryId) -> std::result::Result<(), SubmitError> {
        let owner = self
            .queries
            .get(query)
            .ok_or(SubmitError::StaleHandle)?
            .connection;
        self.submit(owner, actor::Command::ClearResultView { query })
    }
    pub fn fetch_page_at(
        &self,
        query: QueryId,
        index: u64,
    ) -> std::result::Result<(), SubmitError> {
        let slot = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        let (owner, size) = (slot.connection, slot.page_size);
        self.submit(
            owner,
            actor::Command::Fetch {
                query,
                size,
                index: Some(index),
                released: self
                    .queries
                    .get(query)
                    .ok_or(SubmitError::StaleHandle)?
                    .released
                    .subscribe(),
            },
        )
    }
    pub fn read_remaining_rows(&self, query: QueryId) -> std::result::Result<(), SubmitError> {
        let owner = self
            .queries
            .get(query)
            .ok_or(SubmitError::StaleHandle)?
            .connection;
        self.submit(owner, actor::Command::FetchRest { query })
    }
    pub fn load_value(
        &self,
        query: QueryId,
        handle: Handle,
    ) -> std::result::Result<(), SubmitError> {
        let owner = self
            .queries
            .get(query)
            .ok_or(SubmitError::StaleHandle)?
            .connection;
        self.submit(owner, actor::Command::LoadValue { query, handle })
    }
    pub fn load_value_chunk(
        &self,
        query: QueryId,
        handle: Handle,
        offset: u64,
        max_bytes: usize,
    ) -> std::result::Result<(), SubmitError> {
        let slot = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        self.submit(
            slot.connection,
            actor::Command::LoadValueChunk {
                query,
                handle,
                offset,
                max_bytes,
                released: slot.released.subscribe(),
            },
        )
    }
    pub fn save_value_to_file(
        &self,
        query: QueryId,
        handle: Handle,
        destination: std::path::PathBuf,
    ) -> std::result::Result<(), SubmitError> {
        let slot = self.queries.get(query).ok_or(SubmitError::StaleHandle)?;
        self.submit(
            slot.connection,
            actor::Command::SaveValue {
                query,
                handle,
                destination,
                released: slot.released.subscribe(),
            },
        )
    }
    pub fn object_ddl(
        &self,
        connection: ConnectionId,
        object: ObjectId,
    ) -> std::result::Result<(), SubmitError> {
        self.object_ddl_request(connection, object, 0)
    }
    pub fn load_object_graph_request(
        &self,
        connection: ConnectionId,
        object: ObjectId,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if object.0.is_empty() || object.0.len() > 16384 {
            return Err(SubmitError::InvalidInput);
        }
        self.submit(
            connection,
            actor::Command::ObjectGraph {
                object,
                request_token,
            },
        )
    }
    pub fn object_ddl_request(
        &self,
        connection: ConnectionId,
        object: ObjectId,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        self.submit(
            connection,
            actor::Command::Ddl {
                object,
                request_token,
            },
        )
    }
    pub fn list_databases(
        &self,
        connection: ConnectionId,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        self.submit(connection, actor::Command::Databases { request_token })
    }
    pub fn switch_database(
        &mut self,
        connection: ConnectionId,
        options: ConnectionOptions,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if self.connection_profiles.contains_key(&connection) {
            return Err(SubmitError::InvalidInput);
        }
        self.submit_database_switch(connection, options, None, request_token)
    }
    fn submit_database_switch(
        &mut self,
        connection: ConnectionId,
        options: ConnectionOptions,
        backup: Option<Arc<profiles::ProfileBackup>>,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        let state = self.database_switch(connection);
        let next = database_switch_machine::step(&state, &DatabaseSwitchEvent::Requested)
            .map_err(|_| SubmitError::DatabaseSwitching)?;
        self.submit(
            connection,
            actor::Command::SwitchDatabase {
                options: Box::new(options),
                backup,
                request_token,
            },
        )?;
        self.database_switches.insert(connection, next);
        Ok(())
    }
    fn database_switch(&self, connection: ConnectionId) -> DatabaseSwitchState {
        self.database_switches
            .get(&connection)
            .copied()
            .unwrap_or_default()
    }
    fn ensure_changes_reach_their_database(
        &self,
        connection: ConnectionId,
    ) -> std::result::Result<(), SubmitError> {
        if self.database_switch(connection).accepts_changes() {
            Ok(())
        } else {
            Err(SubmitError::DatabaseSwitching)
        }
    }
    fn follow_database_switch(&mut self, event: &Event) {
        let (Event::DatabaseSwitched { connection, .. }
        | Event::DatabaseSwitchFailed { connection, .. }) = event
        else {
            return;
        };
        let state = self.database_switch(*connection);
        if let Ok(next) = database_switch_machine::step(&state, &DatabaseSwitchEvent::Reported) {
            self.database_switches.insert(*connection, next);
        }
    }
    pub fn apply_edit_batch(
        &self,
        connection: ConnectionId,
        batch: EditBatch,
        history: Option<EditHistory>,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if batch.statements.is_empty()
            || batch.statements.len() > 1000
            || batch
                .statements
                .iter()
                .any(|s| s.sql.len() > MAX_SQL_BYTES || s.params.len() > 256)
        {
            return Err(SubmitError::InvalidInput);
        }
        if history
            .as_ref()
            .is_some_and(|history| invalid_profile_id(&history.profile_id))
        {
            return Err(SubmitError::InvalidInput);
        }
        self.ensure_running()?;
        self.ensure_changes_reach_their_database(connection)?;
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        let permit = slot.commands.try_reserve().map_err(map_send)?;
        let history = match history {
            Some(history) => {
                let _entered = self
                    .runtime
                    .as_ref()
                    .ok_or(SubmitError::ShuttingDown)?
                    .enter();
                Some(crate::query_history::Ticket::new(
                    EDIT_HISTORY_QUERY,
                    Arc::new(history.sql),
                    history.profile_id,
                    self.assistant.history_memory(),
                    self.profiles.clone(),
                    self.events_tx.clone(),
                ))
            }
            None => None,
        };
        permit.send(actor::Request {
            command: actor::Command::Edit {
                batch,
                history,
                request_token,
            },
        });
        Ok(())
    }
    pub fn apply_ddl(
        &self,
        connection: ConnectionId,
        statements: Vec<String>,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if statements.is_empty()
            || statements.len() > 1000
            || statements.iter().any(|sql| sql.len() > MAX_SQL_BYTES)
        {
            return Err(SubmitError::InvalidInput);
        }
        self.ensure_changes_reach_their_database(connection)?;
        self.submit(
            connection,
            actor::Command::ApplyDdl {
                statements,
                request_token,
            },
        )
    }
    pub fn explain(
        &self,
        connection: ConnectionId,
        driver: impl Into<PlanSource>,
        statement: &str,
        request_token: u64,
    ) -> std::result::Result<(), String> {
        let driver = driver.into();
        let request = explain_sql(driver, statement)?;
        if request.sql().len() > MAX_SQL_BYTES {
            return Err(SubmitError::InvalidInput.to_string());
        }
        self.submit(
            connection,
            actor::Command::Explain {
                driver,
                request,
                request_token,
                stop: None,
            },
        )
        .map_err(|error| error.to_string())
    }
    pub fn edit_target_request(
        &self,
        connection: ConnectionId,
        object: ObjectId,
        time: ObjectDataTime,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if object.0.is_empty() || object.0.len() > 16384 {
            return Err(SubmitError::InvalidInput);
        }
        self.submit_catalog(
            connection,
            actor::CatalogRead::EditTarget {
                object,
                time,
                request_token,
            },
        )
    }
    pub fn edit_query_request(
        &self,
        connection: ConnectionId,
        sql: String,
        result_columns: Vec<String>,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if sql.is_empty()
            || sql.len() > MAX_SQL_BYTES
            || result_columns.is_empty()
            || result_columns.len() > 1000
            || result_columns.iter().any(|name| name.len() > 1024)
        {
            return Err(SubmitError::InvalidInput);
        }
        self.submit(
            connection,
            actor::Command::EditQuery {
                sql,
                result_columns,
                request_token,
            },
        )
    }
    pub fn result_cells_request(
        &self,
        connection: ConnectionId,
        object: Option<ObjectId>,
        sql: String,
        result_columns: Vec<String>,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        if object.is_none() == sql.is_empty()
            || object
                .as_ref()
                .is_some_and(|id| id.0.is_empty() || id.0.len() > 16_384)
            || sql.len() > MAX_SQL_BYTES
            || result_columns.is_empty()
            || result_columns.len() > 1000
            || result_columns.iter().any(|name| name.len() > 1024)
        {
            return Err(SubmitError::InvalidInput);
        }
        match object {
            Some(object) => self.submit_catalog(
                connection,
                actor::CatalogRead::ObjectCells {
                    object,
                    result_columns,
                    request_token,
                },
            ),
            None => self.submit(
                connection,
                actor::Command::ResultCells {
                    sql,
                    result_columns,
                    request_token,
                },
            ),
        }
    }
    pub fn load_metadata(
        &self,
        connection: ConnectionId,
        parent: Option<ObjectId>,
    ) -> std::result::Result<(), SubmitError> {
        self.load_metadata_request(connection, parent, 0)
    }
    pub fn load_metadata_request(
        &self,
        connection: ConnectionId,
        parent: Option<ObjectId>,
        request_token: u64,
    ) -> std::result::Result<(), SubmitError> {
        self.refresh_metadata_page(connection, parent, request_token, 0, MAX_METADATA_PAGE)
    }
    pub fn load_metadata_page(
        &self,
        connection: ConnectionId,
        parent: Option<ObjectId>,
        request_token: u64,
        offset: u64,
        limit: u32,
    ) -> std::result::Result<(), SubmitError> {
        self.metadata_page(connection, parent, request_token, offset, limit, true)
    }
    pub fn refresh_metadata_page(
        &self,
        connection: ConnectionId,
        parent: Option<ObjectId>,
        request_token: u64,
        offset: u64,
        limit: u32,
    ) -> std::result::Result<(), SubmitError> {
        self.metadata_page(connection, parent, request_token, offset, limit, false)
    }
    fn metadata_page(
        &self,
        connection: ConnectionId,
        parent: Option<ObjectId>,
        request_token: u64,
        offset: u64,
        limit: u32,
        show_saved: bool,
    ) -> std::result::Result<(), SubmitError> {
        if limit == 0 || limit > MAX_METADATA_PAGE {
            return Err(SubmitError::InvalidInput);
        }
        let cache = self
            .connection_profiles
            .get(&connection)
            .filter(|_| offset == 0)
            .map(|profile| metadata_cache::CacheTarget {
                profile: profile.clone(),
                store: self.profiles.clone(),
            });
        let read = |cache| actor::CatalogRead::Metadata {
            parent: parent.clone(),
            request_token,
            offset,
            limit,
            cache,
        };
        let Some(saved) = cache.clone().filter(|_| show_saved) else {
            return self.submit_catalog(connection, read(cache));
        };
        let live = self.reserve_catalog(connection)?;
        let read = read(cache);
        let events = self.events_tx.clone();
        self.runtime
            .as_ref()
            .ok_or(SubmitError::ShuttingDown)?
            .spawn(async move {
                let event = match saved.read(parent.clone()).await {
                    Ok(Some(objects)) => Some(Event::Metadata {
                        connection,
                        parent,
                        request_token,
                        objects,
                        offset: 0,
                        next_offset: None,
                        cached: true,
                    }),
                    Ok(None) => None,
                    Err(error) => Some(Event::OperationFailed { connection, error }),
                };
                if let Some(event) = event
                    && events.send(event).await.is_err()
                {
                    return;
                }
                live.send(read);
            });
        Ok(())
    }
    pub fn release_query(&mut self, query: QueryId) -> std::result::Result<(), SubmitError> {
        let Some(slot) = self.queries.get(query) else {
            return Ok(());
        };
        let owner = slot.connection;
        slot.released.send_replace(true);
        slot.cancellation.send_replace(true);
        slot.view_cancellation.send_replace(true);
        self.submit_release(owner, query)?;
        self.queries.remove(query);
        self.query_owners.remove(&query);
        self.query_count -= 1;
        self.released_memory.notify_one();
        Ok(())
    }
    pub fn disconnect(&mut self, connection: ConnectionId) -> std::result::Result<(), SubmitError> {
        self.ensure_running()?;
        self.connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?
            .disconnect
            .send_replace(true);
        self.connections.remove(connection);
        self.connection_profiles.remove(&connection);
        self.profile_backups.remove(&connection);
        self.session_secrets.remove(&connection);
        self.database_switches.remove(&connection);
        self.connection_count -= 1;
        self.released_memory.notify_one();
        Ok(())
    }
    pub fn cache_usage(&self) -> CacheUsage {
        self.cache.usage()
    }
    pub fn memory_usage(&self) -> MemoryUsage {
        self.memory.usage()
    }
    pub fn event_signal(&self) -> Arc<EventSignal> {
        self.events_tx.signal().clone()
    }
    pub fn try_event(&mut self) -> Option<Event> {
        if let Some(failed) = self.take_recovery_failure() {
            return Some(failed);
        }
        if let Some(delayed) = self.jobs.take_delayed() {
            return Some(delayed);
        }
        let event = self.events.try_recv().ok()?;
        if matches!(
            &event,
            Event::QueryPreferences { .. }
                | Event::Assistant(AssistantNotice::Preferences { .. })
                | Event::ResultColumns { .. }
                | Event::EditorPreferences { .. }
                | Event::AppearanceLayout { .. }
                | Event::HistoryFlushed { .. }
                | Event::WorkspaceSaved { .. }
                | Event::WorkspaceRestored { .. }
                | Event::WorkspaceTabsRestored { .. }
                | Event::HistoryListed { .. }
                | Event::HistorySearched { .. }
                | Event::HistoryCleared { .. }
                | Event::HistoryPolicy { .. }
                | Event::HistoryRecorded { .. }
                | Event::RecoveryFailed { .. }
        ) {
            self.advance_recovery();
        }
        let event = self.jobs.observe(event)?;
        self.follow_password_save(&event);
        self.follow_database_switch(&event);
        if let Event::Disconnected { connection } | Event::ConnectionFailed { connection, .. } =
            &event
        {
            let connection = *connection;
            self.forget_connection(connection);
            let lanes = [jobs::Lane::Session, jobs::Lane::Search];
            let reason = operation::connection_closing();
            return Some(self.jobs.end_before(connection, &lanes, &reason, event));
        }
        if let Event::DatabaseSwitched { connection, .. } = event {
            let reason = DriverError::new(
                ErrorKind::Disconnected,
                "The connection moved to another database.",
            );
            let lanes = [jobs::Lane::Search];
            return Some(self.jobs.end_before(connection, &lanes, &reason, event));
        }
        Some(event)
    }
    fn forget_connection(&mut self, connection: ConnectionId) {
        if self.connections.remove(connection).is_some() {
            self.connection_count -= 1;
        }
        self.connection_profiles.remove(&connection);
        self.profile_backups.remove(&connection);
        self.session_secrets.remove(&connection);
        self.database_switches.remove(&connection);
        self.plan_stops.remove(&connection);
        let ids: Vec<_> = self
            .query_owners
            .iter()
            .filter(|(_, owner)| **owner == connection)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.queries.remove(id);
            self.query_owners.remove(&id);
            self.query_count -= 1;
        }
    }
    pub fn initiate_shutdown(&self) {
        self.shutdown.send_replace(true);
    }
    fn ensure_running(&self) -> std::result::Result<(), SubmitError> {
        if *self.shutdown.borrow() {
            Err(SubmitError::ShuttingDown)
        } else {
            Ok(())
        }
    }
    fn submit_catalog(
        &self,
        connection: ConnectionId,
        read: actor::CatalogRead,
    ) -> std::result::Result<(), SubmitError> {
        self.reserve_catalog(connection)?.send(read);
        Ok(())
    }
    fn reserve_catalog(
        &self,
        connection: ConnectionId,
    ) -> std::result::Result<CatalogPermit, SubmitError> {
        self.ensure_running()?;
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        if let Some(reads) = slot.catalog.reads() {
            match reads.try_reserve_owned() {
                Ok(permit) => return Ok(CatalogPermit::Catalog(permit)),
                Err(mpsc::error::TrySendError::Full(_)) => return Err(SubmitError::QueueFull),
                Err(mpsc::error::TrySendError::Closed(_)) => {}
            }
        }
        slot.commands
            .clone()
            .try_reserve_owned()
            .map(CatalogPermit::Session)
            .map_err(map_send)
    }
    fn submit_release(
        &self,
        connection: ConnectionId,
        query: QueryId,
    ) -> std::result::Result<(), SubmitError> {
        self.ensure_running()?;
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        let request = actor::Request {
            command: actor::Command::Release(query),
        };
        match (slot.commands.try_send(request), &self.runtime) {
            (Err(mpsc::error::TrySendError::Full(request)), Some(runtime)) => {
                let commands = slot.commands.clone();
                runtime.spawn(async move { commands.send(request).await });
                Ok(())
            }
            (sent, _) => sent.map_err(map_send),
        }
    }
    fn submit(
        &self,
        connection: ConnectionId,
        command: actor::Command,
    ) -> std::result::Result<(), SubmitError> {
        self.ensure_running()?;
        let slot = self
            .connections
            .get(connection)
            .ok_or(SubmitError::StaleHandle)?;
        slot.commands
            .try_send(actor::Request { command })
            .map_err(map_send)
    }
}
enum CatalogPermit {
    Catalog(mpsc::OwnedPermit<actor::CatalogRead>),
    Session(mpsc::OwnedPermit<actor::Request>),
}
impl CatalogPermit {
    fn send(self, read: actor::CatalogRead) {
        match self {
            Self::Catalog(permit) => {
                permit.send(read);
            }
            Self::Session(permit) => {
                permit.send(actor::Request {
                    command: actor::Command::Catalog(read),
                });
            }
        }
    }
}
fn map_send<T>(error: mpsc::error::TrySendError<T>) -> SubmitError {
    match error {
        mpsc::error::TrySendError::Full(_) => SubmitError::QueueFull,
        mpsc::error::TrySendError::Closed(_) => SubmitError::Disconnected,
    }
}
impl Engine {
    pub fn runtime_handle(&self) -> Option<tokio::runtime::Handle> {
        self.runtime
            .as_ref()
            .map(|runtime| runtime.handle().clone())
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.initiate_shutdown();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
