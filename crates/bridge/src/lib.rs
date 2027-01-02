mod appearance;
mod appearance_session;
pub use appearance_session::{
    RustAppearanceSession, appearance_editor_split, appearance_session_failed,
    appearance_session_new, appearance_session_preview, appearance_session_replied,
    appearance_session_status, appearance_session_step,
};
mod graph_report;
pub use appearance::{
    appearance_layout_default, appearance_layout_get, appearance_layout_reset,
    appearance_layout_set, appearance_theme_valid,
};
pub use graph_report::object_graph_report;
mod completion;
mod data_directory;
mod data_search;
mod query_parameters;
pub use data_directory::application_data_directory;
mod convert;
mod deferred_assembler;
mod event_forwarder;
mod fault;
pub use deferred_assembler::{
    RustDeferredAssembler, deferred_assembler_initial_error, deferred_assembler_new,
    deferred_assembler_push,
};
pub use event_forwarder::EVENT_DRAIN_BUDGET;
pub use fault::internal_fault_fixture;
mod data_file;
mod diagnostics;
mod document_io;
pub use data_file::{
    data_file, data_file_path, data_file_patterns, data_file_supported, unsaved_profile_name,
};
mod driver_engine;
pub use driver_engine::{driver_engine_cancel, driver_engine_download, driver_engine_status};
mod edit_value;
mod foreign_key_filter;
mod grid_edit;
mod grid_history;
mod result_page;
pub use grid_history::{
    RustGridHistory, grid_history_clear, grid_history_labels, grid_history_new,
    grid_history_record, grid_history_redo, grid_history_undo,
};
mod metadata_policy;
mod navigator;
pub use navigator::{
    RustCompletionBudget, RustNavigatorSearch, RustObjectLookup, completion_budget,
    completion_budget_keep, completion_budget_visit, metadata_definition_name,
    metadata_relation_subtype_name, navigator_filter_search, navigator_object_search,
    navigator_page_error, navigator_repeated_object_error, navigator_search_keep_result,
    navigator_search_load_failed, navigator_search_start_walk, navigator_search_summary,
    navigator_search_unavailable, navigator_search_visit, navigator_search_walk_later,
    object_lookup, object_lookup_expected_id, object_lookup_step,
};
mod related_rows;
pub use related_rows::{
    RustRelatedRows, related_rows_choose, related_rows_new, related_rows_policy, related_rows_reply,
};
mod row_panel;
mod run_all;
pub use row_panel::{RustRowPanel, row_panel_new, row_panel_step};
pub use run_all::{
    RustRunAll, run_all_active, run_all_can_stop, run_all_new, run_all_report, run_all_start,
};
mod workspace_recovery;
pub use workspace_recovery::{
    RustWorkspaceRecovery, workspace_recovery_new, workspace_recovery_status,
    workspace_recovery_step,
};
mod quick_filter;
pub use quick_filter::{quick_filter_compose_policy, quick_filter_options_policy};
mod backup;
mod database_action;
mod result_copy;
mod sql_file;
pub use database_action::{
    apply_database_action, database_action_kinds, database_action_plan,
    database_actions_unavailable_reason,
};
mod trigger_script;
fn sql_plan(result: std::result::Result<String, String>) -> ffi::SqlPlanDto {
    match result {
        Ok(sql) => ffi::SqlPlanDto {
            sql,
            error: String::new(),
        },
        Err(error) => ffi::SqlPlanDto {
            sql: String::new(),
            error,
        },
    }
}
pub use trigger_script::{has_triggers, trigger_script, trigger_script_kinds};
mod value_preview;
pub use value_preview::{pdf_page_image, value_preview, value_preview_error};
mod closing;
mod closing_question;
mod migration;
mod structure_edit;
mod table_export;
mod table_import;
pub use backup::{
    backup_extension, backup_form, backup_presentation, backup_problem, start_backup,
};
pub use closing::{begin_shutdown, shutdown};
pub use closing_question::{close_connections_question, disconnect_question};
pub use data_search::{
    data_search_error, data_search_modes, data_search_scopes, data_search_time_limits,
    start_data_search,
};
pub use migration::{
    migration_blocked, migration_copies, migration_error, migration_form, start_migration,
};
pub use sql_file::{run_sql_file, sql_file_modes, sql_file_path_error, sql_file_report};
pub use structure_edit::{
    apply_structure, edit_structure_grid, structure_change_kinds, structure_grid, structure_plan,
    structure_types, structure_unavailable_reason,
};
pub use table_export::{
    export_tables, result_export_dialect, result_export_dialects, result_export_errors,
    result_export_formats, start_result_export, table_export_defaults, table_export_error,
    table_export_formats, table_export_line_breaks,
};
pub use table_import::{
    import_table, table_import_conflicts, table_import_default_mapping, table_import_defaults,
    table_import_encodings, table_import_error, table_import_formats, table_import_preview,
    table_import_review, table_import_unavailable_reason,
};
mod query_plan;
pub use query_plan::{measure_plan, plan_measure_offer, stop_plan};
mod sql_edit;
pub use sql_edit::{
    row_limit_choices, script_keywords, sql_apply_row_limit, sql_format_edit, sql_toggle_comment,
};
mod screen_state;
pub use screen_state::{
    change_count_text, counted_text, export_presentation, export_transition, grid_applied_report,
    grid_edit_note, grid_edit_presentation, grid_edit_transition, grid_undo_rule,
    import_presentation, migration_presentation, panel_observation, panel_presentation,
    panel_transition, pending_changes_text, pin_presentation, pin_transition, plan_presentation,
    plan_transition, profile_form_transition, profile_operation_presentation,
    profile_test_presentation, profile_test_transition, query_presentation, query_result_state,
    query_transition, sql_file_presentation, ssh_trust_note, start_screen, updater_presentation,
};
mod result_json;
pub use choscordb_core::CLIPBOARD_SQL_TABLE_REQUIRED;
pub use choscordb_core::clone_object_name;
pub use choscordb_driver_api::{real_text, saved_object_pane};
pub use completion::*;
pub use diagnostics::*;
pub use document_io::{
    document_path_status, path_not_unicode_text, read_cell_file, read_sql_document_file,
    write_cell_file, write_sql_document_file,
};
pub use edit_value::parse_grid_edit_value_policy;
pub use foreign_key_filter::{foreign_key_predicate_policy, foreign_key_value_filterable_policy};
pub use grid_edit::{
    RustReviewedEdits, grid_binary_column_policy, grid_cell_kind_policies, grid_cell_locked_error,
    grid_edit_refusal_text, grid_edit_review, grid_editability_policy, grid_paste_plan,
    grid_row_duplicate_error_policy, grid_row_insert_error_policy, grid_set_value_policy,
    grid_temporal_kind_policy, grid_temporal_start_policy, grid_temporal_text_policy,
    review_grid_edits, review_grid_undo, set_value_kinds,
};
pub use metadata_policy::{
    navigator_object_visible_policy, system_schema_node_policy, system_schemas_hidden_policy,
};
pub use query_parameters::*;
pub use result_copy::{copy_format_options, render_copy_policy};
pub use result_json::{render_json_cell_policy, render_json_page_policy, render_json_row_policy};
pub use result_page::{page_shape_error, result_filter_draft};
mod preferences;
mod profile_draft;
mod profile_tags;
pub use profile_tags::{job_gate, profile_tag_options, sql_execution_gate};
mod quick_search;
pub use profile_draft::{
    profile_draft_credentials, profile_draft_defaults, profile_draft_normalize,
    profile_draft_validate, profile_driver_form, profile_has_saved_credentials,
    profile_held_secrets, profile_host_for_driver, profile_port_for_driver, profile_tls_off_help,
};
pub use quick_search::{
    QuickSearchQuery, RustEditorScan, TextFilterQuery, TextFinderQuery, editor_scan_begin_pass,
    editor_scan_can_read, editor_scan_finish, editor_scan_incomplete, editor_scan_keep_rows,
    editor_scan_line, editor_scan_new, editor_scan_pass_has_room, editor_scan_row_room,
    history_recording_off_note, quick_history_step, quick_search_limits, quick_search_plan,
    quick_search_query, quick_search_score, quick_search_status, text_filter_accepts,
    text_filter_blank, text_filter_query, text_finder, text_finder_find_all,
};
mod result_columns;
pub use result_columns::{
    result_column_toggle, result_columns_context, result_columns_get, result_columns_set,
};
mod assistant;
pub use assistant::{
    assistant_answer, assistant_exit_code, assistant_preferences_get, assistant_preferences_set,
    assistant_setup,
};
mod query_preferences;
pub use query_preferences::{
    query_preference_limits, query_preferences_get, query_preferences_set,
};
mod templates;
pub use templates::*;
mod object_action;
pub use object_action::*;
mod pins;
pub use pins::{
    pin_follow_object, pin_identity_key, pin_load, pin_mark_unavailable, pin_remove,
    pin_remove_profile, pin_save, pin_toggle, pin_valid,
};
mod preview_capture;
pub use preview_capture::write_preview_capture_file;
mod profile_folders;
mod profile_import;
mod profile_url;
mod recovery;
mod saved_sql;
mod secret_prompt;
pub use saved_sql::{
    next_document_number, saved_sql_create_folder, saved_sql_document_identity,
    saved_sql_drag_expand_milliseconds, saved_sql_import, saved_sql_list_directory, saved_sql_move,
    saved_sql_prepare_directory, saved_sql_read_file, saved_sql_root, saved_sql_set_keyword,
    saved_sql_sorts, saved_sql_suggested_path,
};
mod update;
mod update_flow;
mod value_window;
use choscordb_core::{Engine, EngineConfig};
use choscordb_driver_api::*;
pub use preferences::*;
pub use profile_folders::{
    profile_folder_collapse, profile_folder_delete, profile_folder_move, profile_folder_name_error,
    profile_folder_save,
};
pub use profile_import::{
    OpenedConnectionImport, connection_import_read, connection_import_shown,
    connection_import_sources, profile_import, profile_import_undo,
};
pub use profile_url::{profile_draft_from_url, profile_url_detected};
pub use recovery::*;
pub use secret_prompt::secret_prompt;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
    time::Duration,
};
pub use update::{
    RustUpdateSession, update_check_interval_seconds, update_consent_load,
    update_consent_load_legacy_ini, update_consent_load_native, update_consent_migrate,
    update_consent_save, update_progress_poll_milliseconds, update_run_linux_helper,
    update_session_begin_check, update_session_cancel, update_session_check,
    update_session_discard_staged, update_session_download, update_session_install,
    update_session_new, update_session_new_failure_fixture, update_session_progress,
    update_startup_check_delay_milliseconds, update_take_windows_failure_marker,
    update_write_readiness,
};
pub use update_flow::{
    RustUpdateConsent, RustUpdateFlow, update_consent_begin, update_consent_failed,
    update_consent_loaded, update_consent_saved, update_consent_state_new, update_flow_baseline,
    update_flow_download, update_flow_downloaded, update_flow_new, update_flow_offered_version,
    update_flow_state, update_flow_step,
};
pub use value_window::{
    RustValueCollection, RustValueWindow, value_collection_new, value_collection_received,
    value_window_current, value_window_failed, value_window_following, value_window_new,
    value_window_preceding, value_window_preceding_within, value_window_received,
    value_window_show, value_window_view,
};
// SAFETY: cxx generates the unsafe ABI glue for this one declarative boundary. The bridge's
// generated static assertions validate the shared layouts and signatures, while transport tests
// exercise every public message family across the boundary. Hand-written unsafe remains denied.
#[allow(
    unsafe_code,
    reason = "audited cxx::bridge expansion is the sole generated FFI boundary"
)]
#[choscordb_bridge_guard::guarded(
    error_text(
        begin_shutdown,
        create_template_unavailable_reason,
        data_search_error,
        database_actions_unavailable_reason,
        deferred_assembler_initial_error,
        diagnostics_warning,
        grid_cell_locked_error,
        grid_edit_refusal_text,
        grid_row_duplicate_error_policy,
        grid_row_insert_error_policy,
        initialization_error,
        migration_blocked,
        migration_error,
        navigator_page_error,
        navigator_repeated_object_error,
        navigator_search_unavailable,
        object_action_unavailable_reason,
        object_script_unavailable_reason,
        page_shape_error,
        profile_folder_name_error,
        saved_sql_create_folder,
        saved_sql_import,
        saved_sql_prepare_directory,
        saved_sql_set_keyword,
        sql_file_path_error,
        sql_template_unavailable_reason,
        ssh_known_hosts_path_error,
        ssh_private_key_text_error,
        structure_unavailable_reason,
        table_import_error,
        table_import_unavailable_reason,
        text_replacement_error,
        update_consent_save,
        validate_connection_profile,
        value_detail_error,
        value_preview_error
    ),
    text(
        backup_extension,
        change_count_text,
        clone_object_name,
        counted_text,
        data_file_path,
        data_file_patterns,
        unsaved_profile_name,
        diagnostic_category_label,
        diagnostics_export_destination,
        diagnostics_folder_path,
        failure_text,
        grid_edit_note,
        object_kind_label_policy,
        grid_temporal_kind_policy,
        history_recording_off_note,
        object_display_name,
        metadata_definition_name,
        metadata_relation_subtype_name,
        object_lookup_expected_id,
        database_label,
        shortcut_blocks_typing,
        profile_database_label,
        object_tab_context,
        other_database_note,
        path_not_unicode_text,
        pending_changes_text,
        pin_identity_key,
        profile_host_for_driver,
        profile_tls_off_help,
        quick_search_status,
        real_text,
        recovery_document_id,
        recovery_hint_text,
        relation_phrase,
        result_columns_context,
        result_export_dialect,
        saved_sql_root,
        saved_sql_suggested_path,
        ssh_known_hosts_path_note,
        ssh_default_known_hosts_path,
        ssh_trust_note,
        update_flow_baseline,
        update_flow_offered_version,
        value_preview_row_text
    )
)]
#[cxx::bridge(namespace = "choscordb")]
pub mod ffi {
    #[derive(Default)]
    struct PreviewControlDto {
        name: String,
        theme: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }
    #[derive(Default)]
    struct PreviewCaptureDto {
        section: String,
        specimen: String,
        source: String,
        surface: String,
        logical_width: u32,
        logical_height: u32,
        source_device_scale: f64,
        themes: String,
        font: String,
        qt: String,
        platform: String,
        os: String,
        controls: Vec<PreviewControlDto>,
    }
    #[derive(Default)]
    struct PreviewCaptureResultDto {
        png_written: bool,
        error: String,
    }
    #[derive(Default)]
    struct Submit {
        accepted: bool,
        id: u64,
        error: String,
    }
    #[derive(Default)]
    struct DiagnosticRecordDto {
        event: u16,
        driver: u16,
        error_class: u16,
        duration_bucket: u16,
        open_tabs: i32,
        duration_ms: i32,
        force_memory: bool,
    }
    struct DiagnosticCountDto {
        name: String,
        count: u64,
    }
    #[derive(Default)]
    struct DiagnosticSummaryDto {
        estimated_bytes: u64,
        category_counts: Vec<DiagnosticCountDto>,
        duration_bucket_counts: Vec<DiagnosticCountDto>,
        from_utc: String,
        to_utc: String,
        unavailable_categories: Vec<String>,
        dropped_records: u64,
        has_history: bool,
    }
    #[derive(Default)]
    struct DiagnosticExportDto {
        success: bool,
        cancelled: bool,
        error: String,
    }
    #[derive(Default)]
    struct DiagnosticClearDto {
        success: bool,
        error: String,
    }
    #[derive(Default)]
    struct ColumnDto {
        name: String,
        database_type: String,
        has_precision: bool,
        precision: u32,
        has_scale: bool,
        scale: i32,
        timezone: String,
        nullability: i8,
    }
    #[derive(Debug)]
    enum CellKindDto {
        Null,
        Boolean,
        Integer,
        Real,
        Decimal,
        Text,
        Date,
        Time,
        Timestamp,
        Uuid,
        Json,
        Binary,
        FallbackText,
        DeferredFallback,
        Unavailable,
        Deferred,
        InvalidUnicode,
    }
    #[derive(Default)]
    struct CellDto {
        kind: CellKindDto,
        text: String,
        integer: i64,
        real: f64,
        boolean: bool,
        bytes: Vec<u8>,
        handle: u64,
        byte_length: u64,
        database_type: String,
        foreign_key_filterable: bool,
    }
    #[derive(Clone)]
    struct ResultSortDto {
        column: u32,
        direction: String,
    }
    #[derive(Default)]
    struct HiddenColumnsToggleDto {
        hidden: Vec<String>,
        error: String,
    }
    #[derive(Default)]
    struct ResultSortToggleDto {
        sorts: Vec<ResultSortDto>,
        error: String,
    }
    #[derive(Default)]
    struct ResultFilterDto {
        column: u32,
        operation: String,
        value_kind: String,
        value: String,
    }
    #[derive(Default)]
    struct ResultFilterDraftDto {
        valid: bool,
        condition: ResultFilterDto,
        error: String,
    }
    struct GridEditColumnDto {
        name: String,
        result_name: String,
        database_type: String,
        key: bool,
        generated: bool,
        enum_source_column: String,
        enum_choices: Vec<String>,
    }
    struct GridEditRowDto {
        current: Vec<CellDto>,
        original: Vec<CellDto>,
        touched: Vec<u8>,
        expressions: Vec<String>,
        inserted: bool,
        deleted: bool,
    }
    #[derive(Default)]
    struct GridDateTimeDto {
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    }
    #[derive(Default)]
    struct GridTemporalStartDto {
        known: bool,
        picked: GridDateTimeDto,
    }
    #[derive(Default)]
    struct GridTemporalTextDto {
        text: String,
        error: String,
    }
    struct GridSetValueRequestDto {
        kind: String,
        driver: String,
        database_type: String,
        inserted: bool,
        nullable_known: bool,
        nullable: bool,
    }
    #[derive(Default)]
    struct GridSetValueDto {
        outcome: String,
        text: String,
        expression: String,
        error: String,
    }
    struct GridEditRequestDto {
        driver: String,
        qualified_name: String,
        parameter_style: String,
        reason: String,
        object_read_only: bool,
        columns: Vec<GridEditColumnDto>,
        rows: Vec<GridEditRowDto>,
    }
    #[derive(Default)]
    struct GridEditabilityDto {
        editable: Vec<u8>,
        insert_editable: Vec<u8>,
        key_columns: Vec<u8>,
        can_insert: bool,
        can_delete: bool,
        reason: String,
    }
    #[derive(Default)]
    struct GridEditReviewDto {
        text: String,
        note: String,
        error: String,
    }
    #[derive(Debug)]
    enum GatedJobDto {
        Backup,
        Restore,
        RestoreNew,
        Migration,
        SqlFile,
    }
    #[derive(Debug)]
    enum ExecutionScope {
        Current,
        All,
    }
    #[derive(Debug)]
    enum SqlHighlightKind {
        Keyword,
        String,
        Identifier,
        Comment,
        Number,
    }
    struct SqlHighlightSpanDto {
        start: u32,
        length: u32,
        kind: SqlHighlightKind,
    }
    enum QuickFilterOperator {
        Equals,
        NotEquals,
        Less,
        LessEqual,
        Greater,
        GreaterEqual,
        In,
        Like,
        IsNull,
        IsNotNull,
    }
    struct QuickFilterOptionDto {
        operation: QuickFilterOperator,
        label: String,
        enabled: bool,
        reason: String,
    }
    #[derive(Default)]
    struct QuickFilterCompositionDto {
        expression: String,
        validation_error: String,
        error: String,
    }
    #[derive(Default)]
    struct ForeignKeyPredicateDto {
        valid: bool,
        expression: String,
    }
    #[derive(Default)]
    struct ParsedGridEditValueDto {
        valid: bool,
        cell: CellDto,
        error: String,
    }
    struct JsonViewRowDto {
        cells: Vec<CellDto>,
        touched: Vec<u8>,
        inserted: bool,
    }
    struct JsonResolvedCellDto {
        row: u32,
        column: u32,
        value: CellDto,
    }
    enum JsonViewStateDto {
        Ready,
        NeedsDeferred,
        Invalid,
        Unavailable,
    }
    #[derive(Default)]
    struct JsonViewResultDto {
        state: JsonViewStateDto,
        json: String,
        error: String,
    }
    #[derive(Default)]
    struct CopyCellDto {
        selected: bool,
        original: CellDto,
        has_resolved: bool,
        resolved: CellDto,
        inserted_omitted: bool,
    }
    struct CopyRowDto {
        cells: Vec<CopyCellDto>,
    }
    #[derive(Default)]
    struct CopyResolutionDto {
        has_original: bool,
        original: CellDto,
        resolved: CellDto,
    }
    #[derive(Default)]
    struct CopyRequestDto {
        rows: Vec<CopyRowDto>,
        resolutions: Vec<CopyResolutionDto>,
        byte_budget: u64,
        valid_unicode: bool,
        format: String,
        columns: Vec<String>,
        source_tables: Vec<String>,
        driver: String,
    }
    struct ClosingQuestionDto {
        text: String,
        action: String,
    }
    struct CodeLabelDto {
        code: String,
        label: String,
    }
    struct BackupOptionDto {
        code: String,
        label: String,
        default_on: bool,
    }
    #[derive(Default)]
    struct SecretPromptDto {
        asked: bool,
        ssh: bool,
        title: String,
        reason: String,
        label: String,
        can_save: bool,
    }
    #[derive(Default)]
    struct MigrationFormDto {
        one: String,
        many: String,
        label: String,
        limits: Vec<String>,
    }
    #[derive(Default)]
    struct BackupFormDto {
        options: Vec<BackupOptionDto>,
        unavailable: String,
        uses_tool: bool,
        only_adds: bool,
        notes: Vec<String>,
    }
    struct BackupRequestDto {
        restore: bool,
        file: String,
        tool_folder: String,
        options: Vec<String>,
    }
    #[derive(Default)]
    struct CopyResultDto {
        text: String,
        error: String,
    }
    #[derive(Default)]
    struct EditColumnDto {
        name: String,
        database_type: String,
        nullable: bool,
        generated: bool,
        key: bool,
        duplicable: bool,
    }
    struct PlanNodeDto {
        depth: u32,
        operation: String,
        target: String,
        cost: String,
        rows: String,
        detail: String,
        measured: bool,
        time: String,
        share: f64,
        slowest: bool,
        measured_rows: String,
        timing: String,
    }
    #[derive(Default)]
    struct EditTargetDto {
        qualified_name: String,
        parameter_style: String,
        columns: Vec<EditColumnDto>,
        key_columns: Vec<String>,
        reason: String,
    }
    #[derive(Default)]
    struct ResultCellMetadataDto {
        source_column: String,
        source_object: String,
        source_qualified_name: String,
        nullability: i8,
        boolean: bool,
        enum_choices: Vec<String>,
        fk_target_object: String,
        fk_target_qualified_name: String,
        fk_target_column: String,
    }
    #[derive(Default)]
    struct MetadataPropertyDto {
        name: String,
        value: String,
        availability: String,
        reason: String,
    }
    #[derive(Default)]
    struct MetadataDto {
        id: String,
        parent: String,
        name: String,
        qualified_name: String,
        kind: String,
        has_children: bool,
        has_column: bool,
        column: ColumnDto,
        primary_key: bool,
        inspection: Vec<MetadataPropertyDto>,
        properties: Vec<MetadataPropertyDto>,
    }
    #[derive(Default)]
    struct ProfileDto {
        id: String,
        name: String,
        group_id: String,
        driver: String,
        path: String,
        read_only: bool,
        host: String,
        port: u16,
        database: String,
        connect_by: String,
        user: String,
        tls: String,
        tls_enabled: bool,
        root_certificate: String,
        tls_client_identity: String,
        tls_client_key: String,
        tls_credential_ref: String,
        proxy_options: String,
        proxy_credential_ref: String,
        ssh_jump_credential_refs: String,
        ssh_private_key_ref: String,
        ssh_jump_private_key_refs: String,
        ssh_options: String,
        session_connection_timeout_seconds: u32,
        credential_ref: String,
        ssh_credential_ref: String,
        ssh_enabled: bool,
        ssh_host: String,
        ssh_port: u16,
        ssh_user: String,
        ssh_authentication: String,
        ssh_identity_source: String,
        ssh_identity_file: String,
        environment: String,
        environment_label: String,
        color: String,
        safety: String,
        assistant: String,
        tone: String,
        tag_label: String,
        chip_label: String,
        row_limit: u32,
    }
    #[derive(Default)]
    struct ProfileFolderDto {
        id: String,
        name: String,
        collapsed: bool,
    }
    #[derive(Default)]
    struct ConnectionImportSourceDto {
        title: String,
        path: String,
    }
    #[derive(Clone, Default)]
    struct ConnectionImportRowDto {
        name: String,
        driver: String,
        address: String,
        folder: String,
        status: String,
        available: bool,
        selected: bool,
    }
    #[derive(Clone, Default)]
    struct ConnectionImportDto {
        rows: Vec<ConnectionImportRowDto>,
        notes: String,
        error: String,
        has_passwords: bool,
        password_note: String,
        locked: bool,
    }
    #[derive(Default)]
    struct ProfileUrlDto {
        profile: ProfileDto,
        password: String,
        ssh_secret: String,
        notes: String,
        error: String,
    }
    struct ProfileChoiceDto {
        code: String,
        label: String,
    }
    #[derive(Default)]
    struct ProfileTagOptionsDto {
        environments: Vec<ProfileChoiceDto>,
        colors: Vec<ProfileChoiceDto>,
        safety_levels: Vec<ProfileChoiceDto>,
        safety_names: Vec<ProfileChoiceDto>,
        assistant_access: Vec<ProfileChoiceDto>,
        labelled_environment: String,
        session_safety: Vec<SessionSafetyDto>,
        max_environment_label_bytes: u32,
    }
    #[derive(Default)]
    struct StartScreenDto {
        message: String,
        action: String,
        status: String,
        new_query: bool,
    }
    struct SessionSafetyDto {
        code: String,
        unavailable: String,
        locks_session: bool,
    }
    #[derive(Default)]
    struct ProfileSecretDraftsDto {
        save_credentials: bool,
        database: String,
        database_modified: bool,
        ssh: String,
        ssh_modified: bool,
        tls: String,
        tls_modified: bool,
        ssh_private_key: String,
        ssh_private_key_modified: bool,
    }
    #[derive(Default)]
    struct ProfileHeldSecretsDto {
        held: bool,
        secrets: ProfileSecretDraftsDto,
    }
    #[derive(Default)]
    struct ProfileFieldErrorDto {
        field: String,
        message: String,
    }
    #[derive(Default)]
    struct SshHopCredentialDto {
        id: String,
        secret: String,
        action: String,
        has_secret: bool,
        private_key: String,
        private_key_action: String,
        has_private_key: bool,
    }
    #[derive(Default)]
    struct ProfileCredentialsDto {
        save_credentials: bool,
        ssh_hops: Vec<SshHopCredentialDto>,
        ssh_private_key: String,
        ssh_private_key_action: String,
        has_ssh_private_key: bool,
        database: String,
        ssh: String,
        tls: String,
        proxy: String,
        database_action: String,
        ssh_action: String,
        tls_action: String,
        proxy_action: String,
        has_database: bool,
        has_ssh: bool,
        has_tls: bool,
        has_proxy: bool,
    }
    #[derive(Default)]
    struct SqlTemplateResultDto {
        valid: bool,
        sql: String,
        error: String,
    }
    struct SqlCompletionDto {
        label: String,
        insert_text: String,
        kind: String,
    }
    #[derive(Default)]
    struct CompletionLimitsDto {
        max_metadata_entries: u64,
        max_metadata_bytes: u64,
        max_metadata_visits: u64,
    }
    #[derive(Default)]
    struct CompletionReplyDto {
        valid: bool,
        partial: bool,
        start: u64,
        end: u64,
        items: Vec<SqlCompletionDto>,
        loads: Vec<String>,
    }
    struct SqlParameterKindDto {
        code: String,
        label: String,
        takes_value: bool,
    }
    struct SqlParameterDto {
        name: String,
        kind: String,
        text: String,
    }
    #[derive(Default)]
    struct SqlParameterResultDto {
        sql: String,
        parameter: String,
        error: String,
    }
    struct CompletionRelationDto {
        item: u64,
        id: String,
        loaded: bool,
        keys: Vec<String>,
    }
    struct CompletionContainerDto {
        id: String,
        name: String,
        group: String,
        loaded: bool,
    }
    #[derive(Default)]
    struct CompletionStructureDto {
        relations: Vec<CompletionRelationDto>,
        containers: Vec<CompletionContainerDto>,
        driver: String,
        sql_mode: String,
    }
    struct TextRangeDto {
        start: u64,
        end: u64,
    }
    #[derive(Default)]
    struct TextMatchDto {
        valid: bool,
        found: bool,
        wrapped: bool,
        start: u64,
        end: u64,
        error: String,
        error_field: TextSearchField,
    }
    #[derive(Default)]
    struct TextReplacementDto {
        valid: bool,
        text: String,
        error: String,
        error_field: TextSearchField,
        count: u64,
    }
    #[derive(Default)]
    struct ObjectKindTraitsDto {
        opens_object_tab: bool,
        ddl: bool,
        relation: bool,
        container: bool,
        pinnable: bool,
        navigation_anchor: bool,
        search_descends: bool,
        completion_candidate: bool,
        has_detail_pane: bool,
        detail_pane: u8,
        connection: bool,
        column: bool,
        diagram: bool,
        has_initial_pane: bool,
        initial_pane: u8,
        repeats_across_parents: bool,
        object_actions: bool,
        schema_diagram: bool,
        group: bool,
        foreign_key: bool,
    }
    #[derive(Default)]
    struct DriverWorkflowDto {
        inspect_after_result: bool,
        sql_mode_before_execution: bool,
        columns_label: String,
        has_keys: bool,
        has_diagram: bool,
    }
    #[derive(Debug)]
    struct DriverEntryDto {
        id: String,
        label: String,
        group: String,
        initial: bool,
    }
    #[derive(Debug)]
    enum QuickSearchDestinationKind {
        OpenTab,
        Command,
        Object,
    }
    struct QuickSearchDestinationDto {
        kind: QuickSearchDestinationKind,
        group: String,
        title: String,
        context: String,
        id: String,
    }
    #[derive(Default)]
    struct QuickSearchPlanDto {
        destinations: Vec<u32>,
        editor_rows: u32,
        history_rows: u32,
        more: bool,
    }
    #[derive(Default)]
    struct QuickSearchLimitsDto {
        editor_rows: u32,
        recent_objects: u32,
        history_rows: u32,
        query_characters: u32,
    }
    struct QuickSearchStatusDto {
        editor_incomplete: bool,
        history_incomplete: bool,
        history_clearing: bool,
        history_empty: bool,
        no_results: bool,
        filtered: bool,
        recording_off: bool,
        policy_error: String,
        object_status: String,
        recent_status: String,
        more: bool,
    }
    struct ProfileTlsModeDto {
        code: String,
        label: String,
        badge: String,
        help: String,
        checks_certificate: bool,
        checks_host: bool,
    }
    #[derive(Default)]
    struct DriverEngineDto {
        required: bool,
        busy: bool,
        failed: bool,
        percent: u8,
        text: String,
        action: String,
    }
    #[derive(Default)]
    struct ProfileDriverFormDto {
        server: bool,
        file_example: String,
        user_optional: bool,
        database_required: bool,
        database_label: String,
        user_label: String,
        password_label: String,
        database_help: String,
        connect_by: Vec<ProfileChoiceDto>,
        certificate_files: bool,
        tls_modes: Vec<ProfileTlsModeDto>,
        tls_note: String,
    }
    #[derive(Debug)]
    enum RowStatusCauseDto {
        Connecting,
        ChildrenLoading,
        ChildrenFailed,
        ConnectionFailed,
        ConnectionUnavailable,
        ConnectionDeselected,
        RevealFailed,
        ObjectUnavailable,
        Connected,
        Hidden,
        Disconnected,
        ChildrenCached,
        ChildrenCachedFailed,
    }
    #[derive(Debug, Default)]
    enum RowStatusKindDto {
        #[default]
        None,
        Loading,
        Failed,
        Unavailable,
    }
    #[derive(Debug, Default)]
    enum RowRetryDto {
        #[default]
        None,
        Refresh,
    }
    #[derive(Debug)]
    enum RecoveryHintDto {
        Retry,
        RetryQuery,
        RefineOrRetry,
        Refresh,
        ActivatePin,
        RetryFromNavigator,
        RetryFromHistory,
        OpenPreferences,
        RetryOrResetAppearance,
        RetryAppearanceBeforeSave,
        RestoreConnection,
        RefreshNavigator,
        CheckConnection,
        ReconnectAndRefresh,
        RetryRecovery,
        RetryConnection,
        InspectSshServer,
        UseApprovedKey,
        RetryApproval,
        ReconnectManually,
        ReconnectAndRefreshNavigator,
        CheckFile,
        CheckValue,
        CheckCredentials,
        CheckSsl,
        CheckNetwork,
        ChooseSupported,
        ReduceWork,
        CorrectQuery,
        CheckDataFirst,
        CheckProfile,
        CorrectChanges,
        CorrectImport,
        CorrectSqlFile,
        ReconnectThenRetry,
        ReportFault,
    }
    #[derive(Default)]
    struct RowStatusDto {
        kind: RowStatusKindDto,
        retry: RowRetryDto,
        message: String,
    }
    #[derive(Debug, Default)]
    enum ToneDto {
        Neutral,
        Success,
        #[default]
        Error,
        Warning,
    }
    #[derive(Debug, Default)]
    enum BodyDto {
        Content,
        Empty,
        NoMatch,
        FailedPlaceholder,
        #[default]
        None,
    }
    #[derive(Debug, Default)]
    enum PaneDto {
        Grid,
        Messages,
        #[default]
        Unchanged,
    }
    #[derive(Default)]
    struct PresentationDto {
        tone: ToneDto,
        busy: bool,
        body: BodyDto,
        pane: PaneDto,
        retry: RowRetryDto,
        message: String,
        has_toast: bool,
        toast_title: String,
        toast: String,
        toast_variant: ToastVariantDto,
    }
    #[derive(Debug, Default)]
    enum ToastVariantDto {
        #[default]
        Error,
        Success,
        Warning,
    }
    #[derive(Debug)]
    enum QueryStateDto {
        Idle,
        Connecting,
        Queued,
        Running,
        Cancelling,
        CompletedRows,
        CompletedEmpty,
        Failed,
        Cancelled,
        Disconnected,
    }
    #[derive(Debug)]
    enum QueryEventDto {
        Connect,
        SessionReady,
        ConnectFailed,
        Submit,
        Start,
        Fetch,
        Cancel,
        TimedOut,
        FinishRows,
        FinishEmpty,
        Fail,
        CancelSettled,
        Disconnect,
        Reset,
    }
    #[derive(Default)]
    struct QueryTransitionDto {
        allowed: bool,
        state: QueryStateDto,
        error: String,
    }
    #[derive(Debug)]
    enum PanelKindDto {
        SavedSql,
        History,
        Pins,
        Objects,
        ObjectDetails,
        Diagram,
        QuickSearch,
        Connections,
        Welcome,
        ObjectSelection,
        RelatedRows,
    }
    #[derive(Debug, Default)]
    enum PanelStateDto {
        Idle,
        Loading,
        Ready,
        Empty,
        NoMatch,
        #[default]
        Failed,
        Disconnected,
        Incomplete,
        Unsupported,
    }
    #[derive(Debug)]
    enum PanelEventDto {
        Load,
        LoadedRows,
        LoadedNone,
        LoadedPartial,
        LoadUnsupported,
        LoadFailed,
        FilterMatched,
        FilterMissed,
        Disconnect,
    }
    #[derive(Default)]
    struct PanelTransitionDto {
        allowed: bool,
        state: PanelStateDto,
        error: String,
    }
    #[derive(Debug)]
    enum PanelWorkDto {
        None,
        Loading,
        Clearing,
        Saving,
    }
    struct PanelFactsDto {
        failed: bool,
        work: PanelWorkDto,
        loaded: bool,
        has_rows: bool,
        filtered: bool,
        paged: bool,
        disconnected: bool,
    }
    #[derive(Default)]
    struct PanelObservationDto {
        state: PanelStateDto,
        presentation: PresentationDto,
    }
    #[derive(Debug, Default)]
    enum ExportStateDto {
        #[default]
        Idle,
        Submitting,
        Running,
        Cancelling,
        Succeeded,
        Cancelled,
        Failed,
    }
    #[derive(Debug)]
    enum ExportEventDto {
        Submit,
        Start,
        Cancel,
        Finish,
        Fail,
        CancelSettled,
        Reset,
    }
    #[derive(Debug, Default)]
    enum UpdaterStateDto {
        #[default]
        Idle,
        Checking,
        UpToDate,
        Available,
        Downloading,
        ReadyToInstall,
        Installing,
        Cancelling,
        Cancelled,
        Failed,
    }
    #[derive(Default)]
    struct ExportTransitionDto {
        allowed: bool,
        state: ExportStateDto,
        error: String,
    }
    #[derive(Debug, Default)]
    enum EditPhaseDto {
        #[default]
        Clean,
        Pending,
        Planning,
        Reviewing,
        Applying,
        Failed,
        Unknown,
    }
    #[derive(Debug, Default)]
    enum TransactionPhaseDto {
        #[default]
        Inactive,
        Active,
        Ending,
    }
    #[derive(Clone, Copy, Default)]
    struct GridEditStateDto {
        edits: EditPhaseDto,
        transaction: TransactionPhaseDto,
    }
    #[derive(Clone, Copy, Default)]
    struct AppliedChangesDto {
        shown: bool,
        connected: bool,
        busy: bool,
        staged: bool,
        transaction_active: bool,
    }
    #[derive(Default)]
    struct GridUndoRuleDto {
        offered: bool,
        refusal: String,
    }
    #[derive(Default)]
    struct AppliedReportDto {
        title: String,
        text: String,
    }
    #[derive(Debug)]
    enum GridEditNoteDto {
        PlanUnfinished,
        WorkspaceClosed,
        ReadOnly,
        NeedsConnection,
        ConnectedAgain,
        LockedCell,
    }
    #[derive(Debug)]
    enum ProfileOperationDto {
        Loading,
        Saving,
        Duplicating,
        Deleting,
        Connecting,
        Listed,
        Saved,
        Duplicated,
        Deleted,
        Connected,
        Failed,
        ConnectUnsubmitted,
        ConnectionClosed,
        ProfileMissing,
        ListRefreshFailed,
        FailedAfterClose,
    }
    #[derive(Debug)]
    enum SshTrustNoteDto {
        Inspecting,
        SettingsChanged,
        NoHostKeys,
        KeysInspected,
        ApprovalUnknown,
        ApprovalStale,
    }
    #[derive(Debug, Default)]
    enum GridEditEventDto {
        #[default]
        Edit,
        Plan,
        Planned,
        PlanFailed,
        Decline,
        Apply,
        Applied,
        ApplyFailed,
        ApplyUnknown,
        Discard,
        Undo,
        Begin,
        Commit,
        Rollback,
        Ended,
        EndFailed,
        Disconnect,
    }
    #[derive(Default)]
    struct GridEditTransitionDto {
        allowed: bool,
        state: GridEditStateDto,
        error: String,
    }
    #[derive(Debug, Default)]
    enum PinStateDto {
        #[default]
        Idle,
        Connecting,
        Locating,
        Shown,
        Failed,
    }
    #[derive(Debug)]
    enum PinEventDto {
        Open,
        NavigatorReady,
        Found,
        ObjectMissing,
        LookupFailed,
        ConnectionLost,
        Close,
    }
    #[derive(Default)]
    struct PinTransitionDto {
        allowed: bool,
        state: PinStateDto,
        error: String,
    }
    #[derive(Debug, Default)]
    enum PlanPhaseDto {
        #[default]
        Closed,
        Estimating,
        Estimated,
        Unplanned,
        Measuring,
        Stopping,
        Measured,
        Stopped,
        Failed,
        Lost,
    }
    #[derive(Debug)]
    enum PlanEventDto {
        Open,
        Planned,
        PlanFailed,
        Measure,
        Finish,
        Fail,
        Stop,
        Disconnect,
        Close,
    }
    #[derive(Default)]
    struct PlanTransitionDto {
        allowed: bool,
        state: PlanPhaseDto,
        error: String,
    }
    struct PlanMeasureDto {
        statement: String,
        driver: String,
        sql_mode: String,
        safety: String,
    }
    #[derive(Debug, Default)]
    enum ProfileFormStateDto {
        #[default]
        Ready,
        Loading,
        Changing,
        ChangingToConnect,
        LoadingToConnect,
        Testing,
        Connecting,
    }
    #[derive(Debug)]
    enum ProfileFormEventDto {
        Load,
        Change,
        ChangeToConnect,
        Test,
        Connect,
        Stored,
        Listed,
        Finished,
        Failed,
        Close,
    }
    #[derive(Default)]
    struct ProfileFormTransitionDto {
        allowed: bool,
        state: ProfileFormStateDto,
        error: String,
    }
    #[derive(Debug, Default)]
    enum ProfileTestStateDto {
        #[default]
        Idle,
        Testing,
        Succeeded,
        Failed,
        AwaitingTrust,
        Trusting,
        Trusted,
    }
    #[derive(Debug)]
    enum ProfileTestEventDto {
        Test,
        Passed,
        TestFailed,
        HostKeyUnknown,
        Approve,
        Approved,
        ApprovalFailed,
        Reject,
        Edit,
    }
    #[derive(Default)]
    struct ProfileTestTransitionDto {
        allowed: bool,
        state: ProfileTestStateDto,
        error: String,
    }
    #[derive(Default)]
    struct TransactionGuardDto {
        apply_edits: String,
    }
    #[derive(Default)]
    struct NavigatorSearchNodeDto {
        kind: String,
        name: String,
        qualified_name: String,
        error: String,
        loading: bool,
        has_more: bool,
        resumed: bool,
    }
    #[derive(Debug)]
    enum NavigatorStepDto {
        LimitReached,
        Skip,
        Children,
        Load,
    }
    #[derive(Default)]
    struct NavigatorVisitDto {
        matches: bool,
        step: NavigatorStepDto,
    }
    #[derive(Default)]
    struct NavigatorSearchSummaryDto {
        message: String,
        incomplete: bool,
        searching: bool,
    }
    struct NavigatorPageDto {
        offset: u64,
        has_more: bool,
        next_offset: u64,
        objects: u64,
        loaded: u64,
    }
    struct RepeatedObjectDto {
        kind: String,
        other_kind: String,
        same_parent: bool,
        has_children: bool,
    }
    struct ObjectIdentityDto {
        id: String,
        kind: String,
        qualified_name: String,
        relation_subtype: String,
    }
    struct ObjectLookupParentDto {
        id: String,
        error: String,
        visible: bool,
        not_loaded: bool,
        has_more: bool,
        complete: bool,
    }
    #[derive(Debug)]
    enum ObjectLookupStepKind {
        Retry,
        Descend,
        Refresh,
        Fetch,
        NextPage,
        Wait,
        Found,
        Unavailable,
    }
    #[derive(Default)]
    struct ObjectLookupStepDto {
        kind: ObjectLookupStepKind,
        message: String,
    }
    #[derive(Debug)]
    enum ObjectDataTimeMode {
        Current,
        AsOf,
        All,
    }
    #[derive(Debug)]
    enum GridCellKind {
        Value,
        Binary,
        Deferred,
        FallbackText,
        Unavailable,
    }
    struct GridCellKindPolicyDto {
        kind: GridCellKind,
        inline_editable: bool,
        blocks_row_delete: bool,
        blocks_row_duplicate: bool,
        duplicate_requires_load: bool,
    }
    #[derive(Debug)]
    enum TextSearchField {
        General,
        Needle,
        Replacement,
    }
    #[derive(Default)]
    struct TextLimitsDto {
        max_document_bytes: u64,
        max_search_pattern_bytes: u64,
    }
    #[derive(Default)]
    struct ShortcutOverrideDto {
        command: String,
        sequence: String,
    }
    struct ShortcutDefaultDto {
        command: String,
        sequence: String,
        group: u8,
    }
    #[derive(Default)]
    struct QueryPreferencesDto {
        version: u32,
        page_size: u32,
        timeout_seconds: u32,
        connection_timeout_seconds: u32,
        show_system_schemas: bool,
        stop_on_first_error: bool,
    }
    #[derive(Default)]
    struct AppearanceLayoutDto {
        version: u32,
        theme: String,
        navigator_width: u32,
        editor_results_split: u16,
        history_height: u32,
        navigator_visible: bool,
        history_visible: bool,
        sidebar_tab: u8,
        result_column_names: Vec<String>,
        result_column_widths: Vec<u32>,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        maximized: bool,
        has_screen_name: bool,
        screen_name: String,
    }
    #[derive(Default)]
    struct QueryPreferenceLimitsDto {
        version: u32,
        min_page_size: u32,
        max_page_size: u32,
        default_page_size: u32,
        max_timeout_seconds: u32,
        default_connection_timeout_seconds: u32,
        min_connection_timeout_seconds: u32,
        max_connection_timeout_seconds: u32,
        min_history_days: u32,
        min_history_records: u32,
        default_stop_on_first_error: bool,
    }
    enum RunAllEventDto {
        MoreRows,
        NextResult,
        Succeeded,
        Failed,
        StopRequested,
        Interrupted,
    }
    enum RunAllEffectDto {
        None,
        Submit,
        ReadRest,
        OpenNextResult,
        End,
        EndEarly,
        Refused,
    }
    struct RunAllStatementDto {
        sql: String,
        label: String,
    }
    struct RunAllStepDto {
        effect: RunAllEffectDto,
        sql: String,
        label: String,
        message: String,
    }
    #[derive(Default)]
    struct EditorPreferencesDto {
        version: u32,
        font_family: String,
        font_size: u16,
        shortcuts: Vec<ShortcutOverrideDto>,
        format_indent: u8,
        format_uppercase_keywords: bool,
    }
    #[derive(Default)]
    struct EditorPreferenceLimitsDto {
        version: u32,
        default_font_size: u16,
        min_font_size: u16,
        max_font_size: u16,
        default_format_indent: u8,
        min_format_indent: u8,
        max_format_indent: u8,
    }
    #[derive(Default)]
    struct RowLimitDto {
        sql: String,
        applied: bool,
        limit: u32,
    }
    #[derive(Default)]
    struct SqlFormatRequestDto {
        sql: String,
        cursor: u64,
        selection_start: u64,
        selection_end: u64,
        driver: String,
        sql_mode: String,
        indent: u8,
        uppercase_keywords: bool,
        minify: bool,
    }
    #[derive(Default)]
    struct SqlTextEditDto {
        valid: bool,
        start: u64,
        end: u64,
        text: String,
        error: String,
    }
    #[derive(Default)]
    struct EditorDocumentDto {
        id: String,
        title: String,
        sql: String,
        sql_stored: bool,
        has_profile: bool,
        profile_id: String,
        has_file: bool,
        file_path: String,
        cursor_offset: u64,
        selection_anchor: u64,
        modified: bool,
    }
    #[derive(Default)]
    struct WorkspaceTabDto {
        is_object: bool,
        document: EditorDocumentDto,
        profile_id: String,
        object_type: String,
        object_id: String,
        label: String,
        pane: u32,
    }
    #[derive(Default)]
    struct HistoryEntryDto {
        id: String,
        has_profile: bool,
        profile_id: String,
        profile_name: String,
        sql: String,
        timestamp: i64,
        duration_ms: u64,
        status: String,
        has_row_count: bool,
        row_count: u64,
        assistant: bool,
    }
    #[derive(Default)]
    struct AssistantQuestionDto {
        question: u64,
        title: String,
        reason: String,
        sql: String,
    }
    #[derive(Default)]
    struct AssistantSetupDto {
        claude_code: String,
        configuration: String,
    }
    #[derive(Default)]
    struct HistoryPolicyDto {
        enabled: bool,
        max_age_days: u32,
        max_records: u32,
    }
    #[derive(Default)]
    struct SshHostKeyCandidateDto {
        target_kind: String,
        target_id: String,
        target_index: u32,
        original_host: String,
        hostname: String,
        port: u16,
        host_key_alias: String,
        key_type: String,
        public_key: String,
        sha256: String,
        opaque_json: String,
    }
    #[derive(Default)]
    struct ObjectDisplayDto {
        has_schema: bool,
        schema: String,
        name: String,
    }
    enum GraphAvailabilityDto {
        Available,
        Unsupported,
        Unavailable,
    }
    #[derive(Default)]
    struct GraphColumnDto {
        name: String,
        database_type: String,
        primary_key: bool,
        foreign_key: bool,
    }
    #[derive(Default)]
    struct GraphTableDto {
        id: String,
        qualified_name: String,
        columns: Vec<GraphColumnDto>,
        column: u32,
        row: u32,
        group: i64,
    }
    #[derive(Default)]
    struct GraphEdgeDto {
        id: String,
        source_id: String,
        target_id: String,
        source_columns: Vec<String>,
        target_columns: Vec<String>,
    }
    #[derive(Default)]
    struct GraphFactsDto {
        label: String,
        whole_schema: bool,
        has_selected_table: bool,
        availability: GraphAvailabilityDto,
        reason: String,
        warnings: Vec<String>,
        tables: u64,
        foreign_keys: u64,
    }
    #[derive(Default)]
    struct GraphReportDto {
        drawn: bool,
        event: PanelEventDto,
        message: String,
    }
    #[derive(Default)]
    struct SqlFileReportDto {
        failed: bool,
        message: String,
    }
    #[derive(Default)]
    struct ObjectActionGateDto {
        another_action_active: bool,
        connection_available: bool,
        object_current: bool,
        database_work_active: bool,
        inspection_active: bool,
        object_data_active: bool,
    }
    #[derive(Default)]
    struct ObjectActionRefusalDto {
        message: String,
        failed: bool,
    }
    #[derive(Default)]
    struct GridRowDuplicateDto {
        can_insert: bool,
        rows: u64,
        has_partial_value: bool,
        has_unloaded_value: bool,
        needed_bytes: u64,
        free_bytes: u64,
    }
    #[derive(Debug)]
    enum GridEditRefusalDto {
        CellClosed,
        ResultChanged,
        ValueTooLarge,
        ValuesTooLarge,
        OutOfMemory,
    }
    #[derive(Debug)]
    enum EditorLineDto {
        Stop,
        Skip,
        Read,
    }
    #[derive(Debug)]
    enum QuickHistoryStepKind {
        Stopped,
        Continue,
        Finished,
    }
    #[derive(Default)]
    struct QuickHistoryStepDto {
        kind: QuickHistoryStepKind,
        rows: u32,
        incomplete: bool,
        message: String,
    }
    #[derive(Default)]
    struct PinObjectChangeDto {
        profile_id: String,
        object_id: String,
        kind: String,
        qualified_name: String,
        dropped: bool,
        new_object_id: String,
        new_qualified_name: String,
        new_name: String,
    }
    #[derive(Debug)]
    enum AppearanceEventDto {
        Load,
        Reset,
        LayoutChanged,
        SaveLayout,
        CancelPreview,
        ApplyPreview,
        PreviewReset,
        ResetLayout,
        Flush,
        Close,
    }
    #[derive(Debug)]
    enum AppearanceRequestDto {
        None,
        Load,
        Save,
        Reset,
        AutomaticSave,
    }
    #[derive(Debug)]
    enum AppearanceRestoreDto {
        Nothing,
        Theme,
        ThemeAndLayout,
    }
    #[derive(Debug)]
    enum AppearanceTimerDto {
        Keep,
        Start,
        Stop,
    }
    #[derive(Debug)]
    enum AppearanceFlushDto {
        Waiting,
        Ready,
        Failed,
    }
    #[derive(Default)]
    struct AppearanceStepDto {
        accepted: bool,
        adopt_reply: bool,
        adopt_defaults: bool,
        restore: AppearanceRestoreDto,
        warning_changed: bool,
        warning: String,
        ready_changed: bool,
        ready: bool,
        choices_loaded: bool,
        save_finished: bool,
        saved: bool,
        save_message: String,
        timer: AppearanceTimerDto,
        submit: AppearanceRequestDto,
        flush: AppearanceFlushDto,
        flush_error: String,
    }
    #[derive(Default)]
    struct AppearanceStatusDto {
        loaded: bool,
        can_save: bool,
        saves_defaults: bool,
        warning: String,
    }
    #[derive(Default)]
    struct RelatedTableDto {
        object: String,
        qualified_name: String,
        name: String,
        source_columns: Vec<String>,
        target_columns: Vec<String>,
    }
    #[derive(Default)]
    struct RelatedRowsDto {
        filter: String,
        summary: String,
        gap: String,
    }
    #[derive(Debug)]
    enum RelatedRowsEffectDto {
        None,
        Request,
        ShowTables,
        ShowRow,
        ShowFailure,
        Hide,
    }
    struct RelatedRowsStepDto {
        effect: RelatedRowsEffectDto,
        token: u64,
        error: String,
    }
    struct ObjectGraphDto {
        availability: GraphAvailabilityDto,
        reason: String,
        warnings: Vec<String>,
        tables: Vec<GraphTableDto>,
        edges: Vec<GraphEdgeDto>,
        related: Vec<RelatedTableDto>,
        related_state: PanelStateDto,
        related_detail: String,
    }
    #[derive(Default)]
    struct BridgeEvent {
        host_key_candidates: Vec<SshHostKeyCandidateDto>,
        host_key_approval: String,
        sql_mode: String,
        has_sql_mode: bool,
        has_more_results: bool,
        has_more_metadata: bool,
        metadata_cached: bool,
        metadata_offset: u64,
        next_metadata_offset: u64,
        has_lease: bool,
        lease_id: u64,
        reserved_bytes: u64,
        request_token: u64,
        retryable: bool,
        profile_id: String,
        profiles: Vec<ProfileDto>,
        profile_folders: Vec<ProfileFolderDto>,
        imported_profiles: Vec<String>,
        imported_folders: Vec<String>,
        documents: Vec<EditorDocumentDto>,
        workspace_tabs: Vec<WorkspaceTabDto>,
        active_tab: u32,
        history: Vec<HistoryEntryDto>,
        history_incomplete: bool,
        history_next_offset: u64,
        history_policy: HistoryPolicyDto,
        editor_preferences: EditorPreferencesDto,
        query_preferences: QueryPreferencesDto,
        assistant_enabled: bool,
        assistant_question: AssistantQuestionDto,
        result_columns_context: String,
        hidden_columns: Vec<String>,
        databases: Vec<CodeLabelDto>,
        current_database: String,
        has_appearance: bool,
        appearance_layout: AppearanceLayoutDto,
        history_recorded: bool,
        object: String,
        ddl: String,
        graph: ObjectGraphDto,
        value_handle: u64,
        query_id: u64,
        exported_rows: u64,
        exported_bytes: u64,
        exported_tables: u64,
        export_table_total: u64,
        result_view_rows: u64,
        result_view_scanned_rows: u64,
        result_view_buffered_rows: u64,
        chunk_offset: u64,
        total_bytes: u64,
        total_rows: u64,
        chunk_kind: String,
        chunk_bytes: Vec<u8>,
        kind: String,
        id: u64,
        query_state: QueryStateDto,
        error: String,
        error_kind: String,
        vendor_code: String,
        columns: Vec<ColumnDto>,
        cells: Vec<CellDto>,
        row_count: u32,
        column_count: u32,
        page_index: u64,
        first_row: u64,
        has_more: bool,
        has_duration: bool,
        duration_ms: u64,
        has_transaction_state: bool,
        transaction_active: bool,
        has_affected_rows: bool,
        affected_rows: u64,
        warnings: Vec<String>,
        parent: String,
        objects: Vec<MetadataDto>,
        edit_affected_rows: Vec<u64>,
        edit_outcome: GridEditEventDto,
        edit_target: EditTargetDto,
        plan: Vec<PlanNodeDto>,
        plan_summary: String,
        result_cell_metadata: Vec<ResultCellMetadataDto>,
        capabilities: u64,
        search: DataSearchUpdateDto,
    }
    #[derive(Default)]
    struct DataSearchModeDto {
        code: String,
        label: String,
        uses_case: bool,
    }
    #[derive(Default)]
    struct DataSearchScopeDto {
        label: String,
        schema: String,
        table: String,
    }
    #[derive(Default)]
    struct DataSearchRequestDto {
        text: String,
        mode: String,
        match_case: bool,
        scope: DataSearchScopeDto,
        include_views: bool,
        time_limit: String,
    }
    #[derive(Default)]
    struct DataSearchMatchDto {
        table: String,
        column: String,
        value: String,
        row: String,
        sql: String,
    }
    #[derive(Default)]
    struct DataSearchGapDto {
        table: String,
        reason: String,
    }
    #[derive(Default)]
    struct DataSearchUpdateDto {
        running: bool,
        tone: ToneDto,
        title: String,
        text: String,
        matches: Vec<DataSearchMatchDto>,
        gaps: Vec<DataSearchGapDto>,
    }
    #[derive(Default)]
    struct CacheUsageDto {
        hits: u64,
        misses: u64,
        resident_bytes: u64,
    }
    #[derive(Default)]
    struct MemoryUsageDto {
        used_bytes: u64,
        source_bytes: u64,
        peak_bytes: u64,
    }
    #[derive(Default)]
    struct ResultExportErrorsDto {
        found: bool,
        destination: String,
        format: String,
        dialect: String,
        table: String,
    }
    struct TableExportFormatDto {
        code: String,
        label: String,
        extension: String,
        csv_options: bool,
        sql_options: bool,
    }
    #[derive(Default)]
    struct TableExportObjectDto {
        object_id: String,
        qualified_name: String,
        kind: String,
        relation_subtype: String,
    }
    #[derive(Default)]
    struct TableExportRequestDto {
        driver: String,
        objects: Vec<TableExportObjectDto>,
        format: String,
        delimiter: String,
        quote: String,
        line_break: String,
        null_text: String,
        header: bool,
        structure: bool,
        drop: bool,
        data: bool,
        folder: bool,
        path: String,
        pattern: String,
    }
    #[derive(Debug)]
    enum RecoveryEventDto {
        Start,
        Restored,
        Change,
        SaveDue,
        FileFinished,
        Saved,
        Failed,
        Retry,
        StartEmpty,
        RequestClose,
        CancelClose,
        CloseWithoutRecovery,
    }
    #[derive(Debug)]
    enum RecoveryEffectDto {
        None,
        RequestRestore,
        ScheduleSave,
        SendSave,
        ReportUnrestored,
        Close,
    }
    struct RecoveryStepDto {
        allowed: bool,
        effect: RecoveryEffectDto,
        error: String,
    }
    struct RecoveryStatusDto {
        restored: bool,
        editable: bool,
        closing: bool,
        can_close: bool,
    }
    enum RowPanelEventDto {
        OpenWithRow,
        OpenWithoutRow,
        Close,
        RowChosen,
        RowLost,
        EditStarted,
        EditEnded,
    }
    #[derive(Debug)]
    enum RowPanelEffectDto {
        None,
        ShowRow,
        ShowEmpty,
        Hide,
        SaveDraftThenShowRow,
        SaveDraftThenHide,
        DropDraftThenShowEmpty,
    }
    struct RowPanelStepDto {
        allowed: bool,
        effect: RowPanelEffectDto,
        error: String,
    }
    enum GridHistoryActionDto {
        EditCell,
        SetNull,
        Paste,
        AddRow,
        DuplicateRow,
        DeleteRows,
        RestoreRows,
        Discard,
        ChangeStructure,
    }
    #[derive(Default)]
    struct GridHistoryRecordDto {
        id: u64,
        dropped: Vec<u64>,
    }
    #[derive(Default)]
    struct GridHistoryLabelsDto {
        undo: String,
        redo: String,
    }
    #[derive(Default)]
    struct GridPastePlanDto {
        error: String,
        rows: Vec<u32>,
        columns: Vec<u32>,
        texts: Vec<String>,
    }
    struct StructureFieldDto {
        key: String,
        label: String,
        input: String,
        names: String,
        required: bool,
        hint: String,
        choices: Vec<CodeLabelDto>,
    }
    #[derive(Debug, Default)]
    enum TableExportFieldDto {
        #[default]
        None,
        Tables,
        Options,
        Destination,
    }
    #[derive(Default)]
    struct BackupProblemDto {
        file: String,
        tool_folder: String,
    }
    #[derive(Default)]
    struct TableExportErrorDto {
        field: TableExportFieldDto,
        message: String,
    }
    #[derive(Debug)]
    enum StructurePaneDto {
        Columns,
        Indexes,
        Keys,
    }
    struct StructureChangeKindDto {
        code: String,
        label: String,
        pane: StructurePaneDto,
        unavailable: String,
        fields: Vec<StructureFieldDto>,
    }
    #[derive(Default)]
    struct StructureColumnDto {
        name: String,
        data_type: String,
        nullable: bool,
    }
    #[derive(Default)]
    struct StructureKeyDto {
        name: String,
        kind: String,
    }
    #[derive(Default)]
    struct StructureTableDto {
        driver: String,
        existing: bool,
        qualified_name: String,
        parent_kind: String,
        parent_qualified: String,
        table_name: String,
        columns: Vec<StructureColumnDto>,
        indexes: Vec<String>,
        keys: Vec<StructureKeyDto>,
    }
    #[derive(Default)]
    struct StructureChangeDto {
        kind: String,
        keys: Vec<String>,
        values: Vec<String>,
    }
    #[derive(Clone, Default)]
    struct DatabaseActionDto {
        driver: String,
        kind: String,
        current: String,
        name: String,
        new_name: String,
        encoding: String,
        collation: String,
        confirmation: String,
    }
    #[derive(Debug, Default)]
    enum DatabaseActionFieldDto {
        #[default]
        Action,
        Name,
        NewName,
        Encoding,
        Collation,
        Confirmation,
    }
    #[derive(Default)]
    struct DatabaseActionPlanDto {
        sql: String,
        warning: String,
        done_title: String,
        done_message: String,
        error: String,
        field: DatabaseActionFieldDto,
        missing: bool,
    }
    struct DatabaseActionKindDto {
        code: String,
        label: String,
        existing: bool,
        new_name: bool,
        encoding: bool,
        collation: bool,
        confirmation: bool,
    }
    struct JsonPreviewNodeDto {
        parent: i64,
        key: String,
        value: String,
        kind: String,
    }
    #[derive(Default)]
    struct ValuePreviewDto {
        kind: String,
        summary: String,
        pretty: String,
        minified: String,
        nodes: Vec<JsonPreviewNodeDto>,
        image_format: String,
        page_image: Vec<u8>,
        pdf_pages: usize,
    }
    #[derive(Default)]
    struct PdfPageDto {
        png: Vec<u8>,
        error: String,
    }
    #[derive(Default)]
    struct SqlPlanDto {
        sql: String,
        error: String,
    }
    struct TriggerScriptKindDto {
        code: String,
        label: String,
        needs_trigger: bool,
    }
    struct TriggerScriptDto {
        driver: String,
        kind: String,
        table_id: String,
        table_name: String,
        trigger: String,
        definition: String,
    }
    #[derive(Default)]
    struct StructurePlanDto {
        valid: bool,
        error: String,
        summaries: Vec<String>,
        statements: Vec<String>,
        note: String,
        deletes_data: bool,
    }
    #[derive(Debug)]
    enum StructureGridRowDto {
        Column,
        Added,
        New,
    }
    #[derive(Debug)]
    enum StructureGridStateDto {
        Unchanged,
        Changed,
        Added,
        Dropped,
    }
    #[derive(Debug)]
    enum StructureGridActionDto {
        Set,
        Drop,
        Revert,
    }
    struct StructureGridFieldDto {
        code: String,
        property: String,
        input: String,
        choices: Vec<CodeLabelDto>,
    }
    struct StructureGridCellDto {
        has_pending: bool,
        pending: String,
        has_value: bool,
        value: String,
        unavailable: String,
    }
    struct StructureGridLineDto {
        row: StructureGridRowDto,
        column: String,
        change: usize,
        state: StructureGridStateDto,
        cells: Vec<StructureGridCellDto>,
        drop_unavailable: String,
    }
    #[derive(Default)]
    struct StructureGridDto {
        error: String,
        fields: Vec<StructureGridFieldDto>,
        lines: Vec<StructureGridLineDto>,
    }
    struct StructureGridEditDto {
        action: StructureGridActionDto,
        row: StructureGridRowDto,
        column: String,
        change: usize,
        field: String,
        value: String,
    }
    #[derive(Default)]
    struct StructureGridEditResultDto {
        error: String,
        changes: Vec<StructureChangeDto>,
    }
    #[derive(Default)]
    struct TableImportMappingDto {
        target: String,
        source: i32,
    }
    #[derive(Default)]
    struct TableImportRequestDto {
        driver: String,
        path: String,
        format: String,
        delimiter: String,
        quote: String,
        header: bool,
        null_text: String,
        encoding: String,
        existing: bool,
        object_id: String,
        parent_kind: String,
        parent_qualified: String,
        table_name: String,
        mapping: Vec<TableImportMappingDto>,
        conflict: String,
    }
    #[derive(Default)]
    struct TableImportReviewDto {
        valid: bool,
        error: String,
        sql: String,
    }
    #[derive(Default)]
    struct TableImportPreviewDto {
        valid: bool,
        error: String,
        columns: Vec<String>,
        row_count: u32,
        cells: Vec<String>,
        nulls: Vec<bool>,
    }
    struct PlannedStatementDto {
        start: u64,
        end: u64,
        label: String,
    }
    #[derive(Default)]
    struct StatementPlanDto {
        valid: bool,
        error: String,
        statements: Vec<PlannedStatementDto>,
    }
    #[derive(Default)]
    struct SqlRange {
        valid: bool,
        start: u64,
        end: u64,
        confirmation_required: bool,
        reads_only: bool,
        unknown_word: String,
    }
    #[derive(Default)]
    struct SqlGateDto {
        decision: String,
        title: String,
        message: String,
        accept: String,
    }
    #[derive(Default)]
    struct DataFileDto {
        profile: ProfileDto,
        object: String,
        label: String,
        error: String,
    }
    #[derive(Default)]
    struct ProfileDatabaseDto {
        valid: bool,
        profile: ProfileDto,
        error: String,
    }
    #[derive(Default)]
    struct ObjectActionRequestDto {
        action: String,
        driver: String,
        kind: String,
        object_id: String,
        qualified_name: String,
        new_name: String,
        relation_subtype: String,
        cascade: bool,
        restart_identity: bool,
        with_data: bool,
    }
    #[derive(Default)]
    struct ObjectActionStatementDto {
        valid: bool,
        sql: String,
        statements: Vec<String>,
        error: String,
        new_object_id: String,
        new_qualified_name: String,
    }
    #[derive(Default)]
    struct TruncateTraitsDto {
        cascade: bool,
        restart_identity: bool,
    }
    #[derive(Default)]
    struct ObjectScriptDto {
        valid: bool,
        from_ddl: bool,
        sql: String,
        error: String,
    }
    #[derive(Default)]
    struct DocumentPathStatusDto {
        exists: bool,
        error: String,
    }
    #[derive(Default)]
    struct DocumentIoResultDto {
        bytes: Vec<u8>,
        error: String,
    }
    #[derive(Default)]
    struct DeferredAssemblyDto {
        complete: bool,
        received_bytes: u64,
        kind: String,
        text: String,
        bytes: Vec<u8>,
        database_type: String,
        error: String,
    }
    #[derive(Default)]
    struct PinRecordDto {
        profile_id: String,
        profile_name: String,
        object_id: String,
        name: String,
        qualified_name: String,
        kind: String,
        parent_object_id: String,
        relation_subtype: String,
        ancestry_ids: Vec<String>,
        ancestry_names: Vec<String>,
        unavailable: bool,
    }
    #[derive(Default)]
    struct PinLoadDto {
        pins: Vec<PinRecordDto>,
        error: String,
    }
    #[derive(Default)]
    struct ValuePreviewRowsDto {
        end: u32,
        boundaries: Vec<u32>,
    }
    #[derive(Default)]
    struct HistoryPreviewDto {
        text: String,
        truncated: bool,
    }
    enum ObjectTabPlace {
        Here,
        OtherDatabase,
        OtherConnection,
    }
    #[derive(Default)]
    struct ObjectTabContextDto {
        session: bool,
        connection: u64,
        profile_id: String,
        database: String,
    }
    #[derive(Default)]
    struct PinChangeDto {
        changed: bool,
        pins: Vec<PinRecordDto>,
    }
    #[derive(Default)]
    struct PinSaveDto {
        success: bool,
        error: String,
    }
    #[derive(Default)]
    struct UpdateRecordDto {
        version: String,
        url: String,
        size: u64,
        sha256: Vec<u8>,
        notes: String,
    }
    #[derive(Default)]
    struct UpdateCheckDto {
        found: bool,
        record: UpdateRecordDto,
        error: String,
    }
    #[derive(Default)]
    struct UpdateDownloadDto {
        success: bool,
        cancelled: bool,
        staging_unavailable: bool,
        error: String,
    }
    #[derive(Default)]
    struct UpdateProgressDto {
        known: bool,
        permille: u32,
        verifying: bool,
    }
    #[derive(Debug)]
    enum UpdateFlowEventDto {
        Check,
        NothingFound,
        Found,
        CheckFailed,
        Declined,
        Cancel,
        Discarded,
        AskToInstall,
        Install,
        InstallFailed,
        PackageRejected,
    }
    #[derive(Debug)]
    enum UpdateDownloadEndDto {
        Ready,
        Cancelled,
        DiscardStaged,
        Failed,
    }
    #[derive(Default)]
    struct UpdateFlowStepDto {
        allowed: bool,
        state: UpdaterStateDto,
        staged: bool,
        error: String,
    }
    #[derive(Default)]
    struct UpdateConsentRestoreDto {
        restore: bool,
        value: bool,
    }
    #[derive(Default)]
    struct ValueRequestDto {
        valid: bool,
        offset: u64,
        max_bytes: u32,
    }
    #[derive(Default)]
    struct ValueWindowViewDto {
        offset: u64,
        total: u64,
        loading: bool,
        has_previous: bool,
        has_next: bool,
        range: String,
    }
    #[derive(Default)]
    struct ValueChunkStepDto {
        next: ValueRequestDto,
        error: String,
    }
    #[derive(Default)]
    struct ValueCollectionStepDto {
        complete: bool,
        offset: u64,
        error: String,
    }
    #[derive(Default)]
    struct UpdateInstallDto {
        success: bool,
        pid: u32,
        invalid_package: bool,
        error: String,
    }
    #[derive(Default)]
    struct UpdateHelperDto {
        success: bool,
        error: String,
        manual_url: String,
    }
    #[derive(Default)]
    struct UpdateConsentDto {
        has_value: bool,
        value: bool,
        error: String,
    }
    struct SavedSqlEntryDto {
        path: String,
        relative_path: String,
        folder: bool,
        keyword: String,
    }
    #[derive(Default)]
    struct SavedSqlListingDto {
        entries: Vec<SavedSqlEntryDto>,
        snippets: Vec<SqlCompletionDto>,
        errors: Vec<String>,
        has_more: bool,
        limit: u32,
        error: String,
    }
    #[derive(Default)]
    struct SavedSqlPathDto {
        path: String,
        error: String,
    }
    #[derive(Default)]
    struct SavedSqlMoveDto {
        path: String,
        open_paths: Vec<String>,
        error: String,
    }
    #[derive(Default)]
    struct DataDirectoryDto {
        path: String,
        overridden: bool,
        error: String,
    }
    extern "Rust" {
        fn update_consent_load(directory: &str) -> UpdateConsentDto;
        fn update_check_interval_seconds() -> u64;
        fn update_progress_poll_milliseconds() -> u32;
        fn update_startup_check_delay_milliseconds() -> u32;
        fn update_consent_load_native(directory: &str) -> UpdateConsentDto;
        fn update_consent_load_legacy_ini(directory: &str, paths: Vec<String>) -> UpdateConsentDto;
        fn update_consent_migrate(
            directory: &str,
            has_legacy: bool,
            legacy_value: bool,
        ) -> UpdateConsentDto;
        fn update_consent_save(directory: &str, value: bool) -> String;
        type RustUpdateSession;
        fn update_session_new(
            feed_base: &str,
            public_key: &[u8],
            platform: &str,
            arch: &str,
            repository: &str,
        ) -> Box<RustUpdateSession>;
        fn update_session_new_failure_fixture(feed_url: &str) -> Box<RustUpdateSession>;
        fn update_session_begin_check(session: &RustUpdateSession);
        fn update_session_check(
            session: &RustUpdateSession,
            current_version: &str,
        ) -> UpdateCheckDto;
        fn update_session_cancel(session: &RustUpdateSession);
        fn update_session_discard_staged(session: &RustUpdateSession);
        fn update_session_progress(session: &RustUpdateSession) -> UpdateProgressDto;
        fn update_take_windows_failure_marker() -> bool;
        fn update_session_download(
            session: &RustUpdateSession,
            appimage: &str,
            invoked: &str,
        ) -> UpdateDownloadDto;
        fn update_session_install(
            session: &RustUpdateSession,
            appimage: &str,
            invoked: &str,
            parent_pid: u32,
        ) -> UpdateInstallDto;
        fn update_run_linux_helper(
            arguments: Vec<String>,
            public_key: &[u8],
            current_version: &str,
            repository: &str,
            appimage: &str,
            invoked: &str,
        ) -> UpdateHelperDto;
        fn update_write_readiness(path: &str) -> bool;
        fn path_not_unicode_text() -> String;
        type RustUpdateFlow;
        type RustUpdateConsent;
        fn update_flow_new() -> Box<RustUpdateFlow>;
        fn update_flow_baseline(flow: &RustUpdateFlow, installed: &str) -> String;
        fn update_flow_offered_version(flow: &RustUpdateFlow) -> String;
        fn update_flow_step(
            flow: &mut RustUpdateFlow,
            event: UpdateFlowEventDto,
        ) -> UpdateFlowStepDto;
        fn update_flow_state(flow: &RustUpdateFlow) -> UpdateFlowStepDto;
        fn update_flow_download(flow: &mut RustUpdateFlow, version: &str) -> UpdateFlowStepDto;
        fn update_flow_downloaded(
            flow: &mut RustUpdateFlow,
            success: bool,
            cancelled: bool,
        ) -> UpdateDownloadEndDto;
        fn update_consent_state_new() -> Box<RustUpdateConsent>;
        fn update_consent_loaded(consent: &mut RustUpdateConsent, value: bool);
        fn update_consent_begin(consent: &mut RustUpdateConsent) -> u64;
        fn update_consent_saved(consent: &mut RustUpdateConsent, generation: u64, value: bool);
        fn update_consent_failed(
            consent: &RustUpdateConsent,
            generation: u64,
        ) -> UpdateConsentRestoreDto;
        fn history_statuses() -> Vec<CodeLabelDto>;
        type RustValueWindow;
        type RustValueCollection;
        fn value_window_new(total: u64) -> Box<RustValueWindow>;
        fn value_window_view(window: &RustValueWindow) -> ValueWindowViewDto;
        fn value_window_current(window: &mut RustValueWindow) -> ValueRequestDto;
        fn value_window_following(window: &mut RustValueWindow) -> ValueRequestDto;
        fn value_window_preceding(window: &mut RustValueWindow) -> ValueRequestDto;
        fn value_window_preceding_within(
            window: &mut RustValueWindow,
            value: &[u8],
            text: bool,
        ) -> ValueRequestDto;
        fn value_window_failed(window: &mut RustValueWindow);
        fn value_window_received(
            window: &mut RustValueWindow,
            offset: u64,
            total: u64,
            bytes: &[u8],
            text: bool,
        ) -> ValueChunkStepDto;
        fn value_window_show(window: &mut RustValueWindow, next: u64);
        fn value_collection_new() -> Box<RustValueCollection>;
        fn value_collection_received(
            collection: &mut RustValueCollection,
            offset: u64,
            length: u64,
            total: u64,
        ) -> ValueCollectionStepDto;
        fn pin_valid(pin: PinRecordDto) -> bool;
        fn pin_identity_key(pin: PinRecordDto) -> String;
        fn pin_toggle(
            pins: Vec<PinRecordDto>,
            candidate: PinRecordDto,
            unpin: bool,
        ) -> PinChangeDto;
        fn pin_remove(pins: Vec<PinRecordDto>, key: &str) -> PinChangeDto;
        fn pin_remove_profile(pins: Vec<PinRecordDto>, profile_id: &str) -> PinChangeDto;
        fn pin_load(path: &str, profile_storage: bool) -> PinLoadDto;
        fn pin_save(path: &str, profile_storage: bool, pins: Vec<PinRecordDto>) -> PinSaveDto;
        fn grid_editability_policy(request: GridEditRequestDto) -> GridEditabilityDto;
        fn grid_cell_kind_policies() -> Vec<GridCellKindPolicyDto>;
        fn grid_row_insert_error_policy(rows: u32) -> String;
        fn grid_row_duplicate_error_policy(facts: GridRowDuplicateDto) -> String;
        fn grid_edit_refusal_text(refusal: GridEditRefusalDto) -> String;
        fn grid_cell_locked_error(row: u64, column: &str) -> String;
        fn object_action_gate(gate: ObjectActionGateDto) -> ObjectActionRefusalDto;
        fn object_graph_report(facts: &GraphFactsDto) -> GraphReportDto;
        fn sql_file_report(event: &BridgeEvent) -> SqlFileReportDto;
        fn pin_mark_unavailable(pins: Vec<PinRecordDto>, key: &str) -> PinChangeDto;
        fn pin_follow_object(pins: Vec<PinRecordDto>, object: PinObjectChangeDto) -> PinChangeDto;
        type RustEditorScan;
        fn editor_scan_new() -> Box<RustEditorScan>;
        fn editor_scan_begin_pass(scan: &mut RustEditorScan);
        fn editor_scan_pass_has_room(scan: &RustEditorScan) -> bool;
        fn editor_scan_can_read(scan: &RustEditorScan) -> bool;
        fn editor_scan_row_room(scan: &RustEditorScan) -> u32;
        fn editor_scan_line(scan: &mut RustEditorScan, chars: u64) -> EditorLineDto;
        fn editor_scan_keep_rows(scan: &mut RustEditorScan, found: u32);
        fn editor_scan_finish(scan: &mut RustEditorScan, text_left: bool);
        fn editor_scan_incomplete(scan: &RustEditorScan) -> bool;
        fn quick_history_step(
            rows_found: u32,
            page_incomplete: bool,
            cursor: u64,
            next_cursor: u64,
        ) -> QuickHistoryStepDto;
        type RustAppearanceSession;
        fn appearance_session_new() -> Box<RustAppearanceSession>;
        fn appearance_session_status(session: &RustAppearanceSession) -> AppearanceStatusDto;
        fn appearance_session_step(
            session: &mut RustAppearanceSession,
            event: AppearanceEventDto,
        ) -> AppearanceStepDto;
        fn appearance_session_preview(
            session: &mut RustAppearanceSession,
            theme: &str,
        ) -> AppearanceStepDto;
        fn appearance_session_replied(
            session: &mut RustAppearanceSession,
            has_saved: bool,
        ) -> AppearanceStepDto;
        fn appearance_session_failed(
            session: &mut RustAppearanceSession,
            error: &str,
        ) -> AppearanceStepDto;
        fn appearance_editor_split(editor: u32, results: u32, current: u16) -> u16;
        type RustReviewedEdits;
        fn review_grid_edits(
            request: GridEditRequestDto,
            connection: u64,
            revision: u64,
        ) -> Box<RustReviewedEdits>;
        fn review_grid_undo(
            request: GridEditRequestDto,
            connection: u64,
            revision: u64,
        ) -> Box<RustReviewedEdits>;
        fn grid_edit_review(reviewed: &RustReviewedEdits) -> GridEditReviewDto;
        fn set_value_kinds(driver: &str) -> Vec<CodeLabelDto>;
        fn grid_binary_column_policy(database_type: &str) -> bool;
        fn grid_temporal_kind_policy(driver: &str, database_type: &str) -> String;
        fn grid_temporal_start_policy(kind: &str, text: &str) -> GridTemporalStartDto;
        fn grid_temporal_text_policy(kind: &str, picked: GridDateTimeDto) -> GridTemporalTextDto;
        fn grid_set_value_policy(request: GridSetValueRequestDto) -> GridSetValueDto;
        fn grid_paste_plan(
            text: &str,
            top: u32,
            left: u32,
            rows: u32,
            columns: u32,
            grid_rows: u32,
            grid_columns: u32,
        ) -> GridPastePlanDto;
        fn quick_filter_options_policy(column: &str, value: CellDto) -> Vec<QuickFilterOptionDto>;
        fn quick_filter_compose_policy(
            columns: Vec<String>,
            draft: &str,
            column: &str,
            value: CellDto,
            operation: QuickFilterOperator,
        ) -> QuickFilterCompositionDto;
        fn foreign_key_value_filterable_policy(value: CellDto) -> bool;
        fn foreign_key_predicate_policy(
            target_column: &str,
            value: CellDto,
        ) -> ForeignKeyPredicateDto;
        fn parse_grid_edit_value_policy(
            driver: &str,
            database_type: &str,
            text: &str,
        ) -> ParsedGridEditValueDto;
        fn real_text(value: f64) -> String;
        fn navigator_object_visible_policy(
            driver: &str,
            show_system_schemas: bool,
            qualified_name: &str,
        ) -> bool;
        fn system_schema_node_policy(kind: &str, name: &str) -> bool;
        fn system_schemas_hidden_policy(driver: &str, show_system_schemas: bool) -> bool;
        fn appearance_theme_valid(value: &str) -> bool;
        fn appearance_layout_default() -> AppearanceLayoutDto;
        fn render_json_cell_policy(
            column: ColumnDto,
            cell: CellDto,
            resolved: Vec<CellDto>,
            budget: u64,
            valid_unicode: bool,
        ) -> JsonViewResultDto;
        fn render_json_row_policy(
            columns: Vec<ColumnDto>,
            row: JsonViewRowDto,
            resolved: Vec<JsonResolvedCellDto>,
            budget: u64,
            valid_unicode: bool,
        ) -> JsonViewResultDto;
        fn render_json_page_policy(
            columns: Vec<ColumnDto>,
            rows: Vec<JsonViewRowDto>,
            resolved: Vec<JsonResolvedCellDto>,
            budget: u64,
            valid_unicode: bool,
        ) -> JsonViewResultDto;
        fn render_copy_policy(request: CopyRequestDto) -> CopyResultDto;
        fn copy_format_options() -> Vec<CodeLabelDto>;
        type RustDiagnostics;
        type DiagnosticCancellation;
        fn diagnostics_clone(service: &RustDiagnostics) -> Box<RustDiagnostics>;
        fn diagnostics_new(
            data_dir: &str,
            app_version: &str,
            build_version: &str,
        ) -> Box<RustDiagnostics>;
        fn diagnostics_start(service: &RustDiagnostics) -> bool;
        fn diagnostics_stop(service: &RustDiagnostics);
        fn diagnostics_record(service: &RustDiagnostics, record: DiagnosticRecordDto);
        fn diagnostics_sample_memory(service: &RustDiagnostics, open_tabs: i32, force: bool);
        fn diagnostics_set_open_tabs(service: &RustDiagnostics, open_tabs: i32);
        fn diagnostics_flush(service: &RustDiagnostics);
        fn diagnostics_preview(service: &RustDiagnostics) -> DiagnosticSummaryDto;
        fn diagnostics_export_destination(path: &str) -> String;
        fn diagnostic_category_label(category: &str) -> String;
        fn diagnostics_memory_sample_interval_seconds() -> u64;
        fn diagnostics_export_zip(
            service: &RustDiagnostics,
            destination: &str,
            cancellation: &DiagnosticCancellation,
        ) -> DiagnosticExportDto;
        fn diagnostics_clear(service: &RustDiagnostics) -> DiagnosticClearDto;
        fn diagnostics_folder_path(service: &RustDiagnostics) -> String;
        fn diagnostics_warning(service: &RustDiagnostics) -> String;
        fn diagnostics_new_cancellation() -> Box<DiagnosticCancellation>;
        fn diagnostics_watchdog_tick_milliseconds() -> u32;
        fn diagnostics_watchdog_start(service: &RustDiagnostics);
        fn diagnostics_watchdog_tick(service: &RustDiagnostics) -> bool;
        fn diagnostics_watchdog_answer(service: &RustDiagnostics);
        fn diagnostics_watchdog_not_asked(service: &RustDiagnostics);
        fn diagnostics_cancel_poll_milliseconds() -> u32;
        fn diagnostics_cancel(cancellation: &DiagnosticCancellation);
        fn diagnostics_attach_engine(engine: &mut BridgeEngine, service: &RustDiagnostics);
        fn diagnostics_observe_command_failure(service: &RustDiagnostics);
        fn object_display_name(qualified_name: &str) -> String;
        fn object_display_identity_policy(
            object_id: &str,
            qualified_name: &str,
        ) -> ObjectDisplayDto;
        fn profile_proxy_needs_password_policy(driver: &str, options: &str) -> bool;
        fn document_path_status(path: &str) -> DocumentPathStatusDto;
        fn read_sql_document_file(path: &str) -> DocumentIoResultDto;
        fn write_sql_document_file(path: &str, bytes: &[u8]) -> DocumentIoResultDto;
        fn read_cell_file(path: &str) -> DocumentIoResultDto;
        fn write_cell_file(path: &str, bytes: &[u8]) -> DocumentIoResultDto;
        fn write_preview_capture_file(
            path: &str,
            png: &[u8],
            metadata: PreviewCaptureDto,
        ) -> PreviewCaptureResultDto;
        fn saved_sql_sorts() -> Vec<CodeLabelDto>;
        fn saved_sql_list_directory(root: &str, sort: &str) -> SavedSqlListingDto;
        fn saved_sql_set_keyword(root: &str, path: &str, keyword: &str) -> String;
        fn saved_sql_create_folder(root: &str, parent: &str, name: &str) -> String;
        fn saved_sql_move(
            root: &str,
            source: &str,
            target_folder: &str,
            open_paths: Vec<String>,
        ) -> SavedSqlMoveDto;
        fn saved_sql_import(root: &str, target_folder: &str, files: Vec<String>) -> String;
        fn saved_sql_drag_expand_milliseconds() -> u32;
        fn saved_sql_prepare_directory(root: &str) -> String;
        fn next_document_number(titles: Vec<String>, last: u32) -> u32;
        fn saved_sql_suggested_path(folder: &str, title: &str) -> String;
        fn saved_sql_root(storage_path: &str, default_data_directory: &str) -> String;
        fn application_data_directory(platform_default: &str) -> DataDirectoryDto;
        fn saved_sql_document_identity(path: &str) -> SavedSqlPathDto;
        fn saved_sql_read_file(root: &str, path: &str) -> DocumentIoResultDto;
        type RustDeferredAssembler;
        fn deferred_assembler_new(
            database_type: &str,
            fallback: bool,
            declared_bytes: u64,
            resolved_bytes: u64,
            json: bool,
        ) -> Box<RustDeferredAssembler>;
        fn deferred_assembler_initial_error(assembler: &RustDeferredAssembler) -> String;
        fn deferred_assembler_push(
            assembler: &mut RustDeferredAssembler,
            kind: &str,
            offset: u64,
            total_bytes: u64,
            chunk: &[u8],
            has_lease: bool,
        ) -> DeferredAssemblyDto;
        type RustGridHistory;
        fn grid_history_new() -> Box<RustGridHistory>;
        fn grid_history_record(
            history: &mut RustGridHistory,
            action: GridHistoryActionDto,
            bytes: u64,
        ) -> GridHistoryRecordDto;
        fn grid_history_undo(history: &mut RustGridHistory) -> u64;
        fn grid_history_redo(history: &mut RustGridHistory) -> u64;
        fn grid_history_labels(history: &RustGridHistory) -> GridHistoryLabelsDto;
        fn grid_history_clear(history: &mut RustGridHistory);
        type RustRelatedRows;
        fn related_rows_new() -> Box<RustRelatedRows>;
        fn related_rows_choose(
            panel: &mut RustRelatedRows,
            connection: u64,
            object: &str,
            result: u64,
        ) -> RelatedRowsStepDto;
        fn related_rows_reply(
            panel: &mut RustRelatedRows,
            token: u64,
            loaded: bool,
        ) -> RelatedRowsStepDto;
        fn related_rows_policy(
            tables: Vec<RelatedTableDto>,
            stored: bool,
            columns: Vec<String>,
            cells: Vec<CellDto>,
        ) -> Vec<RelatedRowsDto>;
        type RustRowPanel;
        fn row_panel_new() -> Box<RustRowPanel>;
        fn row_panel_step(panel: &mut RustRowPanel, event: RowPanelEventDto) -> RowPanelStepDto;
        type RustWorkspaceRecovery;
        fn workspace_recovery_new() -> Box<RustWorkspaceRecovery>;
        fn workspace_recovery_step(
            recovery: &mut RustWorkspaceRecovery,
            event: RecoveryEventDto,
            file_busy: bool,
        ) -> RecoveryStepDto;
        fn workspace_recovery_status(recovery: &RustWorkspaceRecovery) -> RecoveryStatusDto;
        type QuickSearchQuery;
        fn quick_search_query(query: &str) -> Box<QuickSearchQuery>;
        fn quick_search_score(query: &QuickSearchQuery, name: &str) -> i32;
        fn quick_search_plan(
            query: &QuickSearchQuery,
            destinations: &[QuickSearchDestinationDto],
            editor_rows: u32,
            history_rows: u32,
        ) -> QuickSearchPlanDto;
        fn quick_search_limits() -> QuickSearchLimitsDto;
        fn quick_search_status(facts: &QuickSearchStatusDto) -> String;
        type TextFinderQuery;
        fn text_finder(needle: &str) -> Box<TextFinderQuery>;
        fn text_finder_find_all(
            finder: &TextFinderQuery,
            source: &str,
            limit: u32,
        ) -> Vec<TextRangeDto>;
        type TextFilterQuery;
        fn text_filter_query(query: &str) -> Box<TextFilterQuery>;
        fn text_filter_blank(filter: &TextFilterQuery) -> bool;
        fn text_filter_accepts(filter: &TextFilterQuery, text: &str) -> bool;
        type BridgeEngine;
        fn new_engine() -> Box<BridgeEngine>;
        fn new_engine_with_storage(path: &str) -> Box<BridgeEngine>;
        fn generate_sql_template(
            kind: &str,
            qualified: &str,
            columns: Vec<String>,
            columns_loaded: bool,
            driver: &str,
        ) -> SqlTemplateResultDto;
        fn object_kind_label_policy(kind: &str) -> String;
        fn object_kind_traits_policy(kind: &str) -> ObjectKindTraitsDto;
        fn sql_template_unavailable_reason(
            kind: &str,
            columns_loaded: bool,
            has_column: bool,
        ) -> String;
        fn sidebar_child_visible_policy(parent_kind: &str, kind: &str) -> bool;
        fn relation_subtype_history_policy(relation_subtype: &str) -> bool;
        type RustNavigatorSearch;
        fn navigator_object_search(query: &str) -> Box<RustNavigatorSearch>;
        fn navigator_filter_search(text: &str) -> Box<RustNavigatorSearch>;
        fn navigator_search_start_walk(search: &mut RustNavigatorSearch);
        fn navigator_search_walk_later(search: &mut RustNavigatorSearch);
        fn navigator_search_visit(
            search: &mut RustNavigatorSearch,
            node: &NavigatorSearchNodeDto,
        ) -> NavigatorVisitDto;
        fn navigator_search_keep_result(search: &mut RustNavigatorSearch) -> bool;
        fn navigator_search_load_failed(search: &mut RustNavigatorSearch, error: &str);
        fn navigator_search_summary(search: &RustNavigatorSearch) -> NavigatorSearchSummaryDto;
        fn navigator_search_unavailable() -> String;
        type RustObjectLookup;
        fn object_lookup(
            route: Vec<String>,
            target: ObjectIdentityDto,
            refresh_last_parent: bool,
        ) -> Box<RustObjectLookup>;
        fn object_lookup_expected_id(lookup: &RustObjectLookup) -> String;
        fn object_lookup_step(
            lookup: &mut RustObjectLookup,
            parent: &ObjectLookupParentDto,
            child: Vec<ObjectIdentityDto>,
        ) -> ObjectLookupStepDto;
        fn navigator_page_error(page: &NavigatorPageDto) -> String;
        fn navigator_repeated_object_error(repeated: &[RepeatedObjectDto]) -> String;
        fn metadata_relation_subtype_name() -> String;
        fn metadata_definition_name() -> String;
        type RustCompletionBudget;
        fn completion_budget(entries: u64, bytes: u64, visits: u64) -> Box<RustCompletionBudget>;
        fn completion_budget_visit(budget: &mut RustCompletionBudget) -> bool;
        fn completion_budget_keep(budget: &mut RustCompletionBudget, bytes: u64) -> bool;
        fn relation_phrase(driver: &str, kind: &str, subtype: &str) -> String;
        fn driver_workflow_policy(driver: &str) -> DriverWorkflowDto;
        fn driver_entries() -> Vec<DriverEntryDto>;
        fn script_keywords(driver: &str) -> Vec<String>;
        fn transaction_guard_policy(transaction_active: bool) -> TransactionGuardDto;
        fn row_status_policy(cause: RowStatusCauseDto, detail: &str) -> RowStatusDto;
        fn panel_notice_milliseconds() -> u32;
        fn filter_delay_milliseconds() -> u32;
        fn layout_save_delay_milliseconds() -> u32;
        fn tab_count_sample_milliseconds() -> u32;
        fn recovery_save_delay_milliseconds() -> u32;
        fn completion_delay_milliseconds() -> u32;
        fn json_menu_retry_milliseconds() -> u32;
        fn trust_validity_poll_milliseconds() -> u32;
        fn signal_coalesce_milliseconds() -> u32;
        fn startup_poll_milliseconds() -> u32;
        fn run_clock_milliseconds() -> u32;
        fn start_screen(connected: bool) -> StartScreenDto;
        fn recent_history_rows() -> u32;
        fn query_presentation(state: QueryStateDto, detail: &str) -> PresentationDto;
        fn query_transition(state: QueryStateDto, event: QueryEventDto) -> QueryTransitionDto;
        fn query_result_state(has_columns: bool, rows: u64) -> QueryStateDto;
        fn panel_presentation(
            kind: PanelKindDto,
            state: PanelStateDto,
            detail: &str,
        ) -> PresentationDto;
        fn panel_transition(state: PanelStateDto, event: PanelEventDto) -> PanelTransitionDto;
        fn panel_observation(
            kind: PanelKindDto,
            facts: &PanelFactsDto,
            error: &str,
        ) -> PanelObservationDto;
        fn export_presentation(state: ExportStateDto, detail: &str) -> PresentationDto;
        fn import_presentation(state: ExportStateDto, detail: &str) -> PresentationDto;
        fn migration_presentation(state: ExportStateDto, detail: &str) -> PresentationDto;
        fn sql_file_presentation(state: ExportStateDto, detail: &str) -> PresentationDto;
        fn backup_presentation(
            state: ExportStateDto,
            detail: &str,
            restore: bool,
        ) -> PresentationDto;
        fn export_transition(state: ExportStateDto, event: ExportEventDto) -> ExportTransitionDto;
        fn updater_presentation(state: UpdaterStateDto, detail: &str) -> PresentationDto;
        fn grid_edit_presentation(state: GridEditStateDto, detail: &str) -> PresentationDto;
        fn grid_undo_rule(applied: AppliedChangesDto) -> GridUndoRuleDto;
        fn grid_applied_report(
            undone: bool,
            affected: &[u64],
            undo_error: &str,
        ) -> AppliedReportDto;
        fn grid_edit_note(note: GridEditNoteDto) -> String;
        fn change_count_text(count: u64) -> String;
        fn counted_text(count: u64, one: &str) -> String;
        fn pending_changes_text(edited: u64, added: u64, deleted: u64) -> String;
        fn ssh_trust_note(note: SshTrustNoteDto) -> String;
        fn profile_operation_presentation(
            operation: ProfileOperationDto,
            detail: &str,
        ) -> PresentationDto;
        fn grid_edit_transition(
            state: GridEditStateDto,
            event: GridEditEventDto,
        ) -> GridEditTransitionDto;
        fn plan_presentation(phase: PlanPhaseDto, detail: &str) -> PresentationDto;
        fn plan_transition(phase: PlanPhaseDto, event: PlanEventDto) -> PlanTransitionDto;
        fn pin_presentation(state: PinStateDto, detail: &str) -> PresentationDto;
        fn pin_transition(state: PinStateDto, event: PinEventDto) -> PinTransitionDto;
        fn profile_form_transition(
            state: ProfileFormStateDto,
            event: ProfileFormEventDto,
        ) -> ProfileFormTransitionDto;
        fn profile_test_presentation(state: ProfileTestStateDto, detail: &str) -> PresentationDto;
        fn profile_test_transition(
            state: ProfileTestStateDto,
            event: ProfileTestEventDto,
        ) -> ProfileTestTransitionDto;
        fn recovery_hint_text(hint: RecoveryHintDto) -> String;
        fn failure_next_step(error_kind: &str, action: RecoveryHintDto) -> RecoveryHintDto;
        fn failure_text(failure: &str, detail: &str, hint: RecoveryHintDto) -> String;
        fn object_action_unavailable_reason(
            action: &str,
            driver: &str,
            kind: &str,
            relation_subtype: &str,
        ) -> String;
        fn prepare_object_action(request: ObjectActionRequestDto) -> ObjectActionStatementDto;
        fn truncate_traits_policy(driver: &str) -> TruncateTraitsDto;
        fn object_scripts() -> Vec<CodeLabelDto>;
        fn object_script_unavailable_reason(
            script: &str,
            driver: &str,
            kind: &str,
            relation_subtype: &str,
        ) -> String;
        fn object_script_policy(
            script: &str,
            driver: &str,
            kind: &str,
            object_id: &str,
            qualified_name: &str,
            relation_subtype: &str,
        ) -> ObjectScriptDto;
        fn sql_parameter_kinds() -> Vec<SqlParameterKindDto>;
        fn sql_parameters(sql: &str, driver: &str, sql_mode: &str) -> Vec<SqlParameterDto>;
        fn sql_apply_parameters(
            sql: &str,
            values: Vec<SqlParameterDto>,
            driver: &str,
            sql_mode: &str,
        ) -> SqlParameterResultDto;
        type CompletionCatalog;
        fn completion_limits() -> CompletionLimitsDto;
        fn completion_source_supported(bytes: u64) -> bool;
        fn completion_catalog(
            items: Vec<SqlCompletionDto>,
            structure: CompletionStructureDto,
            partial: bool,
        ) -> Box<CompletionCatalog>;
        fn complete_sql(
            catalog: &CompletionCatalog,
            sql: &str,
            cursor: u64,
            requested: bool,
        ) -> CompletionReplyDto;
        fn sql_keyword_completions(prefix: &str, driver: &str) -> Vec<String>;
        fn sql_highlight_spans(sql: &str, driver: &str) -> Vec<SqlHighlightSpanDto>;
        fn text_find(
            source: &str,
            needle: &str,
            start: u64,
            backwards: bool,
            case_sensitive: bool,
            whole_word: bool,
        ) -> TextMatchDto;
        fn text_replace_all(
            source: &str,
            needle: &str,
            replacement: &str,
            case_sensitive: bool,
            whole_word: bool,
        ) -> TextReplacementDto;
        fn text_limits() -> TextLimitsDto;
        fn text_pattern_usable(needle: &str) -> bool;
        fn value_chunk_max_bytes() -> u32;
        fn result_view_byte_budget() -> u64;
        fn page_lease_fits(reserved_bytes: u64, payload_bytes: u64) -> bool;
        fn value_detail_error(bytes: u64) -> String;
        fn value_preview_rows(
            bytes: &[u8],
            binary: bool,
            more_follows: bool,
        ) -> ValuePreviewRowsDto;
        fn value_preview_row_text(bytes: &[u8], binary: bool) -> String;
        fn value_preview_error(bytes: u64) -> String;
        fn value_preview(bytes: &[u8], binary: bool, database_type: &str) -> ValuePreviewDto;
        fn pdf_page_image(bytes: &[u8], number: usize) -> PdfPageDto;
        fn text_replacement_error(
            document_bytes: u64,
            removed_bytes: u64,
            added_bytes: u64,
        ) -> String;
        fn workspace_tabs_save(
            engine: &mut BridgeEngine,
            tabs: Vec<WorkspaceTabDto>,
            active_tab: u32,
            token: u64,
        ) -> Submit;
        fn workspace_tabs_restore(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn history_list(engine: &mut BridgeEngine, limit: u32, offset: u32, token: u64) -> Submit;
        fn history_search(
            engine: &mut BridgeEngine,
            query: &str,
            limit: u32,
            offset: u64,
            token: u64,
        ) -> Submit;
        fn query_preference_limits() -> QueryPreferenceLimitsDto;
        type RustRunAll;
        fn run_all_new() -> Box<RustRunAll>;
        fn run_all_active(run: &RustRunAll) -> bool;
        fn run_all_can_stop(run: &RustRunAll) -> bool;
        fn run_all_start(
            run: &mut RustRunAll,
            statements: Vec<RunAllStatementDto>,
        ) -> RunAllStepDto;
        fn run_all_report(
            run: &mut RustRunAll,
            reported: RunAllEventDto,
            stop_on_error: bool,
        ) -> RunAllStepDto;
        fn appearance_layout_get(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn appearance_layout_set(
            engine: &mut BridgeEngine,
            appearance: AppearanceLayoutDto,
            token: u64,
        ) -> Submit;
        fn appearance_layout_reset(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn result_columns_context(profile_id: &str, object_id: &str) -> String;
        fn result_column_toggle(
            hidden: Vec<String>,
            name: &str,
            hide: bool,
            columns: Vec<String>,
        ) -> HiddenColumnsToggleDto;
        fn result_columns_get(engine: &mut BridgeEngine, context: &str, token: u64) -> Submit;
        fn result_columns_set(
            engine: &mut BridgeEngine,
            context: &str,
            hidden: Vec<String>,
            token: u64,
        ) -> Submit;
        fn assistant_exit_code(platform_default: &str) -> i32;
        fn assistant_setup(program: &str) -> AssistantSetupDto;
        fn assistant_preferences_get(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn assistant_preferences_set(
            engine: &mut BridgeEngine,
            enabled: bool,
            token: u64,
        ) -> Submit;
        fn assistant_answer(engine: &mut BridgeEngine, question: u64, approve: bool) -> bool;
        fn query_preferences_get(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn query_preferences_set(
            engine: &mut BridgeEngine,
            preferences: QueryPreferencesDto,
            token: u64,
        ) -> Submit;
        fn editor_preferences_get(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn editor_preferences_set(
            engine: &mut BridgeEngine,
            preferences: EditorPreferencesDto,
            token: u64,
        ) -> Submit;
        fn editor_preference_limits() -> EditorPreferenceLimitsDto;
        fn shortcut_blocks_typing(sequence: &str) -> String;
        fn displaced_shortcut_defaults(
            defaults: Vec<ShortcutDefaultDto>,
            custom: Vec<ShortcutOverrideDto>,
        ) -> Vec<String>;
        fn history_flush(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn history_clear(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn history_policy_default() -> HistoryPolicyDto;
        fn recovery_document_id() -> String;
        fn history_sql_preview(sql: &str, max_chars: u32) -> HistoryPreviewDto;
        fn object_tab_context(profile: &ProfileDto, connection: u64) -> String;
        fn object_tab_place(tab: &str, connection: &str) -> ObjectTabPlace;
        fn database_label(database: &str) -> String;
        fn profile_database_label(profile: &ProfileDto) -> String;
        fn other_database_note(database: &str, changes_kept: bool) -> String;
        fn parse_object_tab_context(context: &str) -> ObjectTabContextDto;
        fn history_policy_get(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn history_policy_set(
            engine: &mut BridgeEngine,
            policy: HistoryPolicyDto,
            token: u64,
        ) -> Submit;
        fn profile_list(engine: &mut BridgeEngine, token: u64) -> Submit;
        fn profile_folder_name_error(
            folders: Vec<ProfileFolderDto>,
            id: &str,
            name: &str,
        ) -> String;
        fn profile_folder_save(
            engine: &mut BridgeEngine,
            id: &str,
            name: &str,
            profile: &str,
            token: u64,
        ) -> Submit;
        fn profile_folder_delete(engine: &mut BridgeEngine, id: &str, token: u64) -> Submit;
        fn profile_folder_collapse(
            engine: &mut BridgeEngine,
            id: &str,
            collapsed: bool,
            token: u64,
        ) -> Submit;
        fn profile_folder_move(
            engine: &mut BridgeEngine,
            profile: &str,
            folder: &str,
            token: u64,
        ) -> Submit;
        type OpenedConnectionImport;
        fn connection_import_sources() -> Vec<ConnectionImportSourceDto>;
        fn connection_import_read(
            path: &str,
            password: &str,
            saved: Vec<ProfileDto>,
        ) -> Box<OpenedConnectionImport>;
        fn connection_import_shown(import: &OpenedConnectionImport) -> ConnectionImportDto;
        fn profile_import(
            engine: &mut BridgeEngine,
            import: &OpenedConnectionImport,
            rows: Vec<u32>,
            passwords: bool,
            token: u64,
        ) -> Submit;
        fn profile_import_undo(
            engine: &mut BridgeEngine,
            profiles: Vec<String>,
            folders: Vec<String>,
            token: u64,
        ) -> Submit;
        fn profile_url_detected(text: &str) -> bool;
        fn profile_draft_from_url(current: ProfileDto, url: &str) -> ProfileUrlDto;
        fn profile_tag_options() -> ProfileTagOptionsDto;
        fn validate_connection_profile(profile: ProfileDto) -> String;
        fn profile_draft_defaults(profile: ProfileDto) -> ProfileDto;
        fn profile_draft_normalize(
            original: ProfileDto,
            edited: ProfileDto,
            drafts: &ProfileSecretDraftsDto,
        ) -> ProfileDto;
        fn profile_draft_validate(
            profile: ProfileDto,
            drafts: &ProfileSecretDraftsDto,
        ) -> ProfileFieldErrorDto;
        fn profile_draft_credentials(
            profile: &ProfileDto,
            drafts: &ProfileSecretDraftsDto,
            saving: bool,
        ) -> ProfileCredentialsDto;
        fn profile_port_for_driver(port: u16, driver: &str) -> u16;
        fn profile_host_for_driver(host: &str, driver: &str) -> String;
        fn profile_driver_form(driver: &str) -> ProfileDriverFormDto;
        fn driver_engine_status(engine: &BridgeEngine, driver: &str) -> DriverEngineDto;
        fn driver_engine_download(engine: &BridgeEngine, driver: &str) -> DriverEngineDto;
        fn driver_engine_cancel(engine: &BridgeEngine, driver: &str) -> DriverEngineDto;
        fn profile_tls_off_help(driver: &str, tls: &str) -> String;
        fn profile_has_saved_credentials(profile: &ProfileDto) -> bool;
        fn profile_held_secrets(
            profile: &ProfileDto,
            drafts: &ProfileSecretDraftsDto,
        ) -> ProfileHeldSecretsDto;
        fn ssh_known_hosts_path_error(path: &str) -> String;
        fn ssh_known_hosts_path_note() -> String;
        fn ssh_default_known_hosts_path() -> String;
        fn ssh_private_key_text_error(text: &str) -> String;
        fn profile_secret_max_bytes() -> u32;
        fn profile_save_credentials(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            credentials: ProfileCredentialsDto,
            token: u64,
        ) -> Submit;
        fn profile_test_credentials(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            credentials: ProfileCredentialsDto,
            token: u64,
        ) -> Submit;
        fn profile_connect_credentials(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            credentials: ProfileCredentialsDto,
        ) -> Submit;
        fn profile_connect_saving_password(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            credentials: ProfileCredentialsDto,
            token: u64,
        ) -> Submit;
        fn profile_inspect_ssh_host_keys(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            credentials: ProfileCredentialsDto,
            target_kind: &str,
            target_id: &str,
            target_index: u32,
            token: u64,
        ) -> Submit;
        fn approve_ssh_host_key(
            engine: &mut BridgeEngine,
            candidate_json: &str,
            expected_sha256: &str,
            known_hosts_path: &str,
            token: u64,
        ) -> Submit;
        fn profile_save(engine: &mut BridgeEngine, profile: ProfileDto, token: u64) -> Submit;
        fn profile_duplicate(
            engine: &mut BridgeEngine,
            source: &str,
            name: &str,
            token: u64,
        ) -> Submit;
        fn profile_delete(engine: &mut BridgeEngine, id: &str, token: u64) -> Submit;
        fn profile_undo_delete(engine: &mut BridgeEngine, id: &str, token: u64) -> Submit;
        fn secret_prompt(
            profile: &ProfileDto,
            error_kind: &str,
            server_message: &str,
        ) -> SecretPromptDto;
        fn profile_set_row_limit(
            engine: &mut BridgeEngine,
            id: &str,
            row_limit: u32,
            token: u64,
        ) -> Submit;
        fn profile_test(engine: &mut BridgeEngine, profile: ProfileDto, token: u64) -> Submit;
        fn profile_connect(engine: &mut BridgeEngine, profile: ProfileDto) -> Submit;
        fn switch_database(
            engine: &mut BridgeEngine,
            connection: u64,
            profile: ProfileDto,
            credentials: ProfileCredentialsDto,
            request_token: u64,
        ) -> Submit;
        fn profile_save_secret(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            action: &str,
            password: &str,
            token: u64,
        ) -> Submit;
        fn profile_save_secrets(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            database_action: &str,
            database_secret: &str,
            ssh_action: &str,
            ssh_secret: &str,
            token: u64,
        ) -> Submit;
        fn profile_test_secret(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            password: &str,
            has_password: bool,
            token: u64,
        ) -> Submit;
        fn profile_test_secrets(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            database_secret: &str,
            has_database_secret: bool,
            ssh_secret: &str,
            has_ssh_secret: bool,
            token: u64,
        ) -> Submit;
        fn profile_connect_secret(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            password: &str,
            has_password: bool,
        ) -> Submit;
        fn profile_connect_secrets(
            engine: &mut BridgeEngine,
            profile: ProfileDto,
            database_secret: &str,
            has_database_secret: bool,
            ssh_secret: &str,
            has_ssh_secret: bool,
        ) -> Submit;
        fn internal_fault_fixture() -> bool;
        fn initialization_error(engine: &BridgeEngine) -> String;
        fn ssh_askpass_exit_code() -> i32;
        fn connect_sqlite(engine: &mut BridgeEngine, path: &str, read_only: bool) -> Submit;
        fn connect_postgres(
            engine: &mut BridgeEngine,
            host: &str,
            port: u16,
            database: &str,
            user: &str,
            password: &str,
            verify_tls: bool,
        ) -> Submit;
        fn execute_with_profile(
            engine: &mut BridgeEngine,
            connection: u64,
            sql: &str,
            page_size: u32,
            timeout_ms: u64,
            profile_id: &str,
        ) -> Submit;
        fn open_object_data(
            engine: &mut BridgeEngine,
            connection: u64,
            object: &str,
            mode: ObjectDataTimeMode,
            as_of: &str,
            page_size: u32,
            timeout_ms: u64,
        ) -> Submit;
        fn apply_reviewed_edits(
            engine: &mut BridgeEngine,
            reviewed: &RustReviewedEdits,
            connection: u64,
            revision: u64,
            profile_id: &str,
            request_token: u64,
        ) -> Submit;
        fn edit_target_request(
            engine: &mut BridgeEngine,
            connection: u64,
            object: &str,
            mode: ObjectDataTimeMode,
            as_of: &str,
            request_token: u64,
        ) -> Submit;
        fn edit_query_request(
            engine: &mut BridgeEngine,
            connection: u64,
            sql: &str,
            result_columns: Vec<String>,
            request_token: u64,
        ) -> Submit;
        fn result_cells_request(
            engine: &mut BridgeEngine,
            connection: u64,
            object: &str,
            sql: &str,
            result_columns: Vec<String>,
            request_token: u64,
        ) -> Submit;
        fn execute(
            engine: &mut BridgeEngine,
            connection: u64,
            sql: &str,
            page_size: u32,
            timeout_ms: u64,
        ) -> Submit;
        fn metadata_request(
            engine: &mut BridgeEngine,
            connection: u64,
            parent: &str,
            request_token: u64,
        ) -> Submit;
        fn object_graph_request(
            engine: &mut BridgeEngine,
            connection: u64,
            object: &str,
            request_token: u64,
        ) -> Submit;
        fn refresh_sql_mode(
            engine: &mut BridgeEngine,
            connection: u64,
            request_token: u64,
        ) -> Submit;
        fn next_result_set(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn metadata_page_request(
            engine: &mut BridgeEngine,
            connection: u64,
            parent: &str,
            request_token: u64,
            offset: u64,
            fresh: bool,
        ) -> Submit;
        fn metadata(engine: &mut BridgeEngine, connection: u64, parent: &str) -> Submit;
        fn load_value_chunk(
            engine: &mut BridgeEngine,
            query: u64,
            handle: u64,
            offset: u64,
            max_bytes: u32,
        ) -> Submit;
        fn load_value(engine: &mut BridgeEngine, query: u64, handle: u64) -> Submit;
        fn save_value_to_file(
            engine: &mut BridgeEngine,
            query: u64,
            handle: u64,
            path: &str,
        ) -> Submit;
        fn sql_statement_plan(
            sql: &str,
            start: u64,
            end: u64,
            driver: &str,
            sql_mode: &str,
        ) -> StatementPlanDto;
        fn create_templates() -> Vec<CodeLabelDto>;
        fn create_template_parent_policy(driver: &str, parent_kind: &str) -> bool;
        fn create_template_unavailable_reason(object: &str, driver: &str) -> String;
        fn create_template_policy(
            object: &str,
            driver: &str,
            parent_kind: &str,
            parent_qualified: &str,
        ) -> SqlTemplateResultDto;
        fn list_databases(engine: &mut BridgeEngine, connection: u64, request_token: u64)
        -> Submit;
        fn data_file(path: &str) -> DataFileDto;
        fn data_file_path(profile_id: &str) -> String;
        fn data_file_supported(path: &str) -> bool;
        fn data_file_patterns() -> String;
        fn unsaved_profile_name(profile_id: &str) -> String;
        fn profile_with_database(profile: ProfileDto, target: &str) -> ProfileDatabaseDto;
        fn object_ddl_request(
            engine: &mut BridgeEngine,
            connection: u64,
            object: &str,
            request_token: u64,
        ) -> Submit;
        fn fetch_page(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn fetch_page_at(engine: &mut BridgeEngine, query: u64, index: u64) -> Submit;
        fn read_remaining_rows(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn apply_result_view(
            engine: &mut BridgeEngine,
            query: u64,
            filters: Vec<ResultFilterDto>,
            sorts: Vec<ResultSortDto>,
        ) -> Submit;
        fn page_shape_error(event: &BridgeEvent, columns: u64) -> String;
        fn result_filter_draft(expression: &str) -> ResultFilterDraftDto;
        fn saved_object_pane(pane: u32) -> u32;
        fn clone_object_name(source: &str) -> String;
        fn result_sort_toggle(
            sorts: Vec<ResultSortDto>,
            column: u32,
            additive: bool,
        ) -> ResultSortToggleDto;
        fn cancel_result_view(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn clear_result_view(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn result_export_formats() -> Vec<TableExportFormatDto>;
        fn result_export_dialects() -> Vec<CodeLabelDto>;
        fn result_export_dialect(engine: &BridgeEngine, query: u64) -> String;
        fn result_export_errors(
            destination: &str,
            format: &str,
            table: Vec<String>,
            dialect: &str,
        ) -> ResultExportErrorsDto;
        fn start_result_export(
            engine: &mut BridgeEngine,
            query: u64,
            destination: &str,
            format: &str,
            table: Vec<String>,
            dialect: &str,
        ) -> Submit;
        fn cancel_export(engine: &mut BridgeEngine, job: u64) -> Submit;
        fn table_export_formats() -> Vec<TableExportFormatDto>;
        fn table_export_line_breaks() -> Vec<CodeLabelDto>;
        fn table_export_defaults() -> TableExportRequestDto;
        fn table_export_error(request: &TableExportRequestDto) -> TableExportErrorDto;
        fn export_tables(
            engine: &mut BridgeEngine,
            connection: u64,
            request: &TableExportRequestDto,
        ) -> Submit;
        fn table_import_unavailable_reason(
            driver: &str,
            kind: &str,
            relation_subtype: &str,
        ) -> String;
        fn structure_unavailable_reason(driver: &str, kind: &str, relation_subtype: &str)
        -> String;
        fn structure_change_kinds(driver: &str, new_table: bool) -> Vec<StructureChangeKindDto>;
        fn structure_types(driver: &str) -> Vec<String>;
        fn structure_plan(
            table: &StructureTableDto,
            changes: Vec<StructureChangeDto>,
        ) -> StructurePlanDto;
        fn structure_grid(
            table: &StructureTableDto,
            changes: Vec<StructureChangeDto>,
        ) -> StructureGridDto;
        fn edit_structure_grid(
            table: &StructureTableDto,
            changes: Vec<StructureChangeDto>,
            edit: &StructureGridEditDto,
        ) -> StructureGridEditResultDto;
        fn explain(
            engine: &mut BridgeEngine,
            connection: u64,
            driver: &str,
            statement: &str,
            request_token: u64,
        ) -> Submit;
        fn plan_measure_offer(
            engine: &BridgeEngine,
            connection: u64,
            request: &PlanMeasureDto,
        ) -> SqlGateDto;
        fn measure_plan(
            engine: &mut BridgeEngine,
            connection: u64,
            request: &PlanMeasureDto,
            confirmed: bool,
            timeout_ms: u64,
            request_token: u64,
        ) -> Submit;
        fn stop_plan(engine: &BridgeEngine, connection: u64, request_token: u64) -> bool;
        fn apply_structure(
            engine: &mut BridgeEngine,
            connection: u64,
            table: &StructureTableDto,
            changes: Vec<StructureChangeDto>,
            request_token: u64,
        ) -> Submit;
        fn apply_object_action(
            engine: &mut BridgeEngine,
            connection: u64,
            request: &ObjectActionRequestDto,
            request_token: u64,
        ) -> Submit;
        fn database_action_kinds(driver: &str) -> Vec<DatabaseActionKindDto>;
        fn database_action_plan(
            action: &DatabaseActionDto,
            connection: &str,
        ) -> DatabaseActionPlanDto;
        fn database_actions_unavailable_reason(driver: &str) -> String;
        fn apply_database_action(
            engine: &mut BridgeEngine,
            connection: u64,
            action: &DatabaseActionDto,
            request_token: u64,
        ) -> Submit;
        fn has_triggers(driver: &str) -> bool;
        fn disconnect_question(
            driver: &str,
            label: &str,
            transaction_open: bool,
            active: bool,
        ) -> ClosingQuestionDto;
        fn close_connections_question(
            drivers: Vec<String>,
            transaction_open: bool,
        ) -> ClosingQuestionDto;
        fn trigger_script_kinds() -> Vec<TriggerScriptKindDto>;
        fn trigger_script(request: &TriggerScriptDto) -> SqlPlanDto;
        fn migration_form(source: &str) -> MigrationFormDto;
        fn migration_blocked(source: &str, target: &str) -> String;
        fn migration_copies(object: &TableExportObjectDto) -> bool;
        fn migration_error(tables: &[TableExportObjectDto]) -> String;
        fn start_migration(
            engine: &mut BridgeEngine,
            source: u64,
            target: u64,
            tables: &[TableExportObjectDto],
        ) -> Submit;
        fn data_search_modes() -> Vec<DataSearchModeDto>;
        fn data_search_time_limits() -> Vec<CodeLabelDto>;
        fn data_search_scopes(kinds: Vec<String>, names: Vec<String>) -> Vec<DataSearchScopeDto>;
        fn data_search_error(request: &DataSearchRequestDto) -> String;
        fn start_data_search(
            engine: &mut BridgeEngine,
            connection: u64,
            request: &DataSearchRequestDto,
        ) -> Submit;
        fn sql_file_modes(driver: &str) -> Vec<CodeLabelDto>;
        fn sql_file_path_error(path: &str) -> String;
        fn history_recording_off_note() -> String;
        fn backup_form(driver: &str, restore: bool) -> BackupFormDto;
        fn backup_problem(driver: &str, request: &BackupRequestDto) -> BackupProblemDto;
        fn backup_extension(driver: &str, options: Vec<String>) -> String;
        fn start_backup(
            engine: &mut BridgeEngine,
            connection: u64,
            request: &BackupRequestDto,
        ) -> Submit;
        fn run_sql_file(
            engine: &mut BridgeEngine,
            connection: u64,
            path: &str,
            driver: &str,
            sql_mode: &str,
            mode: &str,
        ) -> Submit;
        fn table_import_formats() -> Vec<TableExportFormatDto>;
        fn table_import_encodings() -> Vec<CodeLabelDto>;
        fn table_import_conflicts(driver: &str) -> Vec<CodeLabelDto>;
        fn table_import_defaults() -> TableImportRequestDto;
        fn table_import_default_mapping(
            table_columns: Vec<String>,
            file_columns: Vec<String>,
        ) -> Vec<i32>;
        fn table_import_error(request: &TableImportRequestDto) -> String;
        fn table_import_preview(request: &TableImportRequestDto) -> TableImportPreviewDto;
        fn table_import_review(
            request: &TableImportRequestDto,
            qualified_name: &str,
            table_columns: Vec<String>,
            key_columns: Vec<String>,
            file_columns: Vec<String>,
        ) -> TableImportReviewDto;
        fn import_table(
            engine: &mut BridgeEngine,
            connection: u64,
            request: &TableImportRequestDto,
        ) -> Submit;
        fn cancel(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn disconnect(engine: &mut BridgeEngine, connection: u64) -> Submit;
        fn release_query(engine: &mut BridgeEngine, query: u64) -> Submit;
        fn begin_shutdown(engine: &mut BridgeEngine) -> String;
        fn shutdown(engine: &mut BridgeEngine) -> Submit;
        fn drain_events(engine: &mut BridgeEngine) -> Vec<BridgeEvent>;
        type EventWaiter;
        fn event_waiter(engine: &BridgeEngine) -> Box<EventWaiter>;
        fn wait_for_events(waiter: &EventWaiter) -> bool;
        fn stop_waiting(waiter: &EventWaiter);
        fn release_page_lease(engine: &mut BridgeEngine, lease: u64) -> Submit;
        fn shrink_page_lease(engine: &mut BridgeEngine, lease: u64, payload_bytes: u64) -> Submit;
        fn memory_usage(engine: &BridgeEngine) -> MemoryUsageDto;
        fn cache_usage(engine: &BridgeEngine) -> CacheUsageDto;
        fn sql_format_edit(request: SqlFormatRequestDto) -> SqlTextEditDto;
        fn sql_apply_row_limit(sql: &str, limit: u32, driver: &str, sql_mode: &str) -> RowLimitDto;
        fn row_limit_choices() -> Vec<u32>;
        fn sql_toggle_comment(
            sql: &str,
            selection_start: u64,
            selection_end: u64,
            block: bool,
            driver: &str,
        ) -> SqlTextEditDto;
        fn sql_changes_objects(sql: &str, driver: &str, sql_mode: &str) -> bool;
        fn sql_execution_range(
            sql: &str,
            cursor: u64,
            selection_start: u64,
            selection_end: u64,
            scope: ExecutionScope,
            driver: &str,
            sql_mode: &str,
        ) -> SqlRange;
        fn sql_execution_gate(
            safety: &str,
            reads_only: bool,
            destructive: bool,
            unknown_word: &str,
            connection: &str,
        ) -> SqlGateDto;
        fn job_gate(safety: &str, job: GatedJobDto) -> SqlGateDto;
    }
}

pub fn ssh_askpass_exit_code() -> i32 {
    choscordb_driver_api::run_ssh_askpass_if_requested().unwrap_or(-1)
}
#[derive(Default)]
pub struct BridgeEngine {
    events: Option<event_forwarder::EventForwarder>,
    engine: Option<Engine>,
    driver_engines: driver_engine::DriverEngines,
    error: String,
    leases: Arc<Mutex<Arena<choscordb_core::PageLease>>>,
    closing: choscordb_core::Shutdown,
}
pub(crate) fn code_label(code: &str, label: &str) -> ffi::CodeLabelDto {
    ffi::CodeLabelDto {
        code: code.into(),
        label: label.into(),
    }
}

fn pack(id: Handle) -> u64 {
    (u64::from(id.generation) << 32) | u64::from(id.slot)
}
fn unpack(id: u64) -> Handle {
    Handle {
        slot: id as u32,
        generation: (id >> 32) as u32,
    }
}
pub fn new_engine() -> Box<BridgeEngine> {
    make_engine(EngineConfig::default())
}
pub fn new_engine_with_storage(path: &str) -> Box<BridgeEngine> {
    make_engine(EngineConfig {
        storage_path: Some(path.into()),
        ..Default::default()
    })
}
pub(crate) fn drivers(
    engines: &driver_engine::DriverEngines,
) -> Vec<Arc<dyn choscordb_driver_api::DatabaseDriver>> {
    vec![
        Arc::new(choscordb_driver_sqlite::SqliteDriver),
        Arc::new(choscordb_driver_postgres::PostgresDriver),
        Arc::new(choscordb_driver_mysql::MysqlDriver::new()),
        Arc::new(choscordb_driver_mysql::MariadbDriver),
        Arc::new(choscordb_driver_oracle::OracleDriver),
        Arc::new(choscordb_driver_mssql::SqlServerDriver),
        Arc::new(engines.duckdb_driver()),
        Arc::new(choscordb_driver_clickhouse::ClickHouseDriver),
        Arc::new(choscordb_driver_mongodb::MongoDbDriver::default()),
        Arc::new(choscordb_driver_redis::RedisDriver::default()),
        Arc::new(choscordb_driver_redis::ValkeyDriver::default()),
        Arc::new(choscordb_driver_cassandra::CassandraDriver::default()),
        Arc::new(choscordb_driver_cassandra::ScyllaDriver::default()),
        Arc::new(choscordb_driver_influx::InfluxDriver::default()),
        Arc::new(choscordb_driver_elastic::ElasticDriver::default()),
        Arc::new(choscordb_driver_dynamodb::DynamoDriver::default()),
    ]
}
fn make_engine(config: EngineConfig) -> Box<BridgeEngine> {
    let driver_engines = driver_engine::DriverEngines::new(config.storage_path.as_deref());
    let drivers = drivers(&driver_engines);
    let credentials: Arc<dyn choscordb_credentials::CredentialStore> =
        if config.storage_path.is_some() {
            Arc::new(choscordb_credentials::NativeCredentialStore::new())
        } else {
            Arc::new(choscordb_credentials::UnavailableStore)
        };
    match Engine::new_with_credentials(config, drivers, credentials) {
        Ok(engine) => {
            fault::listen(&engine.event_signal());
            let leases = Arc::new(Mutex::new(Arena::default()));
            let events = engine.runtime_handle().map(|runtime| {
                event_forwarder::EventForwarder::new(
                    &runtime,
                    leases.clone(),
                    engine.event_signal(),
                )
            });
            Box::new(BridgeEngine {
                events,
                engine: Some(engine),
                driver_engines,
                leases,
                closing: choscordb_core::Shutdown::default(),
                error: String::new(),
            })
        }
        Err(_) => Box::new(BridgeEngine {
            error: "Application engine initialization failed".into(),
            ..Default::default()
        }),
    }
}
pub fn initialization_error(engine: &BridgeEngine) -> String {
    engine.error.clone()
}
fn submit(
    engine: &mut BridgeEngine,
    f: impl FnOnce(&mut Engine) -> std::result::Result<u64, String>,
) -> ffi::Submit {
    submitted(
        engine
            .engine
            .as_mut()
            .ok_or_else(|| engine.error.clone())
            .and_then(f),
    )
}
fn submit_open(
    engine: &mut BridgeEngine,
    f: impl FnOnce(&mut Engine) -> std::result::Result<u64, String>,
) -> ffi::Submit {
    match engine.closing.refusal() {
        Some(reason) => submitted(Err(reason.into())),
        None => submit(engine, f),
    }
}
fn submit_connection(
    engine: &mut BridgeEngine,
    f: impl FnOnce(&mut Engine) -> std::result::Result<u64, String>,
) -> ffi::Submit {
    let reply = submit_open(engine, f);
    if reply.accepted {
        engine.closing.connection_opened(unpack(reply.id));
    }
    reply
}
pub fn connect_sqlite(engine: &mut BridgeEngine, path: &str, read_only: bool) -> ffi::Submit {
    submit_connection(engine, |e| {
        e.connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: path.into(),
                read_only,
            },
        )
        .map(pack)
        .map_err(|e| e.to_string())
    })
}
#[allow(
    clippy::too_many_arguments,
    reason = "the CXX bridge passes each connection field as a separate argument"
)]
pub fn connect_postgres(
    engine: &mut BridgeEngine,
    host: &str,
    port: u16,
    database: &str,
    user: &str,
    password: &str,
    verify_tls: bool,
) -> ffi::Submit {
    submit(engine, |e| {
        e.connect(
            "postgres",
            ConnectionOptions::Postgres {
                proxy: None,
                proxy_secret: None,
                host: host.into(),
                port,
                database: database.into(),
                user: user.into(),
                password: Some(Secret::new(password)),
                ssh_secret: None,
                ssh_private_key: None,
                ssh_jump_secrets: Default::default(),
                ssh_jump_private_keys: Default::default(),
                ssh: None,
                tls: if verify_tls {
                    TlsMode::VerifyFull
                } else {
                    TlsMode::Disable
                },
                root_certificate: None,
                tls_identity: None,
            },
        )
        .map(pack)
        .map_err(|e| e.to_string())
    })
}
fn query_options(
    page_size: u32,
    timeout_ms: u64,
    auto_commit: bool,
) -> std::result::Result<QueryOptions, String> {
    let page_size = PageSize::new(page_size).map_err(|e| e.message)?;
    if timeout_ms > u64::from(choscordb_core::MAX_QUERY_TIMEOUT_SECONDS) * 1000 {
        return Err("Query timeout exceeds the supported limit".into());
    }
    Ok(QueryOptions {
        page_size,
        timeout: (timeout_ms != 0).then(|| Duration::from_millis(timeout_ms)),
        auto_commit,
    })
}
pub fn execute(
    engine: &mut BridgeEngine,
    connection: u64,
    sql: &str,
    page_size: u32,
    timeout_ms: u64,
) -> ffi::Submit {
    execute_with_profile(engine, connection, sql, page_size, timeout_ms, "")
}
pub fn execute_with_profile(
    engine: &mut BridgeEngine,
    connection: u64,
    sql: &str,
    page_size: u32,
    timeout_ms: u64,
    profile_id: &str,
) -> ffi::Submit {
    submit_open(engine, |e| {
        if profile_id.len() > 256 {
            return Err("Invalid connection identifier".into());
        }
        e.execute_with_profile(
            unpack(connection),
            sql.into(),
            query_options(page_size, timeout_ms, true)?,
            (!profile_id.is_empty()).then(|| profile_id.to_owned()),
        )
        .map(pack)
        .map_err(|e| e.to_string())
    })
}
pub fn metadata(engine: &mut BridgeEngine, connection: u64, parent: &str) -> ffi::Submit {
    submit(engine, |e| {
        e.load_metadata(
            unpack(connection),
            if parent.is_empty() {
                None
            } else {
                Some(ObjectId(parent.into()))
            },
        )
        .map(|()| connection)
        .map_err(|e| e.to_string())
    })
}
pub fn fetch_page(engine: &mut BridgeEngine, query: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.fetch_page(unpack(query))
            .map(|()| query)
            .map_err(|e| e.to_string())
    })
}
pub fn fetch_page_at(engine: &mut BridgeEngine, query: u64, index: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.fetch_page_at(unpack(query), index)
            .map(|()| query)
            .map_err(|e| e.to_string())
    })
}
pub fn read_remaining_rows(engine: &mut BridgeEngine, query: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.read_remaining_rows(unpack(query))
            .map(|()| query)
            .map_err(|e| e.to_string())
    })
}
fn filter_value(kind: &str, value: String) -> std::result::Result<Option<Value>, String> {
    Ok(Some(match kind {
        "" => return Ok(None),
        "boolean" => Value::Bool(value.parse().map_err(|_| "Invalid boolean filter value")?),
        "integer" => Value::Integer(value.parse().map_err(|_| "Invalid integer filter value")?),
        "real" => Value::Real(value.parse().map_err(|_| "Invalid real filter value")?),
        "decimal" => Value::Decimal(value),
        "text" => Value::Text(value),
        "date" => Value::Date(value),
        "time" => Value::Time(value),
        "timestamp" => Value::Timestamp(value),
        "uuid" => Value::Uuid(value),
        "json" => Value::Json(value),
        "binary" => {
            if !value.len().is_multiple_of(2) {
                return Err(
                    "Binary filter value must contain an even number of hexadecimal digits".into(),
                );
            }
            let bytes = value
                .as_bytes()
                .chunks_exact(2)
                .map(|digits| {
                    std::str::from_utf8(digits)
                        .ok()
                        .and_then(|digits| u8::from_str_radix(digits, 16).ok())
                        .ok_or_else(|| "Invalid hexadecimal binary filter value".to_string())
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Value::Binary(bytes)
        }
        _ => return Err("Invalid filter value type".into()),
    }))
}
fn result_sorts(
    sorts: Vec<ffi::ResultSortDto>,
) -> std::result::Result<Vec<choscordb_core::ResultSort>, String> {
    sorts
        .into_iter()
        .map(|sort| {
            Ok(choscordb_core::ResultSort {
                column: sort.column as usize,
                direction: match sort.direction.as_str() {
                    "ascending" => choscordb_core::SortDirection::Ascending,
                    "descending" => choscordb_core::SortDirection::Descending,
                    _ => return Err("Invalid sort direction".to_string()),
                },
            })
        })
        .collect()
}
fn result_sort_dto(sort: choscordb_core::ResultSort) -> ffi::ResultSortDto {
    ffi::ResultSortDto {
        column: sort.column as u32,
        direction: match sort.direction {
            choscordb_core::SortDirection::Ascending => "ascending",
            choscordb_core::SortDirection::Descending => "descending",
        }
        .into(),
    }
}
pub fn result_sort_toggle(
    sorts: Vec<ffi::ResultSortDto>,
    column: u32,
    additive: bool,
) -> ffi::ResultSortToggleDto {
    match result_sorts(sorts.clone()).and_then(|current| {
        choscordb_core::toggle_sort(&current, column as usize, additive)
            .map_err(|error| error.message)
    }) {
        Ok(next) => ffi::ResultSortToggleDto {
            sorts: next.into_iter().map(result_sort_dto).collect(),
            error: String::new(),
        },
        Err(error) => ffi::ResultSortToggleDto { sorts, error },
    }
}
pub fn apply_result_view(
    engine: &mut BridgeEngine,
    query: u64,
    filters: Vec<ffi::ResultFilterDto>,
    sorts: Vec<ffi::ResultSortDto>,
) -> ffi::Submit {
    submit(engine, |e| {
        let filters = filters
            .into_iter()
            .map(|filter| {
                let operator = match filter.operation.as_str() {
                    "contains" => choscordb_core::FilterOperator::Contains,
                    "like" => choscordb_core::FilterOperator::Like,
                    "not_like" => choscordb_core::FilterOperator::NotLike,
                    "in" => choscordb_core::FilterOperator::In,
                    "sql" => choscordb_core::FilterOperator::Sql,
                    "equals" => choscordb_core::FilterOperator::Equals,
                    "not_equals" => choscordb_core::FilterOperator::NotEquals,
                    "less_than" => choscordb_core::FilterOperator::LessThan,
                    "less_than_or_equal" => choscordb_core::FilterOperator::LessThanOrEqual,
                    "greater_than" => choscordb_core::FilterOperator::GreaterThan,
                    "greater_than_or_equal" => choscordb_core::FilterOperator::GreaterThanOrEqual,
                    "is_null" => choscordb_core::FilterOperator::IsNull,
                    "is_not_null" => choscordb_core::FilterOperator::IsNotNull,
                    _ => return Err("Invalid filter operator".to_string()),
                };
                Ok(choscordb_core::FilterCondition {
                    column: filter.column as usize,
                    operator,
                    value: if matches!(
                        operator,
                        choscordb_core::FilterOperator::In | choscordb_core::FilterOperator::Sql
                    ) {
                        Some(Value::Text(filter.value))
                    } else {
                        filter_value(&filter.value_kind, filter.value)?
                    },
                })
            })
            .collect::<std::result::Result<Vec<_>, String>>()?;
        let sort = result_sorts(sorts)?;
        e.apply_result_view(unpack(query), filters, sort)
            .map(|()| query)
            .map_err(|error| error.to_string())
    })
}
pub fn cancel_result_view(engine: &mut BridgeEngine, query: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.cancel_result_view(unpack(query))
            .map(|()| query)
            .map_err(|error| error.to_string())
    })
}
pub fn clear_result_view(engine: &mut BridgeEngine, query: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.clear_result_view(unpack(query))
            .map(|()| query)
            .map_err(|error| error.to_string())
    })
}
macro_rules! command {
    ($name:ident) => {
        pub fn $name(engine: &mut BridgeEngine, id: u64) -> ffi::Submit {
            submit(engine, |e| {
                e.$name(unpack(id)).map(|()| id).map_err(|e| e.to_string())
            })
        }
    };
}
command!(cancel);
command!(disconnect);
command!(release_query);
#[derive(Default)]
pub struct EventWaiter(Arc<choscordb_core::EventSignal>);

pub fn event_waiter(engine: &BridgeEngine) -> Box<EventWaiter> {
    let signal = engine
        .engine
        .as_ref()
        .map(Engine::event_signal)
        .unwrap_or_default();
    Box::new(EventWaiter(signal))
}
pub fn wait_for_events(waiter: &EventWaiter) -> bool {
    catch_unwind(AssertUnwindSafe(|| waiter.0.wait())).unwrap_or(false)
}
pub fn stop_waiting(waiter: &EventWaiter) {
    waiter.0.close();
}

pub fn drain_events(engine: &mut BridgeEngine) -> Vec<ffi::BridgeEvent> {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(core), Some(forwarder)) = (engine.engine.as_mut(), engine.events.as_mut()) else {
            return vec![];
        };
        core.event_signal().acknowledge();
        let reported = fault::take_event();
        while forwarder.has_capacity() {
            let Some(event) = core.try_event() else {
                break;
            };
            if forwarder.send(event).is_err() {
                return std::iter::once(event_forwarder::failed())
                    .chain(reported)
                    .collect();
            }
        }
        let events = forwarder
            .take()
            .unwrap_or_else(|()| vec![event_forwarder::failed()]);
        let mut events = closing::observe(engine, events);
        events.extend(reported);
        events
    }))
    .unwrap_or_else(|_| vec![event_forwarder::failed()])
}
pub fn sql_changes_objects(sql: &str, driver: &str, sql_mode: &str) -> bool {
    choscordb_sql_language::changes_objects(sql, sql_edit::sql_dialect(driver, sql_mode))
}

pub fn sql_execution_range(
    sql: &str,
    cursor: u64,
    selection_start: u64,
    selection_end: u64,
    scope: ffi::ExecutionScope,
    driver: &str,
    sql_mode: &str,
) -> ffi::SqlRange {
    use choscordb_sql_language as language;
    let scope = match scope {
        ffi::ExecutionScope::All => language::ExecutionScope::All,
        ffi::ExecutionScope::Current => language::ExecutionScope::Current,
        _ => return ffi::SqlRange::default(),
    };
    let dialect = sql_edit::sql_dialect(driver, sql_mode);
    let Ok(cursor) = usize::try_from(cursor) else {
        return ffi::SqlRange::default();
    };
    let selection = if selection_start == selection_end {
        None
    } else {
        let (Ok(start), Ok(end)) = (
            usize::try_from(selection_start),
            usize::try_from(selection_end),
        ) else {
            return ffi::SqlRange::default();
        };
        Some(start..end)
    };
    let Some(range) = language::execution_range(sql, cursor, selection, scope, dialect) else {
        return ffi::SqlRange::default();
    };
    let statement = &sql[range.clone()];
    let safety = language::classify(statement, dialect);
    ffi::SqlRange {
        valid: true,
        start: range.start as u64,
        end: range.end as u64,
        confirmation_required: safety == language::Safety::ConfirmationRequired,
        reads_only: language::reads_only(statement, dialect),
        unknown_word: language::unknown_start(statement, dialect).unwrap_or_default(),
    }
}

pub fn sql_statement_plan(
    sql: &str,
    start: u64,
    end: u64,
    driver: &str,
    sql_mode: &str,
) -> ffi::StatementPlanDto {
    use choscordb_sql_language as language;
    let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
        return ffi::StatementPlanDto {
            error: "The statement range is invalid.".into(),
            ..Default::default()
        };
    };
    match language::statement_plan(sql, start..end, sql_edit::sql_dialect(driver, sql_mode)) {
        Ok(statements) => ffi::StatementPlanDto {
            valid: true,
            error: String::new(),
            statements: statements
                .into_iter()
                .map(|statement| ffi::PlannedStatementDto {
                    start: statement.range.start as u64,
                    end: statement.range.end as u64,
                    label: statement.label,
                })
                .collect(),
        },
        Err(error) => ffi::StatementPlanDto {
            error: error.to_string(),
            ..Default::default()
        },
    }
}

pub fn load_value(engine: &mut BridgeEngine, query: u64, handle: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.load_value(unpack(query), unpack(handle))
            .map(|()| query)
            .map_err(|e| e.to_string())
    })
}
pub fn save_value_to_file(
    engine: &mut BridgeEngine,
    query: u64,
    handle: u64,
    path: &str,
) -> ffi::Submit {
    submit(engine, |e| {
        e.save_value_to_file(unpack(query), unpack(handle), path.into())
            .map(|()| query)
            .map_err(|e| e.to_string())
    })
}
pub fn metadata_request(
    engine: &mut BridgeEngine,
    connection: u64,
    parent: &str,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.load_metadata_request(
            unpack(connection),
            if parent.is_empty() {
                None
            } else {
                Some(ObjectId(parent.into()))
            },
            request_token,
        )
        .map(|()| connection)
        .map_err(|e| e.to_string())
    })
}
pub fn object_graph_request(
    engine: &mut BridgeEngine,
    connection: u64,
    object: &str,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.load_object_graph_request(unpack(connection), ObjectId(object.into()), request_token)
            .map(|()| connection)
            .map_err(|e| e.to_string())
    })
}

pub fn release_page_lease(engine: &mut BridgeEngine, lease: u64) -> ffi::Submit {
    submitted(with_leases(engine, |leases| leases.remove(unpack(lease))).map(|_| lease))
}
fn with_leases<T>(
    engine: &BridgeEngine,
    f: impl FnOnce(&mut Arena<choscordb_core::PageLease>) -> Option<T>,
) -> std::result::Result<T, String> {
    let mut leases = engine
        .leases
        .lock()
        .map_err(|_| "Page lease table failed".to_string())?;
    f(&mut leases)
        .ok_or_else(|| "The result page is no longer available. Run the query again.".to_string())
}
pub fn shrink_page_lease(engine: &mut BridgeEngine, lease: u64, payload_bytes: u64) -> ffi::Submit {
    submitted(
        usize::try_from(payload_bytes)
            .map_err(|_| "Page allocation size exceeds platform limits".to_string())
            .and_then(|bytes| {
                with_leases(engine, |leases| {
                    leases
                        .get_mut(unpack(lease))
                        .map(|page| page.shrink_to(bytes))
                })
            })
            .and_then(|shrunk| shrunk.map(|_| lease).map_err(|error| error.message)),
    )
}
fn submitted(result: std::result::Result<u64, String>) -> ffi::Submit {
    match result {
        Ok(id) => ffi::Submit {
            accepted: true,
            id,
            error: String::new(),
        },
        Err(error) => ffi::Submit {
            error,
            ..Default::default()
        },
    }
}
pub fn memory_usage(engine: &BridgeEngine) -> ffi::MemoryUsageDto {
    engine
        .engine
        .as_ref()
        .map(|engine| {
            let usage = engine.memory_usage();
            ffi::MemoryUsageDto {
                used_bytes: usage.used_bytes as u64,
                source_bytes: usage.source_bytes as u64,
                peak_bytes: usage.peak_bytes as u64,
            }
        })
        .unwrap_or_default()
}

pub fn cache_usage(engine: &BridgeEngine) -> ffi::CacheUsageDto {
    engine
        .engine
        .as_ref()
        .map(|engine| {
            let usage = engine.cache_usage();
            ffi::CacheUsageDto {
                hits: usage.hits,
                misses: usage.misses,
                resident_bytes: usage.resident_bytes as u64,
            }
        })
        .unwrap_or_default()
}

pub fn value_preview_rows(
    bytes: &[u8],
    binary: bool,
    more_follows: bool,
) -> ffi::ValuePreviewRowsDto {
    let row_bytes = choscordb_result_store::preview_row_bytes(binary);
    let rows = choscordb_result_store::preview_rows(bytes, binary, more_follows, row_bytes);
    ffi::ValuePreviewRowsDto {
        end: rows.end as u32,
        boundaries: rows.boundaries,
    }
}
pub fn value_preview_row_text(bytes: &[u8], binary: bool) -> String {
    choscordb_result_store::preview_row_text(bytes, binary)
}
pub fn value_detail_error(bytes: u64) -> String {
    choscordb_result_store::value_detail_size_error(bytes)
        .unwrap_or_default()
        .into()
}
pub fn page_lease_fits(reserved_bytes: u64, payload_bytes: u64) -> bool {
    choscordb_core::lease_fits(reserved_bytes, payload_bytes)
}

pub fn result_view_byte_budget() -> u64 {
    choscordb_core::RESULT_VIEW_BYTES as u64
}
pub fn value_chunk_max_bytes() -> u32 {
    choscordb_driver_api::MAX_VALUE_CHUNK_BYTES as u32
}
pub fn load_value_chunk(
    engine: &mut BridgeEngine,
    query: u64,
    handle: u64,
    offset: u64,
    max_bytes: u32,
) -> ffi::Submit {
    submit(engine, |e| {
        e.load_value_chunk(unpack(query), unpack(handle), offset, max_bytes as usize)
            .map(|()| query)
            .map_err(|e| e.to_string())
    })
}

pub fn cancel_export(engine: &mut BridgeEngine, export: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.cancel_export(unpack(export))
            .map(|()| export)
            .map_err(|e| e.to_string())
    })
}

fn proxy_options(
    value: &str,
) -> std::result::Result<Option<choscordb_driver_api::SocksProxy>, String> {
    if value.is_empty() {
        return Ok(None);
    }
    Err("SOCKS proxy connections are no longer supported".into())
}

pub fn validate_connection_profile(dto: ffi::ProfileDto) -> String {
    profile(dto).err().unwrap_or_default()
}

fn ssh_options(value: &str) -> std::result::Result<choscordb_driver_api::SshOptions, String> {
    if value.is_empty() {
        return Ok(Default::default());
    }
    if value.len() > 16 * 1024 {
        return Err("SSH options exceed limit".into());
    }
    let options: choscordb_driver_api::SshOptions =
        serde_json::from_str(value).map_err(|_| "Invalid SSH options".to_string())?;
    let defaults = choscordb_driver_api::SshOptions::default();
    let mut basic = options.clone();
    basic.connect_timeout_seconds = defaults.connect_timeout_seconds;
    if basic != defaults {
        return Err("Advanced SSH tunnel options are no longer supported".into());
    }
    Ok(options)
}
fn ssh_tunnel(
    dto: &ffi::ProfileDto,
    session_timeout: Option<u32>,
) -> std::result::Result<Option<choscordb_driver_api::SshTunnel>, String> {
    use choscordb_driver_api::{SshAuthentication, SshTunnel};
    if !dto.ssh_enabled {
        return Ok(None);
    }
    let mut options = ssh_options(&dto.ssh_options)?;
    if let Some(seconds) = session_timeout {
        options = options
            .with_session_timeout(seconds)
            .map_err(|error| error.to_string())?;
    }
    Ok(Some(SshTunnel {
        options: Box::new(options),
        host: dto.ssh_host.clone(),
        port: dto.ssh_port,
        user: dto.ssh_user.clone(),
        authentication: match dto.ssh_authentication.as_str() {
            "agent" => SshAuthentication::Agent,
            "public_key" => SshAuthentication::PublicKey,
            "password" => SshAuthentication::Password,
            "" if dto.ssh_identity_file.is_empty() => SshAuthentication::Agent,
            "" => SshAuthentication::PublicKey,
            _ => return Err("Invalid SSH authentication method".into()),
        },
        identity_source: match dto.ssh_identity_source.as_str() {
            "" | "file" => choscordb_driver_api::SshIdentitySource::File,
            "inline" => choscordb_driver_api::SshIdentitySource::Inline,
            _ => return Err("Invalid SSH identity source".into()),
        },
        identity_file: (!dto.ssh_identity_file.is_empty()).then(|| dto.ssh_identity_file.clone()),
    }))
}
fn profile(dto: ffi::ProfileDto) -> std::result::Result<choscordb_core::ConnectionProfile, String> {
    profile_with_session_timeout(dto, None)
}

fn refuse_certificate_files(
    driver: &str,
    tls: &choscordb_core::PostgresTls,
) -> std::result::Result<(), String> {
    if tls.root_certificate_path.is_some() || tls.client_identity_path.is_some() {
        return Err(
            choscordb_core::profile_draft::certificate_files_unsupported(driver).to_owned(),
        );
    }
    Ok(())
}

fn hop_references(
    text: &str,
    problem: &str,
) -> std::result::Result<std::collections::BTreeMap<String, String>, String> {
    if text.is_empty() {
        return Ok(Default::default());
    }
    if text.len() > 16 * 1024 {
        return Err(problem.into());
    }
    serde_json::from_str(text).map_err(|_| problem.to_owned())
}

fn profile_tls(dto: &ffi::ProfileDto) -> std::result::Result<choscordb_core::PostgresTls, String> {
    let given = |text: &String| (!text.is_empty()).then(|| text.clone());
    Ok(choscordb_core::PostgresTls {
        client_identity_path: given(&dto.tls_client_identity),
        client_key_path: given(&dto.tls_client_key),
        root_certificate_path: given(&dto.root_certificate),
        mode: match dto.tls.as_str() {
            "disable" => TlsMode::Disable,
            "verify_full" => TlsMode::VerifyFull,
            "verify_ca" => TlsMode::VerifyCa,
            "require" => TlsMode::Require,
            "prefer" => TlsMode::Prefer,
            _ => return Err("Invalid TLS mode".into()),
        },
    })
}

fn profile_with_session_timeout(
    dto: ffi::ProfileDto,
    session_timeout: Option<u32>,
) -> std::result::Result<choscordb_core::ConnectionProfile, String> {
    let tags = profile_tags::parse(&dto)?;
    use choscordb_core::{ConnectionProfile, ProfileConfiguration};
    let dto = profile_draft::profile_draft_defaults(dto);
    let configuration = if dto.driver == "sqlite" {
        ProfileConfiguration::Sqlite {
            path: dto.path,
            read_only: dto.read_only,
        }
    } else if dto.driver == "duckdb" {
        ProfileConfiguration::Duckdb {
            path: dto.path,
            read_only: dto.read_only,
        }
    } else {
        let ssh = ssh_tunnel(&dto, session_timeout)?;
        let tls = profile_tls(&dto)?;
        let mode = tls.mode.clone();
        let proxy = proxy_options(&dto.proxy_options)?;
        match dto.driver.as_str() {
            "mysql" => ProfileConfiguration::Mysql {
                proxy,
                ssh,
                host: dto.host,
                port: dto.port,
                database: dto.database,
                user: dto.user,
                tls,
            },
            "mariadb" => ProfileConfiguration::Mariadb {
                proxy,
                ssh,
                host: dto.host,
                port: dto.port,
                database: dto.database,
                user: dto.user,
                tls,
            },
            "clickhouse" => ProfileConfiguration::ClickHouse {
                proxy,
                ssh,
                host: dto.host,
                port: dto.port,
                database: dto.database,
                user: dto.user,
                tls,
            },
            "postgres" => ProfileConfiguration::Postgres {
                proxy,
                ssh,
                host: dto.host,
                port: dto.port,
                database: dto.database,
                user: dto.user,
                tls,
            },
            "oracle" => {
                refuse_certificate_files(&dto.driver, &tls)?;
                ProfileConfiguration::Oracle {
                    proxy,
                    ssh,
                    host: dto.host,
                    port: dto.port,
                    service: choscordb_driver_api::OracleService::from_parts(
                        &dto.connect_by,
                        dto.database,
                    )
                    .map_err(|error| error.message)?,
                    user: dto.user,
                    tls: mode,
                }
            }
            "sqlserver" => {
                refuse_certificate_files(&dto.driver, &tls)?;
                ProfileConfiguration::SqlServer {
                    proxy,
                    ssh,
                    host: dto.host,
                    port: dto.port,
                    database: dto.database,
                    user: dto.user,
                    tls: mode,
                }
            }
            driver => {
                let engine = choscordb_driver_api::NosqlEngine::from_id(driver)
                    .ok_or("Unknown connection driver")?;
                ProfileConfiguration::Nosql {
                    engine,
                    proxy,
                    ssh,
                    host: dto.host,
                    port: dto.port,
                    database: dto.database,
                    user: dto.user,
                    tls,
                }
            }
        }
    };
    if !choscordb_sql_language::ROW_LIMIT_CHOICES.contains(&dto.row_limit) {
        return Err("The row limit is not one of the listed choices.".into());
    }
    let mut profile = ConnectionProfile {
        environment: tags.environment,
        environment_label: tags.environment_label,
        color: tags.color,
        safety: tags.safety,
        assistant: tags.assistant,
        row_limit: dto.row_limit,
        id: dto.id,
        name: dto.name,
        group_id: (!dto.group_id.is_empty()).then_some(dto.group_id),
        configuration,
        credential_ref: (!dto.credential_ref.is_empty()).then_some(dto.credential_ref),
        ssh_credential_ref: (!dto.ssh_credential_ref.is_empty()).then_some(dto.ssh_credential_ref),
        ssh_private_key_ref: (!dto.ssh_private_key_ref.is_empty())
            .then_some(dto.ssh_private_key_ref),
        tls_credential_ref: (!dto.tls_credential_ref.is_empty()).then_some(dto.tls_credential_ref),
        proxy_credential_ref: (!dto.proxy_credential_ref.is_empty())
            .then_some(dto.proxy_credential_ref),
        ssh_jump_credential_refs: hop_references(
            &dto.ssh_jump_credential_refs,
            "Invalid SSH hop credential references",
        )?,
        ssh_jump_private_key_refs: hop_references(
            &dto.ssh_jump_private_key_refs,
            "Invalid SSH inline key references",
        )?,
    };
    let configured_ssh = profile.configuration.ssh();
    let active_hops = configured_ssh
        .into_iter()
        .flat_map(|ssh| &ssh.options.jump_hosts)
        .filter(|hop| hop.authentication.uses_secret())
        .filter_map(|hop| hop.id.as_deref())
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>();
    profile
        .ssh_jump_credential_refs
        .retain(|id, _| active_hops.contains(id));
    let inline_hops = configured_ssh
        .into_iter()
        .flat_map(|ssh| &ssh.options.jump_hosts)
        .filter(|hop| {
            hop.authentication == choscordb_driver_api::SshJumpAuthentication::PublicKey
                && hop.identity_source == choscordb_driver_api::SshIdentitySource::Inline
        })
        .filter_map(|hop| hop.id.as_deref())
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>();
    profile
        .ssh_jump_private_key_refs
        .retain(|id, _| inline_hops.contains(id));
    let target_inline = configured_ssh.is_some_and(|ssh| {
        ssh.authentication == choscordb_driver_api::SshAuthentication::PublicKey
            && ssh.identity_source == choscordb_driver_api::SshIdentitySource::Inline
    });
    if !target_inline {
        profile.ssh_private_key_ref = None;
    }
    profile
        .validate()
        .map_err(|_| "Invalid connection".to_string())?;
    Ok(profile)
}
pub fn profile_list(engine: &mut BridgeEngine, token: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.profile_list(token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}
pub fn profile_save(engine: &mut BridgeEngine, dto: ffi::ProfileDto, token: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.profile_save(profile_for_save(dto)?, token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}
fn profile_for_save(
    mut dto: ffi::ProfileDto,
) -> std::result::Result<choscordb_core::ConnectionProfile, String> {
    dto.ssh_jump_credential_refs.clear();
    dto.ssh_private_key_ref.clear();
    dto.ssh_jump_private_key_refs.clear();
    profile(dto)
}
pub fn profile_duplicate(
    engine: &mut BridgeEngine,
    source: &str,
    name: &str,
    token: u64,
) -> ffi::Submit {
    let (id, name) = choscordb_core::profile_draft::duplicate_identity(name);
    submit_open(engine, |e| {
        e.profile_duplicate(source.into(), id, name, token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}
pub fn profile_delete(engine: &mut BridgeEngine, id: &str, token: u64) -> ffi::Submit {
    submit_open(engine, |e| {
        e.profile_delete(id.into(), token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}

pub fn profile_undo_delete(engine: &mut BridgeEngine, id: &str, token: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.profile_undo_delete(id.into(), token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}
pub fn profile_set_row_limit(
    engine: &mut BridgeEngine,
    id: &str,
    row_limit: u32,
    token: u64,
) -> ffi::Submit {
    submit_open(engine, |e| {
        e.profile_set_row_limit(id.into(), row_limit, token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}

pub fn profile_test(engine: &mut BridgeEngine, dto: ffi::ProfileDto, token: u64) -> ffi::Submit {
    profile_test_secret(engine, dto, "", false, token)
}
pub fn profile_connect(engine: &mut BridgeEngine, dto: ffi::ProfileDto) -> ffi::Submit {
    profile_connect_secret(engine, dto, "", false)
}
fn secret(password: &str, present: bool) -> std::result::Result<Option<Secret>, String> {
    if !present {
        return Ok(None);
    }
    if password.len() > 16 * 1024 {
        return Err("Credential exceeds the supported size".into());
    }
    Ok(Some(Secret::new(password)))
}
pub fn profile_save_secret(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    action: &str,
    password: &str,
    token: u64,
) -> ffi::Submit {
    profile_save_secrets(engine, dto, action, password, "keep", "", token)
}
fn credential_update(
    action: &str,
    value: &str,
) -> std::result::Result<choscordb_core::CredentialUpdate, String> {
    match action {
        "keep" => Ok(choscordb_core::CredentialUpdate::Keep),
        "clear" => Ok(choscordb_core::CredentialUpdate::Clear),
        "replace" => Ok(choscordb_core::CredentialUpdate::Replace(
            secret(value, true)?.expect("present secret"),
        )),
        _ => Err("Invalid credential update".into()),
    }
}
pub fn profile_save_secrets(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    database_action: &str,
    database_secret: &str,
    ssh_action: &str,
    ssh_secret: &str,
    token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        let updates = choscordb_core::CredentialUpdates {
            ssh_private_key: choscordb_core::CredentialUpdate::Keep,
            ssh_jump_private_keys: Default::default(),
            ssh_jumps: Default::default(),
            database: credential_update(database_action, database_secret)?,
            ssh: credential_update(ssh_action, ssh_secret)?,
            tls: choscordb_core::CredentialUpdate::Keep,
            proxy: choscordb_core::CredentialUpdate::Keep,
        };
        e.profile_save_with_secrets(profile_for_save(dto)?, updates, token)
            .map(|()| token)
            .map_err(|e| e.to_string())
    })
}
pub fn profile_test_secret(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    password: &str,
    has_password: bool,
    token: u64,
) -> ffi::Submit {
    profile_test_secrets(engine, dto, password, has_password, "", false, token)
}
pub fn profile_test_secrets(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    database_secret: &str,
    has_database_secret: bool,
    ssh_secret: &str,
    has_ssh_secret: bool,
    token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.test_profile_with_secrets(
            profile(dto)?,
            choscordb_core::ProfileSecrets {
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                database: secret(database_secret, has_database_secret)?,
                ssh: secret(ssh_secret, has_ssh_secret)?,
                tls: None,
                proxy: None,
            },
            token,
        )
        .map(|()| token)
        .map_err(|e| e.to_string())
    })
}
pub fn profile_connect_secret(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    password: &str,
    has_password: bool,
) -> ffi::Submit {
    profile_connect_secrets(engine, dto, password, has_password, "", false)
}
pub fn profile_connect_secrets(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    database_secret: &str,
    has_database_secret: bool,
    ssh_secret: &str,
    has_ssh_secret: bool,
) -> ffi::Submit {
    submit(engine, |e| {
        e.connect_profile_with_secrets(
            profile(dto)?,
            choscordb_core::ProfileSecrets {
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                database: secret(database_secret, has_database_secret)?,
                ssh: secret(ssh_secret, has_ssh_secret)?,
                tls: None,
                proxy: None,
            },
        )
        .map(pack)
        .map_err(|e| e.to_string())
    })
}

pub fn sql_highlight_spans(sql: &str, driver: &str) -> Vec<ffi::SqlHighlightSpanDto> {
    use choscordb_sql_language::HighlightKind;
    let (mut byte, mut utf16) = (0usize, 0usize);
    let mut advance = |to: usize| {
        utf16 += sql[byte..to].encode_utf16().count();
        byte = to;
        utf16 as u32
    };
    choscordb_sql_language::highlight(sql, sql_edit::sql_dialect(driver, ""))
        .into_iter()
        .map(|span| {
            let start = advance(span.range.start);
            let end = advance(span.range.end);
            ffi::SqlHighlightSpanDto {
                start,
                length: end - start,
                kind: match span.kind {
                    HighlightKind::Keyword => ffi::SqlHighlightKind::Keyword,
                    HighlightKind::String => ffi::SqlHighlightKind::String,
                    HighlightKind::Identifier => ffi::SqlHighlightKind::Identifier,
                    HighlightKind::Comment => ffi::SqlHighlightKind::Comment,
                    HighlightKind::Number => ffi::SqlHighlightKind::Number,
                },
            }
        })
        .collect()
}

pub fn sql_keyword_completions(prefix: &str, driver: &str) -> Vec<String> {
    if prefix.len() > 256 {
        return Vec::new();
    }
    choscordb_sql_language::completions(prefix, &[], 100, sql_edit::sql_dialect(driver, ""))
        .into_iter()
        .map(|c| c.insert_text)
        .collect()
}

impl Default for ffi::TextSearchField {
    fn default() -> Self {
        Self::General
    }
}
fn search_error_field(error: choscordb_sql_language::SearchError) -> ffi::TextSearchField {
    use choscordb_sql_language::SearchError;
    match error {
        SearchError::EmptyPattern | SearchError::PatternTooLarge => ffi::TextSearchField::Needle,
        SearchError::OutputTooLarge => ffi::TextSearchField::Replacement,
        _ => ffi::TextSearchField::General,
    }
}
pub fn text_pattern_usable(needle: &str) -> bool {
    choscordb_sql_language::pattern_usable(needle)
}
pub fn text_limits() -> ffi::TextLimitsDto {
    ffi::TextLimitsDto {
        max_document_bytes: choscordb_core::MAX_SQL_DOCUMENT_BYTES as u64,
        max_search_pattern_bytes: choscordb_sql_language::MAX_SEARCH_PATTERN_BYTES as u64,
    }
}
pub fn text_replacement_error(document_bytes: u64, removed_bytes: u64, added_bytes: u64) -> String {
    let size = |value: u64| usize::try_from(value).ok();
    let fits = match (size(document_bytes), size(removed_bytes), size(added_bytes)) {
        (Some(document), Some(removed), Some(added)) => {
            choscordb_sql_language::replacement_fits(document, removed, added)
        }
        _ => false,
    };
    if fits {
        String::new()
    } else {
        choscordb_sql_language::SearchError::OutputTooLarge.to_string()
    }
}
pub fn text_find(
    source: &str,
    needle: &str,
    start: u64,
    backwards: bool,
    case_sensitive: bool,
    whole_word: bool,
) -> ffi::TextMatchDto {
    let options = choscordb_sql_language::SearchOptions {
        case_sensitive,
        whole_word,
    };
    let result = usize::try_from(start)
        .map_err(|_| choscordb_sql_language::SearchError::InvalidOffset)
        .and_then(|offset| {
            choscordb_sql_language::find(source, needle, offset, backwards, options)
        });
    match result {
        Ok(Some(m)) => ffi::TextMatchDto {
            valid: true,
            found: true,
            wrapped: m.wrapped,
            start: m.start as u64,
            end: m.end as u64,
            ..Default::default()
        },
        Ok(None) => ffi::TextMatchDto {
            valid: true,
            ..Default::default()
        },
        Err(error) => ffi::TextMatchDto {
            error: error.to_string(),
            error_field: search_error_field(error),
            ..Default::default()
        },
    }
}
pub fn text_replace_all(
    source: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> ffi::TextReplacementDto {
    match choscordb_sql_language::replace_all(
        source,
        needle,
        replacement,
        choscordb_sql_language::SearchOptions {
            case_sensitive,
            whole_word,
        },
    ) {
        Ok(result) => ffi::TextReplacementDto {
            valid: true,
            text: result.text,
            count: result.count,
            ..Default::default()
        },
        Err(error) => ffi::TextReplacementDto {
            error: error.to_string(),
            error_field: search_error_field(error),
            ..Default::default()
        },
    }
}

pub fn list_databases(
    engine: &mut BridgeEngine,
    connection: u64,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.list_databases(unpack(connection), request_token)
            .map(|()| connection)
            .map_err(|e| e.to_string())
    })
}

pub fn profile_with_database(
    mut profile: ffi::ProfileDto,
    target: &str,
) -> ffi::ProfileDatabaseDto {
    use choscordb_driver_api::DatabaseTargetField;
    let rejected = |error: &str| ffi::ProfileDatabaseDto {
        error: error.into(),
        ..Default::default()
    };
    if target.is_empty() || target.contains('\0') {
        return rejected("Choose a database.");
    }
    match choscordb_driver_api::database_target_field(&profile.driver) {
        Some(DatabaseTargetField::Path) => profile.path = target.into(),
        Some(DatabaseTargetField::Database) => profile.database = target.into(),
        None => return rejected("This connection cannot switch databases."),
    }
    ffi::ProfileDatabaseDto {
        valid: true,
        profile,
        error: String::new(),
    }
}

pub fn object_ddl_request(
    engine: &mut BridgeEngine,
    connection: u64,
    object: &str,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.object_ddl_request(unpack(connection), ObjectId(object.into()), request_token)
            .map(|()| connection)
            .map_err(|e| e.to_string())
    })
}

fn object_data_time(
    mode: ffi::ObjectDataTimeMode,
    as_of: &str,
) -> std::result::Result<ObjectDataTime, String> {
    Ok(match mode {
        ffi::ObjectDataTimeMode::Current => ObjectDataTime::Current,
        ffi::ObjectDataTimeMode::AsOf => {
            ObjectDataTime::AsOf(HistoryTimestamp::parse(as_of).map_err(|error| error.message)?)
        }
        ffi::ObjectDataTimeMode::All => ObjectDataTime::All,
        _ => return Err("Unknown object data time mode".into()),
    })
}
pub fn open_object_data(
    engine: &mut BridgeEngine,
    connection: u64,
    object: &str,
    mode: ffi::ObjectDataTimeMode,
    as_of: &str,
    page_size: u32,
    timeout_ms: u64,
) -> ffi::Submit {
    submit_open(engine, |e| {
        e.open_object_data(
            unpack(connection),
            ObjectId(object.into()),
            object_data_time(mode, as_of)?,
            query_options(page_size, timeout_ms, false)?,
        )
        .map(pack)
        .map_err(|e| e.to_string())
    })
}
pub fn apply_reviewed_edits(
    engine: &mut BridgeEngine,
    reviewed: &RustReviewedEdits,
    connection: u64,
    revision: u64,
    profile_id: &str,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        let (batch, sql) = reviewed.approved(unpack(connection), revision)?;
        let history = choscordb_core::EditHistory {
            sql,
            profile_id: (!profile_id.is_empty()).then(|| profile_id.into()),
        };
        e.apply_edit_batch(unpack(connection), batch, Some(history), request_token)
            .map(|()| connection)
            .map_err(|error| error.to_string())
    })
}
pub fn edit_target_request(
    engine: &mut BridgeEngine,
    connection: u64,
    object: &str,
    mode: ffi::ObjectDataTimeMode,
    as_of: &str,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.edit_target_request(
            unpack(connection),
            ObjectId(object.into()),
            object_data_time(mode, as_of)?,
            request_token,
        )
        .map(|()| connection)
        .map_err(|error| error.to_string())
    })
}
pub fn edit_query_request(
    engine: &mut BridgeEngine,
    connection: u64,
    sql: &str,
    result_columns: Vec<String>,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.edit_query_request(
            unpack(connection),
            sql.into(),
            result_columns,
            request_token,
        )
        .map(|()| connection)
        .map_err(|error| error.to_string())
    })
}
pub fn result_cells_request(
    engine: &mut BridgeEngine,
    connection: u64,
    object: &str,
    sql: &str,
    result_columns: Vec<String>,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.result_cells_request(
            unpack(connection),
            (!object.is_empty()).then(|| ObjectId(object.into())),
            sql.into(),
            result_columns,
            request_token,
        )
        .map(|()| connection)
        .map_err(|error| error.to_string())
    })
}

pub fn next_result_set(engine: &mut BridgeEngine, query: u64) -> ffi::Submit {
    submit(engine, |e| {
        e.next_result_set(unpack(query))
            .map(pack)
            .map_err(|e| e.to_string())
    })
}
pub fn metadata_page_request(
    engine: &mut BridgeEngine,
    connection: u64,
    parent: &str,
    request_token: u64,
    offset: u64,
    fresh: bool,
) -> ffi::Submit {
    let load = if fresh {
        Engine::refresh_metadata_page
    } else {
        Engine::load_metadata_page
    };
    submit(engine, |e| {
        load(
            e,
            unpack(connection),
            (!parent.is_empty()).then(|| ObjectId(parent.into())),
            request_token,
            offset,
            choscordb_core::METADATA_PAGE_SIZE,
        )
        .map(|_| connection)
        .map_err(|e| e.to_string())
    })
}

pub fn refresh_sql_mode(
    engine: &mut BridgeEngine,
    connection: u64,
    request_token: u64,
) -> ffi::Submit {
    submit(engine, |e| {
        e.refresh_sql_mode(unpack(connection), request_token)
            .map(|_| connection)
            .map_err(|e| e.to_string())
    })
}

struct ProtectedCredentials {
    save_credentials: bool,
    ssh_hops: Vec<ProtectedSshHop>,
    ssh_private_key: zeroize::Zeroizing<String>,
    ssh_private_key_action: String,
    has_ssh_private_key: bool,
    database: zeroize::Zeroizing<String>,
    ssh: zeroize::Zeroizing<String>,
    tls: zeroize::Zeroizing<String>,
    proxy: zeroize::Zeroizing<String>,
    database_action: String,
    ssh_action: String,
    tls_action: String,
    proxy_action: String,
    has_database: bool,
    has_ssh: bool,
    has_tls: bool,
    has_proxy: bool,
}
struct ProtectedSshHop {
    id: String,
    secret: zeroize::Zeroizing<String>,
    action: String,
    has_secret: bool,
    private_key: zeroize::Zeroizing<String>,
    private_key_action: String,
    has_private_key: bool,
}
impl From<ffi::ProfileCredentialsDto> for ProtectedCredentials {
    fn from(value: ffi::ProfileCredentialsDto) -> Self {
        Self {
            save_credentials: value.save_credentials,
            ssh_hops: value
                .ssh_hops
                .into_iter()
                .map(|hop| ProtectedSshHop {
                    id: hop.id,
                    secret: zeroize::Zeroizing::new(hop.secret),
                    action: hop.action,
                    has_secret: hop.has_secret,
                    private_key: zeroize::Zeroizing::new(hop.private_key),
                    private_key_action: hop.private_key_action,
                    has_private_key: hop.has_private_key,
                })
                .collect(),
            database: zeroize::Zeroizing::new(value.database),
            ssh: zeroize::Zeroizing::new(value.ssh),
            ssh_private_key: zeroize::Zeroizing::new(value.ssh_private_key),
            ssh_private_key_action: value.ssh_private_key_action,
            has_ssh_private_key: value.has_ssh_private_key,
            tls: zeroize::Zeroizing::new(value.tls),
            proxy: zeroize::Zeroizing::new(value.proxy),
            database_action: value.database_action,
            ssh_action: value.ssh_action,
            tls_action: value.tls_action,
            proxy_action: value.proxy_action,
            has_database: value.has_database,
            has_ssh: value.has_ssh,
            has_tls: value.has_tls,
            has_proxy: value.has_proxy,
        }
    }
}
fn owned_secret(
    value: zeroize::Zeroizing<String>,
    present: bool,
) -> std::result::Result<Option<Secret>, String> {
    owned_secret_with_limit(value, present, 16 * 1024)
}
fn owned_private_key_secret(
    value: zeroize::Zeroizing<String>,
    present: bool,
) -> std::result::Result<Option<Secret>, String> {
    owned_secret_with_limit(value, present, choscordb_credentials::MAX_SECRET_BYTES)
}
fn owned_secret_with_limit(
    mut value: zeroize::Zeroizing<String>,
    present: bool,
    limit: usize,
) -> std::result::Result<Option<Secret>, String> {
    if !present {
        return Ok(None);
    }
    if value.len() > limit {
        return Err("Credential exceeds the supported size".into());
    }
    Ok(Some(Secret::new(std::mem::take(&mut *value))))
}
fn owned_update(
    action: &str,
    value: zeroize::Zeroizing<String>,
) -> std::result::Result<choscordb_core::CredentialUpdate, String> {
    use choscordb_core::CredentialUpdate;
    match action {
        "" | "keep" => Ok(CredentialUpdate::Keep),
        "clear" => Ok(CredentialUpdate::Clear),
        "replace" => Ok(CredentialUpdate::Replace(
            owned_secret(value, true)?.expect("present secret"),
        )),
        _ => Err("Invalid credential update".into()),
    }
}
fn owned_private_key_update(
    action: &str,
    value: zeroize::Zeroizing<String>,
) -> std::result::Result<choscordb_core::CredentialUpdate, String> {
    use choscordb_core::CredentialUpdate;
    match action {
        "" | "keep" => Ok(CredentialUpdate::Keep),
        "clear" => Ok(CredentialUpdate::Clear),
        "replace" => Ok(CredentialUpdate::Replace(
            owned_private_key_secret(value, true)?.expect("present private key"),
        )),
        _ => Err("Invalid credential update".into()),
    }
}
fn hop_updates(hops: Vec<ProtectedSshHop>) -> std::result::Result<HopUpdates, String> {
    if hops.len() > 5 {
        return Err("Too many SSH hop credentials".into());
    }
    let mut updates = std::collections::BTreeMap::new();
    let mut key_updates = std::collections::BTreeMap::new();
    for hop in hops {
        let update = owned_update(&hop.action, hop.secret)?;
        let key_update = owned_private_key_update(&hop.private_key_action, hop.private_key)?;
        if updates.insert(hop.id.clone(), update).is_some() {
            return Err("Duplicate SSH hop credential".into());
        }
        key_updates.insert(hop.id, key_update);
    }
    Ok((updates, key_updates))
}
type HopUpdates = (
    std::collections::BTreeMap<String, choscordb_core::CredentialUpdate>,
    std::collections::BTreeMap<String, choscordb_core::CredentialUpdate>,
);
fn hop_secrets(hops: Vec<ProtectedSshHop>) -> std::result::Result<HopSecrets, String> {
    if hops.len() > 5 {
        return Err("Too many SSH hop credentials".into());
    }
    let mut secrets = std::collections::BTreeMap::new();
    let mut keys = std::collections::BTreeMap::new();
    let mut ids = std::collections::BTreeSet::new();
    for hop in hops {
        if !ids.insert(hop.id.clone()) {
            return Err("Duplicate SSH hop credential".into());
        }
        if let Some(secret) = owned_secret(hop.secret, hop.has_secret)? {
            secrets.insert(hop.id.clone(), secret);
        }
        if let Some(key) = owned_private_key_secret(hop.private_key, hop.has_private_key)? {
            keys.insert(hop.id, key);
        }
    }
    Ok((secrets, keys))
}
type HopSecrets = (
    std::collections::BTreeMap<String, Secret>,
    std::collections::BTreeMap<String, Secret>,
);
pub fn profile_save_credentials(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    credentials: ffi::ProfileCredentialsDto,
    token: u64,
) -> ffi::Submit {
    let credentials = ProtectedCredentials::from(credentials);
    submit_open(engine, |e| {
        let (ssh_jumps, ssh_jump_private_keys) = hop_updates(credentials.ssh_hops)?;
        let updates = choscordb_core::CredentialUpdates {
            ssh_private_key: owned_private_key_update(
                &credentials.ssh_private_key_action,
                credentials.ssh_private_key,
            )?,
            ssh_jump_private_keys,
            ssh_jumps,
            database: owned_update(&credentials.database_action, credentials.database)?,
            ssh: owned_update(&credentials.ssh_action, credentials.ssh)?,
            tls: owned_update(&credentials.tls_action, credentials.tls)?,
            proxy: owned_update(&credentials.proxy_action, credentials.proxy)?,
        };
        e.profile_save_with_credential_policy(
            profile(dto)?,
            updates,
            credentials.save_credentials,
            token,
        )
        .map(|()| token)
        .map_err(|e| e.to_string())
    })
}
pub fn profile_test_credentials(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    credentials: ffi::ProfileCredentialsDto,
    token: u64,
) -> ffi::Submit {
    let credentials = ProtectedCredentials::from(credentials);
    submit(engine, |e| {
        let (ssh_jumps, ssh_jump_private_keys) = hop_secrets(credentials.ssh_hops)?;
        let secrets = choscordb_core::ProfileSecrets {
            ssh_private_key: owned_private_key_secret(
                credentials.ssh_private_key,
                credentials.has_ssh_private_key,
            )?,
            ssh_jump_private_keys,
            ssh_jumps,
            database: owned_secret(credentials.database, credentials.has_database)?,
            ssh: owned_secret(credentials.ssh, credentials.has_ssh)?,
            tls: owned_secret(credentials.tls, credentials.has_tls)?,
            proxy: owned_secret(credentials.proxy, credentials.has_proxy)?,
        };
        let session_timeout = (dto.session_connection_timeout_seconds != 0)
            .then_some(dto.session_connection_timeout_seconds);
        e.test_profile_with_secrets(
            profile_with_session_timeout(dto, session_timeout)?,
            secrets,
            token,
        )
        .map(|()| token)
        .map_err(|e| e.to_string())
    })
}
pub fn profile_connect_credentials(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    credentials: ffi::ProfileCredentialsDto,
) -> ffi::Submit {
    let credentials = ProtectedCredentials::from(credentials);
    submit_connection(engine, |e| {
        let (profile, secrets) = profile_request(dto, credentials)?;
        e.connect_profile_with_secrets(profile, secrets)
            .map(pack)
            .map_err(|e| e.to_string())
    })
}

pub fn profile_connect_saving_password(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    credentials: ffi::ProfileCredentialsDto,
    token: u64,
) -> ffi::Submit {
    let credentials = ProtectedCredentials::from(credentials);
    submit_connection(engine, |e| {
        let (profile, secrets) = profile_request(dto, credentials)?;
        e.connect_profile_saving_password(profile, secrets, token)
            .map(pack)
            .map_err(|e| e.to_string())
    })
}

fn profile_request(
    dto: ffi::ProfileDto,
    credentials: ProtectedCredentials,
) -> std::result::Result<
    (
        choscordb_core::ConnectionProfile,
        choscordb_core::ProfileSecrets,
    ),
    String,
> {
    let (ssh_jumps, ssh_jump_private_keys) = hop_secrets(credentials.ssh_hops)?;
    let secrets = choscordb_core::ProfileSecrets {
        ssh_private_key: owned_private_key_secret(
            credentials.ssh_private_key,
            credentials.has_ssh_private_key,
        )?,
        ssh_jump_private_keys,
        ssh_jumps,
        database: owned_secret(credentials.database, credentials.has_database)?,
        ssh: owned_secret(credentials.ssh, credentials.has_ssh)?,
        tls: owned_secret(credentials.tls, credentials.has_tls)?,
        proxy: owned_secret(credentials.proxy, credentials.has_proxy)?,
    };
    let session_timeout = (dto.session_connection_timeout_seconds != 0)
        .then_some(dto.session_connection_timeout_seconds);
    Ok((profile_with_session_timeout(dto, session_timeout)?, secrets))
}

pub fn switch_database(
    engine: &mut BridgeEngine,
    connection: u64,
    dto: ffi::ProfileDto,
    credentials: ffi::ProfileCredentialsDto,
    request_token: u64,
) -> ffi::Submit {
    let credentials = ProtectedCredentials::from(credentials);
    submit(engine, |e| {
        let id = unpack(connection);
        let submitted = if !dto.id.is_empty() {
            let (profile, secrets) = profile_request(dto, credentials)?;
            e.switch_profile_database(id, profile, secrets, request_token)
        } else if choscordb_driver_api::database_target_field(&dto.driver)
            == Some(choscordb_driver_api::DatabaseTargetField::Path)
        {
            let options = ConnectionOptions::Sqlite {
                path: dto.path.into(),
                read_only: dto.read_only,
            };
            e.switch_database(id, options, request_token)
        } else {
            return Err("This connection cannot switch databases.".into());
        };
        submitted.map(|()| connection).map_err(|e| e.to_string())
    })
}

pub fn profile_inspect_ssh_host_keys(
    engine: &mut BridgeEngine,
    dto: ffi::ProfileDto,
    credentials: ffi::ProfileCredentialsDto,
    target_kind: &str,
    target_id: &str,
    target_index: u32,
    token: u64,
) -> ffi::Submit {
    let credentials = ProtectedCredentials::from(credentials);
    submit_open(engine, |e| {
        let target = match target_kind {
            "target" => choscordb_driver_api::SshHostKeyTarget::Target,
            "jump" => choscordb_driver_api::SshHostKeyTarget::Jump(target_id.into()),
            "jump_index" => choscordb_driver_api::SshHostKeyTarget::JumpIndex(
                usize::try_from(target_index).map_err(|_| "Invalid SSH hop index")?,
            ),
            _ => return Err("Invalid SSH host key target".into()),
        };
        if credentials.has_database
            || credentials.has_ssh
            || credentials.has_ssh_private_key
            || credentials.has_tls
            || credentials.has_proxy
            || !credentials.database.is_empty()
            || !credentials.ssh.is_empty()
            || !credentials.ssh_private_key.is_empty()
            || !credentials.tls.is_empty()
            || !credentials.proxy.is_empty()
        {
            return Err("SSH host inspection accepts only preceding-hop credentials".into());
        }
        let (ssh_jumps, ssh_jump_private_keys) = hop_secrets(credentials.ssh_hops)?;
        let secrets = choscordb_core::ProfileSecrets {
            ssh_jumps,
            ssh_jump_private_keys,
            ..Default::default()
        };
        e.inspect_profile_ssh_host_keys(profile(dto)?, secrets, target, token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}

pub fn profile_secret_max_bytes() -> u32 {
    choscordb_core::profile_draft::MAX_FORM_SECRET_BYTES as u32
}
pub fn ssh_private_key_text_error(text: &str) -> String {
    choscordb_core::profile_draft::private_key_text_error(text)
        .unwrap_or_default()
        .into()
}
pub fn ssh_known_hosts_path_note() -> String {
    choscordb_driver_api::KNOWN_HOSTS_PATH_NOTE.into()
}
pub fn ssh_default_known_hosts_path() -> String {
    choscordb_driver_api::default_known_hosts_path(std::env::home_dir().as_deref())
        .unwrap_or_default()
}
pub fn ssh_known_hosts_path_error(path: &str) -> String {
    match choscordb_driver_api::known_hosts_path(path, std::env::home_dir().as_deref()) {
        Ok(_) => String::new(),
        Err(error) => error.message,
    }
}

pub fn approve_ssh_host_key(
    engine: &mut BridgeEngine,
    candidate_json: &str,
    expected_sha256: &str,
    known_hosts_path: &str,
    token: u64,
) -> ffi::Submit {
    submit_open(engine, |e| {
        if candidate_json.len() > 32 * 1024 || expected_sha256.len() > 128 {
            return Err("Invalid SSH host key approval".into());
        }
        let known_hosts = choscordb_driver_api::known_hosts_path(
            known_hosts_path,
            std::env::home_dir().as_deref(),
        )
        .map_err(|error| error.message)?;
        let candidate: choscordb_driver_api::SshHostKeyCandidate =
            serde_json::from_str(candidate_json).map_err(|_| "Invalid SSH host key candidate")?;
        e.approve_ssh_host_key(candidate, expected_sha256.into(), known_hosts, token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}

impl Default for ffi::ObjectGraphDto {
    fn default() -> Self {
        Self {
            availability: ffi::GraphAvailabilityDto::Available,
            reason: String::new(),
            warnings: Vec::new(),
            tables: Vec::new(),
            edges: Vec::new(),
            related: Vec::new(),
            related_state: ffi::PanelStateDto::Idle,
            related_detail: String::new(),
        }
    }
}

pub fn profile_proxy_needs_password_policy(driver: &str, options: &str) -> bool {
    choscordb_driver_api::profile_proxy_needs_password(driver, options)
}

pub fn explain(
    engine: &mut BridgeEngine,
    connection: u64,
    driver: &str,
    statement: &str,
    request_token: u64,
) -> ffi::Submit {
    let driver = choscordb_core::PlanSource::from_id(driver)
        .ok_or_else(|| "This connection cannot explain statements.".to_owned());
    submit(engine, |e| {
        e.explain(unpack(connection), driver?, statement, request_token)
            .map(|()| connection)
    })
}

impl Default for ffi::GraphAvailabilityDto {
    fn default() -> Self {
        Self::Unavailable
    }
}
