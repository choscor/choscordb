use super::{ffi, pack};
use choscordb_core::related_rows::related_tables;
use choscordb_core::{Event, restored_with_copy, saved_as, saved_without};
use choscordb_driver_api::*;
impl Default for ffi::CellKindDto {
    fn default() -> Self {
        Self::Null
    }
}
pub(crate) fn value(cell: ffi::CellDto) -> std::result::Result<Value, ()> {
    use ffi::CellKindDto as Kind;
    let handle = || Handle {
        slot: cell.handle as u32,
        generation: (cell.handle >> 32) as u32,
    };
    Ok(match cell.kind {
        Kind::Null => Value::Null,
        Kind::Boolean => Value::Bool(cell.boolean),
        Kind::Integer => Value::Integer(cell.integer),
        Kind::Real => Value::Real(cell.real),
        Kind::Decimal => Value::Decimal(cell.text),
        Kind::Text => Value::Text(cell.text),
        Kind::Date => Value::Date(cell.text),
        Kind::Time => Value::Time(cell.text),
        Kind::Timestamp => Value::Timestamp(cell.text),
        Kind::Uuid => Value::Uuid(cell.text),
        Kind::Json => Value::Json(cell.text),
        Kind::Binary => Value::Binary(cell.bytes),
        Kind::FallbackText => Value::FallbackText {
            text: cell.text,
            database_type: cell.database_type,
        },
        Kind::Unavailable => Value::Unavailable {
            database_type: cell.database_type,
            reason: cell.text,
        },
        Kind::Deferred => Value::Deferred {
            handle: handle(),
            byte_length: cell.byte_length,
            database_type: cell.database_type,
        },
        Kind::DeferredFallback => Value::DeferredFallback {
            handle: handle(),
            byte_length: cell.byte_length,
            database_type: cell.database_type,
        },
        _ => return Err(()),
    })
}
fn graph_dto(graph: ObjectGraph, object: &ObjectId) -> ffi::ObjectGraphDto {
    let cells = choscordb_core::schema_graph_layout(&graph);
    let related = related_tables(&graph, object);
    ffi::ObjectGraphDto {
        availability: match graph.availability {
            MetadataAvailability::Available => ffi::GraphAvailabilityDto::Available,
            MetadataAvailability::Unsupported => ffi::GraphAvailabilityDto::Unsupported,
            MetadataAvailability::Unavailable => ffi::GraphAvailabilityDto::Unavailable,
        },
        reason: graph.reason,
        warnings: graph.warnings,
        tables: graph
            .tables
            .into_iter()
            .zip(cells)
            .map(|(table, cell)| ffi::GraphTableDto {
                column: cell.column,
                row: cell.row,
                group: cell.group.map_or(-1, i64::from),
                id: table.id.0,
                qualified_name: table.qualified_name,
                columns: table
                    .columns
                    .into_iter()
                    .map(|column| ffi::GraphColumnDto {
                        name: column.name,
                        database_type: column.database_type,
                        primary_key: column.primary_key,
                        foreign_key: column.foreign_key,
                    })
                    .collect(),
            })
            .collect(),
        edges: graph
            .edges
            .into_iter()
            .map(|edge| ffi::GraphEdgeDto {
                id: edge.id,
                source_id: edge.source_id.0,
                target_id: edge.target_id.0,
                source_columns: edge.source_columns,
                target_columns: edge.target_columns,
            })
            .collect(),
        related: related
            .tables
            .into_iter()
            .map(crate::related_rows::table_dto)
            .collect(),
        related_state: crate::screen_state::panel_state_dto(related.state),
        related_detail: related.detail,
    }
}
fn column(c: Column) -> ffi::ColumnDto {
    ffi::ColumnDto {
        name: c.name,
        database_type: c.database_type,
        has_precision: c.precision.is_some(),
        precision: c.precision.unwrap_or_default(),
        has_scale: c.scale.is_some(),
        scale: c.scale.unwrap_or_default(),
        timezone: c.timezone.unwrap_or_default(),
        nullability: c.nullable.map(i8::from).unwrap_or(-1),
    }
}
fn stored_page(
    mut stored: ffi::BridgeEvent,
    first_row: u64,
    elapsed: Option<std::time::Duration>,
) -> ffi::BridgeEvent {
    (stored.has_duration, stored.duration_ms) = measured(elapsed);
    stored.kind = "stored_page".into();
    stored.first_row = first_row;
    stored
}
fn measured(elapsed: Option<std::time::Duration>) -> (bool, u64) {
    let milliseconds = elapsed.unwrap_or_default().as_millis();
    (
        elapsed.is_some(),
        u64::try_from(milliseconds).unwrap_or(u64::MAX),
    )
}
fn property(property: choscordb_driver_api::MetadataProperty) -> ffi::MetadataPropertyDto {
    ffi::MetadataPropertyDto {
        value: choscordb_driver_api::property_display(&property).to_owned(),
        name: property.name,
        availability: format!("{:?}", property.availability).to_lowercase(),
        reason: property.reason,
    }
}
pub(crate) fn cell(value: Value) -> ffi::CellDto {
    let mut c = ffi::CellDto {
        foreign_key_filterable: foreign_key_value_filterable(&value),
        ..Default::default()
    };
    c.kind = match value {
        Value::Null => ffi::CellKindDto::Null,
        Value::Bool(b) => {
            c.boolean = b;
            ffi::CellKindDto::Boolean
        }
        Value::Integer(n) => {
            c.integer = n;
            ffi::CellKindDto::Integer
        }
        Value::Real(n) => {
            c.real = n;
            ffi::CellKindDto::Real
        }
        Value::Decimal(s) => {
            c.text = s;
            ffi::CellKindDto::Decimal
        }
        Value::Text(s) => {
            c.text = s;
            ffi::CellKindDto::Text
        }
        Value::Date(s) => {
            c.text = s;
            ffi::CellKindDto::Date
        }
        Value::Time(s) => {
            c.text = s;
            ffi::CellKindDto::Time
        }
        Value::Timestamp(s) => {
            c.text = s;
            ffi::CellKindDto::Timestamp
        }
        Value::Uuid(s) => {
            c.text = s;
            ffi::CellKindDto::Uuid
        }
        Value::Json(s) => {
            c.text = s;
            ffi::CellKindDto::Json
        }
        Value::Binary(bytes) => {
            c.bytes = bytes;
            ffi::CellKindDto::Binary
        }
        Value::FallbackText {
            text,
            database_type,
        } => {
            c.text = text;
            c.database_type = database_type;
            ffi::CellKindDto::FallbackText
        }
        Value::DeferredFallback {
            handle,
            byte_length,
            database_type,
        } => {
            c.handle = pack(handle);
            c.byte_length = byte_length;
            c.database_type = database_type;
            ffi::CellKindDto::DeferredFallback
        }
        Value::Unavailable {
            database_type,
            reason,
        } => {
            c.text = reason;
            c.database_type = database_type;
            ffi::CellKindDto::Unavailable
        }
        Value::Deferred {
            handle,
            byte_length,
            database_type,
        } => {
            c.handle = pack(handle);
            c.byte_length = byte_length;
            c.database_type = database_type;
            ffi::CellKindDto::Deferred
        }
    };
    c
}
fn edit_target(target: EditTarget) -> ffi::EditTargetDto {
    ffi::EditTargetDto {
        qualified_name: target.qualified_name,
        parameter_style: target.parameter_style,
        columns: target
            .columns
            .into_iter()
            .map(|column| ffi::EditColumnDto {
                duplicable: column.duplicable(),
                name: column.name,
                database_type: column.database_type,
                nullable: column.nullable,
                generated: column.generated,
                key: column.key,
            })
            .collect(),
        key_columns: target.key_columns,
        reason: target.reason,
    }
}
pub(crate) fn error(e: &mut ffi::BridgeEvent, error: DriverError) {
    e.error = error.message;
    e.vendor_code = error.vendor_code.unwrap_or_default();
    e.error_kind = format!("{:?}", error.kind);
}
fn capabilities(c: DriverCapabilities) -> u64 {
    [
        c.schemas,
        c.transactions,
        c.native_cancellation,
        c.server_cursors,
        c.multiple_result_sets,
        c.explain_plans,
        c.editable_results,
        c.stored_procedures,
        c.database_specific_objects,
        c.ddl,
    ]
    .into_iter()
    .enumerate()
    .fold(0, |n, (bit, on)| n | ((on as u64) << bit))
}
fn edit_failed(e: &mut ffi::BridgeEvent, err: DriverError) -> &'static str {
    e.edit_outcome = match err.kind {
        ErrorKind::OutcomeUnknown => ffi::GridEditEventDto::ApplyUnknown,
        _ if err.saved_statements > 0 => ffi::GridEditEventDto::ApplyUnknown,
        _ => ffi::GridEditEventDto::ApplyFailed,
    };
    error(e, err);
    "edit_failed"
}

fn settled(event: &mut ffi::BridgeEvent, request_token: u64, kind: &'static str) -> &'static str {
    event.request_token = request_token;
    kind
}

fn profiles_imported(
    event: &mut ffi::BridgeEvent,
    request_token: u64,
    imported: choscordb_core::ImportedIds,
) -> &'static str {
    event.imported_profiles = imported.profiles;
    event.imported_folders = imported.folders;
    settled(event, request_token, "profiles_imported")
}

fn host_key_candidate(
    candidate: choscordb_driver_api::SshHostKeyCandidate,
) -> ffi::SshHostKeyCandidateDto {
    let (target_kind, target_id, target_index) = match &candidate.target {
        choscordb_driver_api::SshHostKeyTarget::Target => ("target", String::new(), 0),
        choscordb_driver_api::SshHostKeyTarget::Jump(id) => ("jump", id.clone(), 0),
        choscordb_driver_api::SshHostKeyTarget::JumpIndex(index) => {
            ("jump_index", String::new(), *index as u32)
        }
    };
    ffi::SshHostKeyCandidateDto {
        target_kind: target_kind.into(),
        target_id,
        target_index,
        original_host: candidate.original_host.clone(),
        hostname: candidate.hostname.clone(),
        port: candidate.port,
        host_key_alias: candidate.host_key_alias.clone().unwrap_or_default(),
        key_type: candidate.key_type.clone(),
        public_key: candidate.public_key.clone(),
        sha256: candidate.sha256.clone(),
        opaque_json: serde_json::to_string(&candidate)
            .expect("validated SSH host key candidate serializes"),
    }
}

fn sql_file_counts(
    e: &mut ffi::BridgeEvent,
    run: choscordb_core::ExportId,
    statements: u64,
    failed: u64,
) {
    e.id = pack(run);
    e.exported_rows = statements;
    e.exported_tables = failed;
}

fn request_failed(
    e: &mut ffi::BridgeEvent,
    request_token: u64,
    err: DriverError,
    kind: &'static str,
) -> &'static str {
    e.request_token = request_token;
    error(e, err);
    kind
}

fn profile_folder(folder: choscordb_core::ProfileFolder) -> ffi::ProfileFolderDto {
    ffi::ProfileFolderDto {
        id: folder.id,
        name: folder.name,
        collapsed: folder.collapsed,
    }
}

fn backup_finished(
    e: &mut ffi::BridgeEvent,
    run: choscordb_core::ExportId,
    saved: Option<&std::path::Path>,
    kept: Option<&std::path::Path>,
    left_out: &[String],
) -> &'static str {
    e.id = pack(run);
    e.object = match (kept, saved) {
        (Some(file), _) => restored_with_copy(file),
        (None, _) if !left_out.is_empty() => saved_without(left_out),
        (None, Some(file)) => saved_as(file),
        (None, None) => String::new(),
    };
    "backup_finished"
}

fn database_job(e: &mut ffi::BridgeEvent, event: Event) -> &'static str {
    match event {
        Event::BackupOutput { run, line } => {
            e.id = pack(run);
            e.object = line;
            "backup_output"
        }
        Event::BackupFinished {
            run,
            saved,
            kept,
            left_out,
        } => backup_finished(e, run, saved.as_deref(), kept.as_deref(), &left_out),
        Event::BackupFailed { run, error: err } => {
            e.id = pack(run);
            error(e, err);
            "backup_failed"
        }
        Event::MigrationProgress {
            run,
            table,
            completed,
            total,
            rows,
        } => {
            e.id = pack(run);
            e.object = table;
            e.exported_tables = completed;
            e.export_table_total = total;
            e.exported_rows = rows;
            "migration_progress"
        }
        Event::MigrationFinished {
            run,
            tables,
            rows,
            notes,
        } => {
            e.id = pack(run);
            e.exported_tables = tables;
            e.exported_rows = rows;
            e.warnings = notes;
            "migration_finished"
        }
        Event::MigrationFailed { run, error: err } => {
            e.id = pack(run);
            error(e, err);
            "migration_failed"
        }
        _ => "unknown",
    }
}

pub fn event(
    event: Event,
    leases: &std::sync::Mutex<Arena<choscordb_core::PageLease>>,
) -> ffi::BridgeEvent {
    let mut transfer = None;
    let mut e = ffi::BridgeEvent::default();
    e.kind = match event {
        Event::SshHostKeysInspected {
            request_token,
            candidates,
        } => {
            e.request_token = request_token;
            e.host_key_candidates = candidates.into_iter().map(host_key_candidate).collect();
            "ssh_host_keys_inspected"
        }
        Event::SshHostKeyApproved {
            request_token,
            outcome,
        } => {
            e.request_token = request_token;
            e.host_key_approval = match outcome {
                choscordb_driver_api::SshHostKeyApproval::Approved => "approved",
                choscordb_driver_api::SshHostKeyApproval::OutcomeUnknown => "outcome_unknown",
            }
            .into();
            "ssh_host_key_approved"
        }
        Event::SshHostKeyFailed {
            request_token,
            error: err,
        } => {
            e.request_token = request_token;
            error(&mut e, err);
            "ssh_host_key_failed"
        }
        Event::EditQuery {
            connection,
            request_token,
            query,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            let columns = query.aligned_columns();
            e.edit_target = edit_target(EditTarget {
                columns,
                reason: query.reason,
                ..query.target
            });
            "edit_query"
        }
        Event::EditQueryFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            error(&mut e, err);
            "edit_query_failed"
        }
        Event::ResultCells {
            connection,
            request_token,
            columns,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.result_cell_metadata = columns
                .into_iter()
                .map(|column| ffi::ResultCellMetadataDto {
                    source_column: column.source_column,
                    source_object: column.source_object,
                    source_qualified_name: column.source_qualified_name,
                    nullability: column.nullable.map(i8::from).unwrap_or(-1),
                    boolean: column.boolean,
                    enum_choices: column.enum_choices,
                    fk_target_object: column.fk_target_object,
                    fk_target_qualified_name: column.fk_target_qualified_name,
                    fk_target_column: column.fk_target_column,
                })
                .collect();
            "result_cells"
        }
        Event::ResultCellsFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            error(&mut e, err);
            "result_cells_failed"
        }
        Event::EditTarget {
            connection,
            request_token,
            target,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.edit_target = edit_target(target);
            "edit_target"
        }
        Event::EditTargetFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            error(&mut e, err);
            "edit_target_failed"
        }
        Event::EditApplied {
            connection,
            request_token,
            summary,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.edit_affected_rows = summary.affected_rows;
            e.edit_outcome = ffi::GridEditEventDto::Applied;
            "edit_applied"
        }
        Event::EditFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            edit_failed(&mut e, err)
        }
        Event::ExplainReady {
            connection,
            request_token,
            plan,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.plan_summary = plan.summary;
            e.plan = plan
                .nodes
                .into_iter()
                .map(super::query_plan::node)
                .collect();
            "explain_ready"
        }
        Event::ExplainFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            error(&mut e, err);
            "explain_failed"
        }
        Event::AppearanceLayout {
            request_token,
            appearance,
        } => {
            e.request_token = request_token;
            e.has_appearance = appearance.is_some();
            e.appearance_layout =
                super::appearance::dto(appearance.unwrap_or_else(Default::default));
            "appearance_layout"
        }
        Event::Assistant(notice) => super::assistant::notice(&mut e, notice),
        Event::QueryPreferences {
            request_token,
            preferences,
        } => {
            e.request_token = request_token;
            e.query_preferences = super::query_preferences::dto(preferences);
            "query_preferences"
        }
        Event::ResultColumns {
            request_token,
            context,
            hidden,
        } => {
            e.request_token = request_token;
            e.result_columns_context = context;
            e.hidden_columns = hidden;
            "result_columns"
        }
        Event::EditorPreferences {
            request_token,
            preferences,
        } => {
            e.request_token = request_token;
            e.editor_preferences = super::preferences::dto(preferences);
            "editor_preferences"
        }
        Event::HistoryFlushed { request_token } => {
            e.request_token = request_token;
            "history_flushed"
        }
        Event::HistoryWriteFailed { query, error: err } => {
            e.id = pack(query);
            error(&mut e, err);
            "history_write_failed"
        }
        Event::WorkspaceSaved { request_token } => {
            e.request_token = request_token;
            "workspace_saved"
        }
        Event::WorkspaceRestored {
            request_token,
            documents,
        } => {
            e.request_token = request_token;
            e.documents = documents
                .into_iter()
                .map(super::recovery::document)
                .collect();
            "workspace_restored"
        }
        Event::WorkspaceTabsRestored {
            request_token,
            snapshot,
        } => {
            e.request_token = request_token;
            e.active_tab = snapshot.active_index as u32;
            e.workspace_tabs = snapshot
                .tabs
                .into_iter()
                .map(super::recovery::workspace_tab)
                .collect();
            "workspace_tabs_restored"
        }
        Event::HistoryListed {
            request_token,
            entries,
        } => {
            e.request_token = request_token;
            e.history = entries
                .into_iter()
                .map(super::recovery::history_entry)
                .collect();
            "history_listed"
        }
        Event::HistorySearched {
            request_token,
            entries,
            incomplete,
            next_offset,
        } => {
            e.request_token = request_token;
            e.history = entries
                .into_iter()
                .map(super::recovery::history_entry)
                .collect();
            e.history_incomplete = incomplete;
            e.history_next_offset = next_offset;
            "history_searched"
        }
        Event::HistoryCleared { request_token } => {
            settled(&mut e, request_token, "history_cleared")
        }
        Event::HistoryPolicy {
            request_token,
            policy,
        } => {
            e.request_token = request_token;
            e.history_policy = ffi::HistoryPolicyDto {
                enabled: policy.enabled,
                max_age_days: policy.max_age_days,
                max_records: policy.max_records,
            };
            "history_policy"
        }
        Event::HistoryRecorded {
            request_token,
            recorded,
        } => {
            e.request_token = request_token;
            e.history_recorded = recorded;
            "history_recorded"
        }
        Event::RecoveryFailed {
            request_token,
            error: err,
        } => request_failed(&mut e, request_token, err, "recovery_failed"),
        Event::Profiles {
            request_token,
            profiles,
            folders,
        } => {
            e.request_token = request_token;
            e.profile_folders = folders.into_iter().map(profile_folder).collect();
            e.profiles = profiles.into_iter().map(profile).collect();
            "profiles"
        }
        Event::ProfileFoldersChanged { request_token } => {
            settled(&mut e, request_token, "profile_folders_changed")
        }
        Event::ProfilesImported {
            request_token,
            imported,
        } => profiles_imported(&mut e, request_token, imported),
        Event::ProfileSaved {
            request_token,
            profile: value,
            warning,
        } => {
            e.request_token = request_token;
            e.profiles = vec![profile(*value)];
            e.warnings = warning.into_iter().collect();
            "profile_saved"
        }
        Event::ProfileDeleted {
            request_token,
            id,
            warning,
        } => {
            e.request_token = request_token;
            e.profile_id = id;
            e.warnings = warning.into_iter().collect();
            "profile_deleted"
        }
        Event::ProfileTested { request_token } => settled(&mut e, request_token, "profile_tested"),
        Event::ProfileFailed {
            request_token,
            error: err,
        } => request_failed(&mut e, request_token, err, "profile_failed"),
        Event::TableExportProgress {
            export,
            completed,
            total,
            rows,
        } => {
            e.id = pack(export);
            e.exported_tables = completed;
            e.export_table_total = total;
            e.exported_rows = rows;
            "table_export_progress"
        }
        Event::TableExportFinished {
            export,
            tables,
            rows,
        } => {
            e.id = pack(export);
            e.exported_tables = tables;
            e.export_table_total = tables;
            e.exported_rows = rows;
            "table_export_finished"
        }
        Event::TableExportFailed {
            export,
            table,
            error: err,
        } => {
            e.id = pack(export);
            e.object = table;
            error(&mut e, err);
            "table_export_failed"
        }
        Event::DataSearch { search, update } => {
            e.id = pack(search);
            e.search = crate::data_search::update(*update);
            "data_search"
        }
        Event::SqlFileProgress {
            run,
            statements,
            failed,
            bytes,
            total_bytes,
        } => {
            sql_file_counts(&mut e, run, statements, failed);
            e.exported_bytes = bytes;
            e.total_bytes = total_bytes;
            "sql_file_progress"
        }
        Event::SqlFileFinished {
            run,
            statements,
            failed,
            errors,
        } => {
            sql_file_counts(&mut e, run, statements, failed);
            e.warnings = errors;
            "sql_file_finished"
        }
        Event::SqlFileFailed {
            run,
            statements,
            error: err,
        } => {
            sql_file_counts(&mut e, run, statements, 0);
            error(&mut e, err);
            "sql_file_failed"
        }
        job @ (Event::BackupOutput { .. }
        | Event::BackupFinished { .. }
        | Event::BackupFailed { .. }
        | Event::MigrationProgress { .. }
        | Event::MigrationFinished { .. }
        | Event::MigrationFailed { .. }) => database_job(&mut e, job),
        Event::TableImportProgress {
            import,
            rows,
            total,
        } => {
            e.id = pack(import);
            e.exported_rows = rows;
            e.total_rows = total;
            "table_import_progress"
        }
        Event::TableImportFinished { import, rows } => {
            e.id = pack(import);
            e.exported_rows = rows;
            "table_import_finished"
        }
        Event::TableImportFailed {
            import,
            row,
            error: mut err,
        } => {
            e.id = pack(import);
            if let Some(row) = row {
                err.message = format!("Row {row}: {}", err.message);
            }
            error(&mut e, err);
            "table_import_failed"
        }
        Event::ExportProgress {
            export,
            query,
            rows,
            bytes,
        } => {
            e.id = pack(export);
            e.query_id = pack(query);
            e.exported_rows = rows;
            e.exported_bytes = bytes;
            "export_progress"
        }
        Event::ExportFinished {
            export,
            query,
            rows,
            bytes,
        } => {
            e.id = pack(export);
            e.query_id = pack(query);
            e.exported_rows = rows;
            e.exported_bytes = bytes;
            "export_finished"
        }
        Event::ExportFailed {
            export,
            query,
            error: err,
        } => {
            e.id = pack(export);
            e.query_id = pack(query);
            error(&mut e, err);
            "export_failed"
        }
        Event::ValueChunk {
            query,
            handle,
            chunk,
            lease,
        } => {
            transfer = Some(lease);
            e.id = pack(query);
            e.value_handle = pack(handle);
            e.chunk_offset = chunk.offset;
            e.total_bytes = chunk.total_bytes;
            e.chunk_kind = match chunk.kind {
                DeferredKind::Text => "text",
                DeferredKind::Binary => "binary",
            }
            .into();
            e.chunk_bytes = chunk.bytes;
            "value_chunk"
        }
        Event::ValueChunkFailed {
            query,
            handle,
            offset,
            error: err,
        } => {
            e.id = pack(query);
            e.value_handle = pack(handle);
            e.chunk_offset = offset;
            error(&mut e, err);
            "value_chunk_failed"
        }
        Event::Value {
            query,
            handle,
            value,
        } => {
            e.id = pack(query);
            e.value_handle = pack(handle);
            e.cells = vec![cell(value)];
            "value"
        }
        Event::ValueSaved {
            query,
            handle,
            bytes,
        } => {
            e.id = pack(query);
            e.value_handle = pack(handle);
            e.total_bytes = bytes;
            "value_saved"
        }
        Event::ValueSaveFailed {
            query,
            handle,
            error: err,
        } => {
            e.id = pack(query);
            e.value_handle = pack(handle);
            error(&mut e, err);
            "value_save_failed"
        }
        Event::Ddl {
            connection,
            object,
            ddl,
            request_token,
        } => {
            e.id = pack(connection);
            e.object = object.0;
            e.ddl = ddl;
            e.request_token = request_token;
            "ddl"
        }
        Event::DdlFailed {
            connection,
            object,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.object = object.0;
            e.request_token = request_token;
            error(&mut e, err);
            "ddl_failed"
        }
        Event::Databases {
            connection,
            request_token,
            databases,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.databases = databases
                .choices
                .into_iter()
                .map(|choice| ffi::CodeLabelDto {
                    code: choice.target,
                    label: choice.label,
                })
                .collect();
            e.current_database = databases.current;
            "databases"
        }
        Event::DatabasesFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            error(&mut e, err);
            "databases_failed"
        }
        Event::SessionSqlMode {
            connection,
            mode,
            request_token,
        } => {
            e.request_token = request_token;
            e.id = pack(connection);
            e.sql_mode = mode;
            e.has_sql_mode = true;
            "session_sql_mode"
        }
        Event::Connected {
            transaction_active,
            connection,
            capabilities: c,
            notices,
        } => {
            e.id = pack(connection);
            e.warnings = notices;
            e.capabilities = capabilities(c);
            e.has_transaction_state = transaction_active.is_some();
            e.transaction_active = transaction_active.unwrap_or(false);
            "connected"
        }
        Event::DatabaseSwitched {
            connection,
            request_token,
            transaction_active,
            notices,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.warnings = notices;
            e.has_transaction_state = transaction_active.is_some();
            e.transaction_active = transaction_active.unwrap_or(false);
            "database_switched"
        }
        Event::DatabaseSwitchFailed {
            connection,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            error(&mut e, err);
            "database_switch_failed"
        }
        Event::Disconnected { connection } => {
            e.id = pack(connection);
            "disconnected"
        }
        Event::ConnectionFailed {
            connection,
            error: err,
        } => {
            e.id = pack(connection);
            error(&mut e, err);
            "connection_failed"
        }
        Event::QueryState { query, state } => {
            e.id = pack(query);
            e.query_state = crate::screen_state::query_state_dto(state);
            "query_state"
        }
        Event::ResultViewProgress {
            query,
            scanned_rows,
            buffered_rows,
        } => {
            e.id = pack(query);
            e.result_view_scanned_rows = scanned_rows;
            e.result_view_buffered_rows = buffered_rows;
            "result_view_progress"
        }
        Event::ResultViewApplied { query, rows } => {
            e.id = pack(query);
            e.result_view_rows = rows;
            "result_view_applied"
        }
        Event::ResultViewFailed { query, error: err } => {
            e.id = pack(query);
            error(&mut e, err);
            "result_view_failed"
        }
        Event::Schema {
            query,
            columns,
            lease,
        } => {
            transfer = Some(lease);
            e.id = pack(query);
            e.columns = columns.into_iter().map(column).collect();
            "schema"
        }
        Event::StoredPage {
            query,
            first_row,
            page,
            lease,
            elapsed,
        } => {
            let shown = self::event(Event::Page { query, page, lease }, leases);
            return stored_page(shown, first_row, elapsed);
        }
        Event::Page { query, page, lease } => {
            transfer = Some(lease);
            let page = std::sync::Arc::unwrap_or_clone(page);
            e.id = pack(query);
            e.page_index = page.index;
            e.row_count = page.rows.len() as u32;
            e.column_count = page
                .rows
                .first()
                .map(|r| r.len() as u32)
                .unwrap_or_default();
            e.has_more = page.has_more;
            e.cells = page.rows.into_iter().flatten().map(cell).collect();
            "page"
        }
        Event::QueryFinished {
            query,
            duration,
            summary,
        } => {
            e.id = pack(query);
            (_, e.duration_ms) = measured(Some(duration));
            e.has_transaction_state = summary.transaction_active.is_some();
            e.transaction_active = summary.transaction_active.unwrap_or_default();
            e.has_affected_rows = summary.affected_rows.is_some();
            e.affected_rows = summary.affected_rows.unwrap_or_default();
            e.has_more_results = summary.has_more_results;
            e.has_sql_mode = summary.sql_mode.is_some();
            e.sql_mode = summary.sql_mode.unwrap_or_default();
            e.warnings = summary.warnings;
            "query_finished"
        }
        Event::TransactionState { connection, active } => {
            e.id = pack(connection);
            e.has_transaction_state = true;
            e.transaction_active = active;
            "transaction_state"
        }
        Event::QueryFailed { query, error: err } => {
            e.id = pack(query);
            error(&mut e, err);
            "query_failed"
        }
        Event::Metadata {
            request_token,
            connection,
            parent,
            objects,
            offset,
            next_offset,
            cached,
        } => {
            e.metadata_cached = cached;
            e.metadata_offset = offset;
            e.has_more_metadata = next_offset.is_some();
            e.next_metadata_offset = next_offset.unwrap_or_default();
            e.id = pack(connection);
            e.request_token = request_token;
            e.parent = parent.map(|p| p.0).unwrap_or_default();
            e.objects = objects
                .into_iter()
                .map(|o| (o.column_metadata().cloned(), o))
                .map(|(metadata, o)| ffi::MetadataDto {
                    id: o.id.0,
                    parent: o.parent.map(|p| p.0).unwrap_or_default(),
                    name: o.name,
                    qualified_name: o.qualified_name,
                    kind: format!("{:?}", o.kind).to_lowercase(),
                    has_children: o.has_children,
                    has_column: metadata.is_some(),
                    inspection: metadata
                        .as_ref()
                        .map(choscordb_driver_api::column_inspection)
                        .unwrap_or_default()
                        .into_iter()
                        .map(property)
                        .collect(),
                    column: metadata.map(column).unwrap_or_default(),
                    primary_key: choscordb_driver_api::primary_key_column(&o.properties),
                    properties: o.properties.into_iter().map(property).collect(),
                })
                .collect();
            "metadata"
        }
        Event::ObjectGraph {
            connection,
            object,
            request_token,
            graph,
        } => {
            e.id = pack(connection);
            e.request_token = request_token;
            e.graph = graph_dto(graph, &object);
            e.object = object.0;
            "object_graph"
        }
        Event::ObjectGraphFailed {
            connection,
            object,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.object = object.0;
            e.request_token = request_token;
            error(&mut e, err);
            "object_graph_failed"
        }
        Event::MetadataFailed {
            connection,
            parent,
            request_token,
            error: err,
        } => {
            e.id = pack(connection);
            e.parent = parent.map(|p| p.0).unwrap_or_default();
            e.request_token = request_token;
            error(&mut e, err);
            "metadata_failed"
        }
        Event::OperationFailed {
            connection,
            error: err,
        } => {
            e.id = pack(connection);
            error(&mut e, err);
            "operation_failed"
        }
    }
    .into();
    if let Some(lease) = transfer {
        e.reserved_bytes = lease.reserved_bytes() as u64;
        e.lease_id = pack(
            leases
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(lease),
        );
        e.has_lease = true;
    }
    e
}

fn proxy_options(proxy: Option<choscordb_driver_api::SocksProxy>) -> String {
    proxy
        .map(|proxy| serde_json::to_string(&proxy).expect("proxy settings serialize"))
        .unwrap_or_default()
}

fn tls_code(mode: &TlsMode) -> &'static str {
    match mode {
        TlsMode::Disable => "disable",
        TlsMode::VerifyFull => "verify_full",
        TlsMode::VerifyCa => "verify_ca",
        TlsMode::Require => "require",
        TlsMode::Prefer => "prefer",
    }
}

fn fill_ssh(dto: &mut ffi::ProfileDto, ssh: choscordb_driver_api::SshTunnel) {
    dto.ssh_enabled = true;
    dto.ssh_options = serde_json::to_string(&ssh.options).expect("SSH options serialize");
    dto.ssh_host = ssh.host;
    dto.ssh_port = ssh.port;
    dto.ssh_user = ssh.user;
    dto.ssh_authentication = match ssh.authentication {
        SshAuthentication::Agent => "agent",
        SshAuthentication::PublicKey => "public_key",
        SshAuthentication::Password => "password",
    }
    .into();
    dto.ssh_identity_source = match ssh.identity_source {
        choscordb_driver_api::SshIdentitySource::File => "file",
        choscordb_driver_api::SshIdentitySource::Inline => "inline",
    }
    .into();
    dto.ssh_identity_file = ssh.identity_file.unwrap_or_default();
}

fn fill_server(
    dto: &mut ffi::ProfileDto,
    proxy: Option<choscordb_driver_api::SocksProxy>,
    host: String,
    port: u16,
    user: String,
) {
    dto.proxy_options = proxy_options(proxy);
    dto.host = host;
    dto.port = port;
    dto.user = user;
}

fn fill_tls(dto: &mut ffi::ProfileDto, tls: choscordb_core::PostgresTls) {
    dto.tls = tls_code(&tls.mode).into();
    dto.root_certificate = tls.root_certificate_path.unwrap_or_default();
    dto.tls_client_identity = tls.client_identity_path.unwrap_or_default();
    dto.tls_client_key = tls.client_key_path.unwrap_or_default();
}

pub(crate) fn profile(value: choscordb_core::ConnectionProfile) -> ffi::ProfileDto {
    let mut tags = ffi::ProfileDto::default();
    crate::profile_tags::fill(&mut tags, &value);
    let mut dto = ffi::ProfileDto {
        row_limit: value.row_limit,
        id: value.id,
        name: value.name,
        group_id: value.group_id.unwrap_or_default(),
        credential_ref: value.credential_ref.unwrap_or_default(),
        ssh_credential_ref: value.ssh_credential_ref.unwrap_or_default(),
        ssh_private_key_ref: value.ssh_private_key_ref.unwrap_or_default(),
        tls_credential_ref: value.tls_credential_ref.unwrap_or_default(),
        proxy_credential_ref: value.proxy_credential_ref.unwrap_or_default(),
        ssh_jump_credential_refs: serde_json::to_string(&value.ssh_jump_credential_refs)
            .unwrap_or_default(),
        ssh_jump_private_key_refs: serde_json::to_string(&value.ssh_jump_private_key_refs)
            .unwrap_or_default(),
        ..tags
    };
    dto.driver = value.configuration.driver_id().into();
    let ssh = match value.configuration {
        choscordb_core::ProfileConfiguration::Sqlite { path, read_only }
        | choscordb_core::ProfileConfiguration::Duckdb { path, read_only } => {
            dto.path = path;
            dto.read_only = read_only;
            None
        }
        choscordb_core::ProfileConfiguration::Mysql {
            proxy,
            host,
            port,
            database,
            user,
            tls,
            ssh,
        }
        | choscordb_core::ProfileConfiguration::Mariadb {
            proxy,
            host,
            port,
            database,
            user,
            tls,
            ssh,
        }
        | choscordb_core::ProfileConfiguration::ClickHouse {
            proxy,
            host,
            port,
            database,
            user,
            tls,
            ssh,
        }
        | choscordb_core::ProfileConfiguration::Nosql {
            proxy,
            host,
            port,
            database,
            user,
            tls,
            ssh,
            ..
        }
        | choscordb_core::ProfileConfiguration::Postgres {
            proxy,
            host,
            port,
            database,
            user,
            tls,
            ssh,
        } => {
            fill_server(&mut dto, proxy, host, port, user);
            dto.database = database;
            fill_tls(&mut dto, tls);
            ssh
        }
        choscordb_core::ProfileConfiguration::Oracle {
            proxy,
            host,
            port,
            service,
            user,
            tls,
            ssh,
        } => {
            fill_server(&mut dto, proxy, host, port, user);
            dto.connect_by = service.connect_by().into();
            dto.database = service.name().into();
            dto.tls = tls_code(&tls).into();
            ssh
        }
        choscordb_core::ProfileConfiguration::SqlServer {
            proxy,
            host,
            port,
            database,
            user,
            tls,
            ssh,
        } => {
            fill_server(&mut dto, proxy, host, port, user);
            dto.database = database;
            dto.tls = tls_code(&tls).into();
            ssh
        }
    };
    if let Some(ssh) = ssh {
        fill_ssh(&mut dto, ssh);
    }
    dto
}
