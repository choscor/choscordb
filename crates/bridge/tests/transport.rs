use choscordb_bridge::*;
fn await_event(engine: &mut BridgeEngine, kind: &str) -> ffi::BridgeEvent {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        for event in drain_events(engine) {
            if event.kind == kind {
                return event;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("missing {kind}")
}
#[test]
fn typed_transport_connects_and_streams_sqlite_without_json() {
    let mut engine = new_engine();
    assert!(initialization_error(&engine).is_empty());
    let connection = connect_sqlite(&mut engine, ":memory:", false);
    assert!(connection.accepted, "{}", connection.error);
    assert_eq!(await_event(&mut engine, "connected").id, connection.id);
    let query = execute(
        &mut engine,
        connection.id,
        "SELECT NULL, '', 42, x'00ff'",
        1000,
        0,
    );
    assert!(query.accepted, "{}", query.error);
    let schema = await_event(&mut engine, "schema");
    assert_eq!(schema.columns.len(), 4);
    assert!(fetch_page(&mut engine, query.id).accepted);
    let page = await_event(&mut engine, "page");
    assert_eq!(page.row_count, 1);
    assert_eq!(page.column_count, 4);
    assert!(page.cells[0].kind == ffi::CellKindDto::Null);
    assert!(page.cells[1].kind == ffi::CellKindDto::Text);
    assert_eq!(page.cells[2].integer, 42);
    assert_eq!(page.cells[3].bytes, vec![0, 255]);
    let filterable: Vec<_> = page
        .cells
        .iter()
        .map(|cell| cell.foreign_key_filterable)
        .collect();
    assert_eq!(filterable, [false, true, true, false]);
    assert!(shutdown(&mut engine).accepted);
}

#[test]
fn result_view_commands_transport_typed_filters_sort_pages_and_clear() {
    let mut engine = new_engine();
    let connection = connect_sqlite(&mut engine, ":memory:", false);
    assert!(connection.accepted, "{}", connection.error);
    await_event(&mut engine, "connected");
    let query = execute(
        &mut engine,
        connection.id,
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x<206) SELECT CASE WHEN x=206 THEN NULL ELSE printf('row%03d',206-x) END, x FROM c",
        100,
        0,
    );
    assert!(query.accepted, "{}", query.error);
    await_event(&mut engine, "schema");
    let applied = apply_result_view(
        &mut engine,
        query.id,
        vec![ffi::ResultFilterDto {
            column: 1,
            operation: "greater_than".into(),
            value_kind: "integer".into(),
            value: "100".into(),
        }],
        vec![ffi::ResultSortDto {
            column: 0,
            direction: "ascending".into(),
        }],
    );
    assert!(applied.accepted, "{}", applied.error);
    assert_eq!(
        await_event(&mut engine, "result_view_applied").result_view_rows,
        106
    );
    assert!(fetch_page_at(&mut engine, query.id, 1).accepted);
    let page = await_event(&mut engine, "stored_page");
    assert_eq!(page.first_row, 100);
    assert_eq!(page.cells[0].text, "row101");
    assert!(page.cells[10].kind == ffi::CellKindDto::Null);
    assert!(clear_result_view(&mut engine, query.id).accepted);
    assert_eq!(
        await_event(&mut engine, "result_view_applied").result_view_rows,
        206
    );

    let invalid = apply_result_view(
        &mut engine,
        query.id,
        vec![ffi::ResultFilterDto {
            column: 0,
            operation: "regex".into(),
            value_kind: "text".into(),
            value: ".*".into(),
        }],
        vec![],
    );
    assert!(!invalid.accepted);

    let split_character = apply_result_view(
        &mut engine,
        query.id,
        vec![ffi::ResultFilterDto {
            column: 0,
            operation: "equals".into(),
            value_kind: "binary".into(),
            value: "a\u{e9}b".into(),
        }],
        vec![],
    );
    assert!(!split_character.accepted);
    assert_eq!(
        split_character.error,
        "Invalid hexadecimal binary filter value"
    );
}
#[test]
fn invalid_inputs_return_outcomes_and_utf8_ranges_remain_bytes() {
    let mut engine = new_engine();
    assert!(!execute(&mut engine, u64::MAX, "SELECT 1", 1, 0).accepted);
    let result = sql_execution_range(
        "SELECT 'é'; SELECT 2",
        15,
        0,
        0,
        ffi::ExecutionScope::Current,
        "sqlite",
        "",
    );
    assert!(result.valid);
    assert_eq!(result.start, 13);
    assert!(
        sql_execution_range(
            "DELETE FROM users",
            0,
            0,
            0,
            ffi::ExecutionScope::Current,
            "sqlite",
            ""
        )
        .confirmation_required
    );
}

#[test]
fn run_all_covers_every_statement_and_confirms_destructive_ones() {
    let sql = "SELECT 1; DROP TABLE t;";
    let current = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::Current, "sqlite", "");
    assert!(current.valid);
    assert_eq!((current.start, current.end), (0, 9));
    assert!(!current.confirmation_required);
    let all = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::All, "sqlite", "");
    assert!(all.valid);
    assert_eq!((all.start, all.end), (0, sql.len() as u64));
    assert!(all.confirmation_required);
    let selected = sql_execution_range(sql, 0, 0, 9, ffi::ExecutionScope::All, "sqlite", "");
    assert_eq!((selected.start, selected.end), (0, 9));
    assert!(!sql_execution_range("  ", 0, 0, 0, ffi::ExecutionScope::All, "sqlite", "").valid);
    let mysql = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::All, "mysql", "");
    assert_eq!((mysql.start, mysql.end), (0, sql.len() as u64));
}

#[test]
fn event_drain_is_bounded_during_burst() {
    let mut engine = new_engine();
    let c = connect_sqlite(&mut engine, ":memory:", false);
    assert!(c.accepted);
    await_event(&mut engine, "connected");
    for _ in 0..40 {
        assert!(execute(&mut engine, c.id, "SELECT 1", 1000, 0).accepted);
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut sizes = Vec::new();
    for _ in 0..100 {
        sizes.push(drain_events(&mut engine).len());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(sizes.iter().all(|&n| n <= EVENT_DRAIN_BUDGET), "{sizes:?}");
    assert!(sizes.iter().any(|&n| n > 1), "{sizes:?}");
}

#[test]
fn each_wake_brings_the_reader_to_the_events_without_polling() {
    let (finished, done) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut engine = new_engine();
        let waiter = event_waiter(&engine);
        let connection = connect_sqlite(&mut engine, ":memory:", false);
        assert!(connection.accepted);
        let await_wake = |engine: &mut BridgeEngine, kind: &str| {
            while wait_for_events(&waiter) {
                if let Some(event) = drain_events(engine)
                    .into_iter()
                    .find(|event| event.kind == kind)
                {
                    return event;
                }
            }
            panic!("the wait ended before {kind}")
        };
        await_wake(&mut engine, "connected");
        assert!(metadata_request(&mut engine, connection.id, "", 7).accepted);
        let metadata = await_wake(&mut engine, "metadata");
        assert_eq!(metadata.request_token, 7);
        stop_waiting(&waiter);
        assert!(!wait_for_events(&waiter));
        finished.send(()).unwrap();
    });
    done.recv_timeout(std::time::Duration::from_secs(30))
        .expect("each queued event must wake the reader");
    reader.join().unwrap();
}

#[test]
fn metadata_tokens_survive_success_and_failure() {
    let mut engine = new_engine();
    let connection = connect_sqlite(&mut engine, ":memory:", false);
    assert!(connection.accepted);
    await_event(&mut engine, "connected");
    assert!(metadata_request(&mut engine, connection.id, "", 42).accepted);
    let success = await_event(&mut engine, "metadata");
    assert_eq!(success.request_token, 42);
    assert_eq!(success.objects.len(), 1);
    assert!(metadata_request(&mut engine, connection.id, "invalid object id", 43).accepted);
    let failure = await_event(&mut engine, "metadata_failed");
    assert_eq!(failure.request_token, 43);
    assert_eq!(failure.parent, "invalid object id");
    assert!(!failure.error.is_empty());
}

#[test]
fn object_graph_transport_preserves_structured_identity_and_request_token() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("graph.sqlite");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE parent(id INTEGER PRIMARY KEY); CREATE TABLE child(id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));").unwrap();
    drop(db);
    let mut engine = new_engine();
    let connection = connect_sqlite(&mut engine, path.to_str().unwrap(), false);
    assert!(connection.accepted);
    await_event(&mut engine, "connected");
    let object = r#"["main","parent"]"#;
    assert!(object_graph_request(&mut engine, connection.id, object, 73).accepted);
    let event = await_event(&mut engine, "object_graph");
    assert_eq!(event.request_token, 73);
    assert_eq!(event.object, object);
    let graph = event.graph;
    assert!(graph.availability == ffi::GraphAvailabilityDto::Available);
    assert_eq!(graph.tables.len(), 2);
    assert_eq!(graph.edges.len(), 1);
    let edge = &graph.edges[0];
    assert!(graph.tables.iter().any(|table| table.id == edge.source_id));
    assert!(graph.tables.iter().any(|table| table.id == edge.target_id));
    let parent = graph
        .tables
        .iter()
        .find(|table| table.id == object)
        .unwrap();
    assert_eq!(parent.columns[0].name, "id");
    assert!(parent.columns[0].primary_key);

    assert_eq!(graph.edges[0].source_columns, ["parent_id"]);
    assert_eq!(graph.edges[0].target_columns, ["id"]);
    assert!(object_graph_request(&mut engine, connection.id, "bad id", 74).accepted);
    let failed = await_event(&mut engine, "object_graph_failed");
    assert_eq!(failed.request_token, 74);
    assert_eq!(failed.object, "bad id");
}

#[test]
fn transfer_leases_remain_accounted_until_explicit_release() {
    let mut engine = new_engine();
    let c = connect_sqlite(&mut engine, ":memory:", false);
    assert!(c.accepted);
    await_event(&mut engine, "connected");
    let q = execute(&mut engine, c.id, "SELECT 42", 1000, 0);
    assert!(q.accepted);
    let schema = await_event(&mut engine, "schema");
    assert!(
        schema.has_lease,
        "schema allocations need a transferred reservation"
    );
    assert!(shrink_page_lease(&mut engine, schema.lease_id, 1024).accepted);
    assert!(fetch_page_at(&mut engine, q.id, 0).accepted);
    let page = await_event(&mut engine, "stored_page");
    assert!(page.has_lease);
    let before = memory_usage(&engine).used_bytes;
    assert!(before >= page.reserved_bytes);
    let page_lease = page.lease_id;
    drop(page);
    assert_eq!(
        memory_usage(&engine).used_bytes,
        before,
        "dropping CXX DTO does not release a pinned Qt page"
    );
    assert!(shrink_page_lease(&mut engine, page_lease, 4096).accepted);
    assert!(memory_usage(&engine).used_bytes < before);
    assert!(!shrink_page_lease(&mut engine, page_lease, u64::MAX).accepted);
    assert!(release_page_lease(&mut engine, page_lease).accepted);
    assert!(
        !release_page_lease(&mut engine, page_lease).accepted,
        "stale lease must not release a reused slot"
    );
    assert!(release_page_lease(&mut engine, schema.lease_id).accepted);
}

#[test]
fn deferred_chunks_transport_bytes_offsets_errors_and_leases() {
    let mut engine = new_engine();
    let c = connect_sqlite(&mut engine, ":memory:", false);
    assert!(c.accepted);
    await_event(&mut engine, "connected");
    let q = execute(&mut engine, c.id, "SELECT zeroblob(200000)", 1000, 0);
    assert!(q.accepted);
    let schema = await_event(&mut engine, "schema");
    assert!(release_page_lease(&mut engine, schema.lease_id).accepted);
    assert!(fetch_page_at(&mut engine, q.id, 0).accepted);
    let page = await_event(&mut engine, "stored_page");
    let handle = page.cells[0].handle;
    let page_lease = page.lease_id;
    drop(page);
    assert!(release_page_lease(&mut engine, page_lease).accepted);
    assert!(load_value_chunk(&mut engine, q.id, handle, 123, 1024).accepted);
    let chunk = await_event(&mut engine, "value_chunk");
    assert_eq!(chunk.id, q.id);
    assert_eq!(chunk.value_handle, handle);
    assert_eq!(chunk.chunk_offset, 123);
    assert_eq!(chunk.total_bytes, 200000);
    assert_eq!(chunk.chunk_kind, "binary");
    assert_eq!(chunk.chunk_bytes, vec![0; 1024]);
    assert!(chunk.has_lease);
    assert!(memory_usage(&engine).used_bytes >= chunk.reserved_bytes);
    let lease = chunk.lease_id;
    drop(chunk);
    assert!(release_page_lease(&mut engine, lease).accepted);
    assert!(load_value_chunk(&mut engine, q.id, handle, 200001, 1024).accepted);
    let failure = await_event(&mut engine, "value_chunk_failed");
    assert_eq!(failure.id, q.id);
    assert_eq!(failure.value_handle, handle);
    assert_eq!(failure.chunk_offset, 200001);
    assert!(!failure.error.is_empty());
    assert!(!failure.has_lease);
}

#[test]
fn export_transport_publishes_original_rows_and_retires_handle() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("result.csv");
    let mut engine = new_engine();
    let c = connect_sqlite(&mut engine, ":memory:", false);
    assert!(c.accepted);
    await_event(&mut engine, "connected");
    let q = execute(
        &mut engine,
        c.id,
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<1001) SELECT x FROM n",
        1000,
        0,
    );
    assert!(q.accepted);
    let schema = await_event(&mut engine, "schema");
    assert!(release_page_lease(&mut engine, schema.lease_id).accepted);
    assert!(fetch_page_at(&mut engine, q.id, 0).accepted);
    let page = await_event(&mut engine, "stored_page");
    assert!(release_page_lease(&mut engine, page.lease_id).accepted);
    let job = start_result_export(
        &mut engine,
        q.id,
        destination.to_str().unwrap(),
        "csv",
        vec![],
        "sqlite",
    );
    assert!(job.accepted, "{}", job.error);
    let done = await_event(&mut engine, "export_finished");
    assert_eq!(done.id, job.id);
    assert_eq!(done.query_id, q.id);
    assert_eq!(done.exported_rows, 1001);
    let contents = std::fs::read_to_string(&destination).unwrap();
    assert_eq!(done.exported_bytes, contents.len() as u64);
    assert_eq!(contents.lines().count(), 1002);
    assert!(contents.starts_with("\"x\"\r\n\"1\"\r\n"));
    assert!(contents.ends_with("\"1001\"\r\n"));
    assert!(!cancel_export(&mut engine, job.id).accepted);
}

#[test]
fn saved_profile_transport_persists_and_tests_without_creating_session() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("metadata.sqlite");
    let path = path.to_str().unwrap();
    {
        let mut engine = new_engine_with_storage(path);
        let dto = ffi::ProfileDto {
            id: "local".into(),
            name: "Local SQLite".into(),
            group_id: "group".into(),
            driver: "sqlite".into(),
            path: ":memory:".into(),
            ..Default::default()
        };
        assert!(profile_save(&mut engine, dto, 42).accepted);
        let saved = await_event(&mut engine, "profile_saved");
        assert_eq!(saved.request_token, 42);
        assert_eq!(saved.profiles[0].id, "local");
        assert_eq!(saved.profiles[0].group_id, "group");
    }
    let mut engine = new_engine_with_storage(path);
    assert!(profile_list(&mut engine, 43).accepted);
    let mut list = await_event(&mut engine, "profiles");
    assert_eq!(list.request_token, 43);
    assert_eq!(list.profiles.len(), 1);
    let profile = list.profiles.pop().unwrap();
    assert!(profile_test(&mut engine, profile, 44).accepted);
    assert_eq!(await_event(&mut engine, "profile_tested").request_token, 44);
    assert!(profile_duplicate(&mut engine, "local", "Local", 45).accepted);
    let copy = await_event(&mut engine, "profile_saved").profiles.remove(0);
    assert_eq!(copy.name, "Local copy");
    assert!(!copy.id.is_empty() && copy.id != "local");
    assert!(profile_delete(&mut engine, &copy.id, 46).accepted);
    assert_eq!(
        await_event(&mut engine, "profile_deleted").profile_id,
        copy.id
    );
}

#[test]
fn unavailable_credential_store_keeps_saved_profile_and_redacts_secret() {
    fn draft(name: &str) -> ffi::ProfileDto {
        ffi::ProfileDto {
            id: "pg".into(),
            name: name.into(),
            driver: "postgres".into(),
            host: "localhost".into(),
            port: 5432,
            database: "app".into(),
            user: "user".into(),
            tls: "verify_full".into(),
            ..Default::default()
        }
    }
    let mut engine = new_engine();
    assert!(profile_save(&mut engine, draft("Original"), 10).accepted);
    await_event(&mut engine, "profile_saved");
    assert!(
        profile_save_secret(
            &mut engine,
            draft("Changed"),
            "replace",
            "private-test-secret",
            11
        )
        .accepted
    );
    let failure = await_event(&mut engine, "profile_failed");
    assert_eq!(failure.request_token, 11);
    assert!(failure.error.contains("unavailable"));
    assert!(!failure.error.contains("private-test-secret"));
    assert!(profile_list(&mut engine, 12).accepted);
    let profiles = await_event(&mut engine, "profiles");
    assert_eq!(profiles.profiles.len(), 1);
    assert_eq!(profiles.profiles[0].name, "Original");
    assert!(profiles.profiles[0].credential_ref.is_empty());
}

#[test]
fn unavailable_credential_store_redacts_ssh_secret() {
    let mut engine = new_engine();
    let dto = ffi::ProfileDto {
        id: "ssh-secret".into(),
        name: "SSH secret".into(),
        driver: "postgres".into(),
        host: "db.internal".into(),
        port: 5432,
        database: "app".into(),
        user: "user".into(),
        tls: "verify_full".into(),
        ssh_enabled: true,
        ssh_host: "bastion.example".into(),
        ssh_port: 22,
        ssh_user: "operator".into(),
        ssh_authentication: "password".into(),
        ..Default::default()
    };
    assert!(
        profile_save_secrets(
            &mut engine,
            dto,
            "keep",
            "",
            "replace",
            "ssh-private-marker",
            19,
        )
        .accepted
    );
    let failure = await_event(&mut engine, "profile_failed");
    assert!(failure.error.contains("unavailable"));
    assert!(!failure.error.contains("ssh-private-marker"));
}

#[test]
fn recovery_transport_preserves_typed_documents_and_policy_without_connecting() {
    let mut engine = new_engine();
    let document = ffi::EditorDocumentDto {
        id: "tab-1".into(),
        title: "Recovered SQL".into(),
        sql: "SELECT '🦀é';".into(),
        sql_stored: false,
        has_profile: true,
        profile_id: "saved-profile".into(),
        has_file: true,
        file_path: "/missing/query.sql".into(),
        cursor_offset: 14,
        selection_anchor: 8,
        modified: true,
    };
    let tab = ffi::WorkspaceTabDto {
        document,
        ..Default::default()
    };
    assert!(workspace_tabs_save(&mut engine, vec![tab], 0, 700).accepted);
    assert_eq!(
        await_event(&mut engine, "workspace_saved").request_token,
        700
    );
    assert!(workspace_tabs_restore(&mut engine, 701).accepted);
    let restored = await_event(&mut engine, "workspace_tabs_restored");
    assert_eq!(restored.request_token, 701);
    assert_eq!(restored.workspace_tabs.len(), 1);
    assert!(!restored.workspace_tabs[0].is_object);
    let d = &restored.workspace_tabs[0].document;
    assert_eq!(d.sql, "SELECT '🦀é';");
    assert_eq!((d.cursor_offset, d.selection_anchor), (14, 8));
    assert!(d.has_profile && d.has_file && d.modified);
    assert_eq!(d.profile_id, "saved-profile");
    assert_eq!(d.file_path, "/missing/query.sql");
    assert!(history_policy_get(&mut engine, 702).accepted);
    let policy = await_event(&mut engine, "history_policy").history_policy;
    assert!(policy.enabled);
    assert_eq!((policy.max_age_days, policy.max_records), (90, 10_000));
    assert!(
        history_policy_set(
            &mut engine,
            ffi::HistoryPolicyDto {
                enabled: false,
                ..policy
            },
            703
        )
        .accepted
    );
    assert!(
        !await_event(&mut engine, "history_policy")
            .history_policy
            .enabled
    );
    assert!(history_list(&mut engine, 100, 0, 704).accepted);
    assert!(
        await_event(&mut engine, "history_listed")
            .history
            .is_empty()
    );
    assert!(history_clear(&mut engine, 705).accepted);
    assert_eq!(
        await_event(&mut engine, "history_cleared").request_token,
        705
    );
    assert!(drain_events(&mut engine).is_empty());
}
#[test]
fn history_search_transport_returns_correlated_bounded_results() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("history-search.sqlite");
    let mut engine = new_engine_with_storage(path.to_str().unwrap());
    assert!(history_list(&mut engine, 1, 0, 769).accepted);
    assert_eq!(
        await_event(&mut engine, "history_listed").request_token,
        769
    );
    let db = rusqlite::Connection::open(path).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    for index in 0..1030 {
        let sql = if index == 1 {
            "SELECT 'LiTeRaL_%'".to_owned()
        } else {
            format!("SELECT {index}")
        };
        let id = format!("saved-{index}");
        let entry = serde_json::json!({"id":id,"profile_id":null,"sql":sql,"timestamp":now + index,"duration_ms":0,"status":"completed","row_count":null});
        db.execute(
            "INSERT INTO query_history(id,timestamp,data) VALUES (?1,?2,?3)",
            rusqlite::params![id, now + index, entry.to_string()],
        )
        .unwrap();
    }
    assert!(history_search(&mut engine, "literal_%", 10, 0, 770).accepted);
    let first = await_event(&mut engine, "history_searched");
    assert_eq!(first.request_token, 770);
    assert!(first.history.is_empty());
    assert!(first.history_incomplete);
    assert_eq!(first.history_next_offset, 7);
    assert!(history_search(&mut engine, "literal_%", 10, first.history_next_offset, 773).accepted);
    let found = await_event(&mut engine, "history_searched");
    assert_eq!(found.request_token, 773);
    assert_eq!(found.history.len(), 1);
    assert_eq!(found.history[0].id, "saved-1");
    assert_eq!(found.history[0].sql, "SELECT 'LiTeRaL_%'");
    assert!(!found.history_incomplete);
    assert!(!history_search(&mut engine, "x", 101, 0, 771).accepted);
    assert!(!history_search(&mut engine, &"x".repeat(1025), 10, 0, 772).accepted);
}
#[test]
fn mixed_workspace_transport_preserves_order_active_and_object_pane() {
    let mut engine = new_engine();
    let sql = ffi::WorkspaceTabDto {
        document: ffi::EditorDocumentDto {
            id: "draft".into(),
            title: "Draft".into(),
            sql: "SELECT 7".into(),
            cursor_offset: 8,
            selection_anchor: 8,
            modified: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let object = ffi::WorkspaceTabDto {
        is_object: true,
        profile_id: "profile".into(),
        object_type: "table".into(),
        object_id: "public.orders".into(),
        label: "orders".into(),
        pane: 3,
        ..Default::default()
    };
    assert!(workspace_tabs_save(&mut engine, vec![object, sql], 0, 901).accepted);
    assert_eq!(
        await_event(&mut engine, "workspace_saved").request_token,
        901
    );
    assert!(workspace_tabs_restore(&mut engine, 902).accepted);
    let restored = await_event(&mut engine, "workspace_tabs_restored");
    assert_eq!(restored.active_tab, 0);
    assert_eq!(restored.workspace_tabs.len(), 2);
    assert!(restored.workspace_tabs[0].is_object);
    assert_eq!(restored.workspace_tabs[0].object_id, "public.orders");
    assert_eq!(restored.workspace_tabs[0].pane, 3);
    assert_eq!(restored.workspace_tabs[1].document.sql, "SELECT 7");
}

#[test]
fn appearance_transport_preserves_typed_values_missing_and_reset() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("appearance.sqlite");
    let mut engine = new_engine_with_storage(path.to_str().unwrap());

    assert!(appearance_layout_get(&mut engine, 900).accepted);
    let missing = await_event(&mut engine, "appearance_layout");
    assert_eq!(missing.request_token, 900);
    assert!(!missing.has_appearance);
    assert_eq!(missing.appearance_layout.version, 2);
    assert_eq!(missing.appearance_layout.theme, "system");
    assert_eq!(missing.appearance_layout.width, 1280);
    assert_eq!(missing.appearance_layout.height, 900);

    let expected = ffi::AppearanceLayoutDto {
        version: 2,
        theme: "dark".into(),
        navigator_width: 312,
        editor_results_split: 575,
        history_height: 244,
        navigator_visible: false,
        history_visible: true,
        sidebar_tab: 2,
        result_column_names: vec!["customer_name".into(), String::new()],
        result_column_widths: vec![240, 120],
        x: -720,
        y: 48,
        width: 1440,
        height: 960,
        maximized: false,
        has_screen_name: true,
        screen_name: "Left display".into(),
    };
    assert!(appearance_layout_set(&mut engine, expected, 901).accepted);
    let saved = await_event(&mut engine, "appearance_layout");
    assert_eq!(saved.request_token, 901);
    assert!(saved.has_appearance);
    assert_eq!(saved.appearance_layout.theme, "dark");
    assert_eq!(saved.appearance_layout.navigator_width, 312);
    assert_eq!(saved.appearance_layout.editor_results_split, 575);
    assert_eq!(saved.appearance_layout.x, -720);
    assert_eq!(saved.appearance_layout.screen_name, "Left display");
    assert!(!saved.appearance_layout.navigator_visible);
    assert_eq!(saved.appearance_layout.sidebar_tab, 2);
    assert_eq!(
        saved.appearance_layout.result_column_names,
        vec!["customer_name".to_owned()]
    );
    assert_eq!(saved.appearance_layout.result_column_widths, vec![240]);
    let mismatched_widths = ffi::AppearanceLayoutDto {
        version: 2,
        theme: "dark".into(),
        navigator_width: 312,
        editor_results_split: 575,
        history_height: 244,
        result_column_names: vec!["id".into()],
        width: 1440,
        height: 960,
        ..Default::default()
    };
    assert!(!appearance_layout_set(&mut engine, mismatched_widths, 905).accepted);
    let unknown_tab = ffi::AppearanceLayoutDto {
        version: 2,
        theme: "dark".into(),
        navigator_width: 312,
        editor_results_split: 575,
        history_height: 244,
        sidebar_tab: 3,
        width: 1440,
        height: 960,
        ..Default::default()
    };
    assert!(!appearance_layout_set(&mut engine, unknown_tab, 904).accepted);

    let invalid = ffi::AppearanceLayoutDto {
        version: 2,
        theme: "sepia".into(),
        ..Default::default()
    };
    assert!(!appearance_layout_set(&mut engine, invalid, 902).accepted);
    assert!(appearance_layout_reset(&mut engine, 903).accepted);
    let reset = await_event(&mut engine, "appearance_layout");
    assert_eq!(reset.request_token, 903);
    assert!(!reset.has_appearance);
}

#[test]
fn appearance_corruption_is_user_visible_and_reset_releases_the_queue() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("appearance-corrupt.sqlite");
    let mut initialized = new_engine_with_storage(path.to_str().unwrap());
    assert!(appearance_layout_get(&mut initialized, 909).accepted);
    await_event(&mut initialized, "appearance_layout");
    drop(initialized);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "INSERT INTO appearance_layout(singleton,value) VALUES (1,?1)",
        ["{private malformed appearance"],
    )
    .unwrap();
    drop(db);

    let mut engine = new_engine_with_storage(path.to_str().unwrap());
    assert!(appearance_layout_get(&mut engine, 910).accepted);
    let failed = await_event(&mut engine, "recovery_failed");
    assert_eq!(failed.request_token, 910);
    assert_eq!(failed.error_kind, "InvalidInput");
    assert!(failed.error.contains("corrupt"));
    assert!(!failed.error.contains("private"));
    assert!(appearance_layout_reset(&mut engine, 911).accepted);
    let reset = await_event(&mut engine, "appearance_layout");
    assert_eq!(reset.request_token, 911);
    assert!(!reset.has_appearance);
}

#[test]
fn recovery_transport_rejects_invalid_offsets_and_retention_without_losing_snapshot() {
    let mut engine = new_engine();
    let bad = ffi::EditorDocumentDto {
        id: "bad".into(),
        title: "SQL".into(),
        sql: "é".into(),
        cursor_offset: 1,
        ..Default::default()
    };
    let bad = ffi::WorkspaceTabDto {
        document: bad,
        ..Default::default()
    };
    assert!(!workspace_tabs_save(&mut engine, vec![bad], 0, 800).accepted);
    assert!(!history_policy_set(&mut engine, ffi::HistoryPolicyDto::default(), 801).accepted);
    assert!(!history_list(&mut engine, 1001, 0, 802).accepted);
    assert!(workspace_tabs_restore(&mut engine, 803).accepted);
    let restored = await_event(&mut engine, "workspace_tabs_restored");
    assert_eq!(restored.request_token, 803);
    assert!(restored.workspace_tabs.is_empty());
}

#[test]
fn keyword_completion_is_bounded_and_uses_shared_catalog() {
    assert_eq!(sql_keyword_completions("sel", "sqlite"), vec!["SELECT"]);
    assert!(sql_keyword_completions(&"a".repeat(257), "sqlite").is_empty());
    let all = sql_keyword_completions("", "sqlite");
    assert!(all.contains(&"ROLLBACK".to_string()));
    assert!(all.len() <= 100);
}

#[test]
fn search_transport_preserves_byte_ranges_literal_replacement_and_errors() {
    let found = text_find("é cat βcat", "cat", 0, false, false, true);
    assert!(found.valid && found.found && !found.wrapped);
    assert_eq!((found.start, found.end), (3, 6));
    let previous = text_find("é cat βcat", "cat", 0, true, false, true);
    assert!(previous.valid && previous.found && previous.wrapped);
    assert_eq!((previous.start, previous.end), (3, 6));
    let invalid = text_find("é cat", "cat", 1, false, false, false);
    assert!(!invalid.valid && !invalid.error.is_empty());
    let replaced = text_replace_all("é cat cat", "cat", "$1", false, false);
    assert!(replaced.valid);
    assert_eq!(replaced.count, 2);
    assert_eq!(replaced.text, "é $1 $1");
}

#[test]
fn ddl_requests_correlate_success_and_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inspect.sqlite");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE t(x TEXT DEFAULT 'one')")
        .unwrap();
    drop(db);
    let mut engine = new_engine();
    let connection = connect_sqlite(&mut engine, path.to_str().unwrap(), false);
    await_event(&mut engine, "connected");
    assert!(object_ddl_request(&mut engine, connection.id, r#"["main","t"]"#, 81).accepted);
    let ddl = await_event(&mut engine, "ddl");
    assert_eq!(ddl.request_token, 81);
    assert_eq!(ddl.object, r#"["main","t"]"#);
    assert!(ddl.ddl.contains("DEFAULT 'one'"));
    assert!(object_ddl_request(&mut engine, connection.id, r#"["main","missing"]"#, 82).accepted);
    let failure = await_event(&mut engine, "ddl_failed");
    assert_eq!(failure.request_token, 82);
    assert_eq!(failure.object, r#"["main","missing"]"#);
    assert!(!failure.error.is_empty());
}

#[test]
fn postgres_ssh_profile_survives_save_reload_and_duplicate() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ssh.sqlite");
    let path = path.to_str().unwrap();
    {
        let mut engine = new_engine_with_storage(path);
        let profile = ffi::ProfileDto {
            id: "ssh".into(),
            name: "SSH database".into(),
            driver: "postgres".into(),
            host: "db.internal".into(),
            port: 5433,
            database: "app".into(),
            user: "dbuser".into(),
            tls: "verify_full".into(),
            ssh_enabled: true,
            ssh_host: "bastion.example".into(),
            ssh_port: 2222,
            ssh_user: "operator".into(),
            ssh_authentication: "password".into(),
            ssh_identity_file: "".into(),
            ..Default::default()
        };
        assert!(profile_save(&mut engine, profile, 80).accepted);
        let saved = await_event(&mut engine, "profile_saved");
        assert!(saved.profiles[0].ssh_enabled);
    }
    let mut engine = new_engine_with_storage(path);
    assert!(profile_duplicate(&mut engine, "ssh", "Copy", 81).accepted);
    let saved = await_event(&mut engine, "profile_saved");
    let profile = &saved.profiles[0];
    assert!(profile.ssh_enabled);
    assert_eq!(profile.ssh_host, "bastion.example");
    assert_eq!(profile.ssh_port, 2222);
    assert_eq!(profile.ssh_user, "operator");
    assert_eq!(profile.ssh_authentication, "password");
    assert!(profile.ssh_identity_file.is_empty());
    assert_eq!(profile.host, "db.internal");
    assert_eq!(profile.port, 5433);
}

#[test]
fn mysql_profile_roundtrips_and_dispatches_to_registered_driver() {
    let mut engine = new_engine();
    let dto = ffi::ProfileDto {
        id: "mysql".into(),
        name: "Inventory".into(),
        driver: "mysql".into(),
        host: "127.0.0.1".into(),
        port: 1,
        database: "inventory".into(),
        user: "reader".into(),
        tls: "verify_full".into(),
        root_certificate: "/ca.pem".into(),
        ..Default::default()
    };
    let saved = profile_save(&mut engine, dto, 901);
    assert!(saved.accepted, "{}", saved.error);
    let event = await_event(&mut engine, "profile_saved");
    let dto = event.profiles.into_iter().next().unwrap();
    assert_eq!(
        (
            &*dto.driver,
            &*dto.database,
            &*dto.user,
            &*dto.tls,
            &*dto.root_certificate
        ),
        ("mysql", "inventory", "reader", "verify_full", "/ca.pem")
    );
    assert_eq!(dto.port, 1);
    let tested = profile_test(&mut engine, dto, 902);
    assert!(tested.accepted, "{}", tested.error);
    assert_eq!(
        await_event(&mut engine, "profile_failed").request_token,
        902
    );
}

#[test]
fn mysql_bridge_rejects_invalid_ssh_and_invalid_tls() {
    for (tls, ssh_enabled) in [("unsupported", false), ("verify_full", true)] {
        let mut engine = new_engine();
        let result = profile_save(
            &mut engine,
            ffi::ProfileDto {
                id: "mysql".into(),
                name: "MySQL".into(),
                driver: "mysql".into(),
                host: "db.example".into(),
                port: 3306,
                database: "app".into(),
                user: "reader".into(),
                tls: tls.into(),
                ssh_enabled,
                ..Default::default()
            },
            1,
        );
        assert!(!result.accepted);
    }
}

#[test]
fn mysql_sql_ranges_keep_escaped_quote_and_hash_comment_in_statement() {
    let sql = "SELECT 'it\\'s; intact'; # comment;\nDELETE FROM items";
    let selected = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::Current, "MySQL", "");
    assert!(selected.valid);
    assert_eq!(
        &sql[selected.start as usize..selected.end as usize],
        "SELECT 'it\\'s; intact';"
    );
    assert!(selected.confirmation_required);
    assert!(
        !sql_execution_range(
            "SELECT 1",
            0,
            0,
            0,
            ffi::ExecutionScope::Current,
            "mysql",
            ""
        )
        .confirmation_required
    );
    let selected = sql_execution_range(
        sql,
        sql.len() as u64,
        0,
        0,
        ffi::ExecutionScope::Current,
        "mysql",
        "",
    );
    assert!(selected.valid);
    assert!(selected.confirmation_required);
}

#[test]
fn mariadb_executable_comments_need_confirmation_only_on_mariadb_connections() {
    let sql = "/*M!100000 DROP TABLE t */";
    let mariadb = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::Current, "mariadb", "");
    assert!(mariadb.valid);
    assert_eq!(mariadb.end as usize, sql.len());
    assert!(mariadb.confirmation_required);
    assert!(!sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::Current, "mysql", "").valid);
    let quoted = "SELECT \"a\" # note;\nFROM dual;";
    let ansi = sql_execution_range(
        quoted,
        0,
        0,
        0,
        ffi::ExecutionScope::Current,
        "mariadb",
        "ANSI_QUOTES",
    );
    assert_eq!(ansi.end as usize, quoted.len());
}

#[test]
fn execution_ranges_follow_the_connection_dialect() {
    let sql = "SELECT 1 # note;\nFROM dual; SELECT 2;";
    let mysql = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::Current, "mysql", "");
    assert!(mysql.valid);
    assert_eq!(
        &sql[mysql.start as usize..mysql.end as usize],
        "SELECT 1 # note;\nFROM dual;"
    );
    let sqlite = sql_execution_range(sql, 0, 0, 0, ffi::ExecutionScope::Current, "sqlite", "");
    assert!(sqlite.valid);
    assert_eq!(
        &sql[sqlite.start as usize..sqlite.end as usize],
        "SELECT 1 # note;"
    );
}

#[test]
fn export_dialect_rejects_unknown_names() {
    let mut engine = new_engine();
    let result = start_result_export(
        &mut engine,
        0,
        "/unused",
        "sql",
        vec!["items".into()],
        "unknown",
    );
    assert!(!result.accepted);
    assert_eq!(result.error, "Choose a supported SQL dialect.");
}

#[test]
fn mysql_sql_mode_crosses_editor_bridge() {
    let sql = "SELECT 'a\\'; SELECT 2;";
    let default = sql_execution_range(sql, 16, 0, 0, ffi::ExecutionScope::Current, "mysql", "");
    let mode = sql_execution_range(
        sql,
        16,
        0,
        0,
        ffi::ExecutionScope::Current,
        "mysql",
        "NO_BACKSLASH_ESCAPES",
    );
    assert!(mode.valid);
    assert_eq!(&sql[mode.start as usize..mode.end as usize], "SELECT 2;");
    assert!(!default.valid || default.start != mode.start || default.end != mode.end);
}

#[test]
fn mysql_bridge_preserves_ssh_profile() {
    let directory = tempfile::tempdir().unwrap();
    let mut engine =
        new_engine_with_storage(directory.path().join("mysql-ssh.db").to_str().unwrap());
    assert!(
        profile_save(
            &mut engine,
            ffi::ProfileDto {
                id: "mysql-ssh".into(),
                name: "MySQL over SSH".into(),
                driver: "mysql".into(),
                host: "database.internal".into(),
                port: 3306,
                database: "inventory".into(),
                user: "reader".into(),
                tls: "verify_full".into(),
                ssh_enabled: true,
                ssh_host: "bastion.example".into(),
                ssh_port: 2222,
                ssh_user: "tunnel".into(),
                ssh_identity_file: "/keys/mysql".into(),
                ..Default::default()
            },
            701
        )
        .accepted
    );
    let saved = await_event(&mut engine, "profile_saved");
    assert!(saved.profiles[0].ssh_enabled);
    assert_eq!(saved.profiles[0].ssh_host, "bastion.example");
    assert_eq!(saved.profiles[0].host, "database.internal");
    assert_eq!(saved.profiles[0].tls, "verify_full");
}

#[test]
fn result_filters_accept_sql_patterns_and_literal_lists() {
    let mut engine = new_engine();
    let connection = connect_sqlite(&mut engine, ":memory:", false);
    await_event(&mut engine, "connected");
    let query = execute(
        &mut engine,
        connection.id,
        "SELECT 1 AS id, 'Alice' AS name UNION ALL SELECT 2, 'Bob' UNION ALL SELECT 3, 'Al_bert' UNION ALL SELECT 4, NULL",
        100,
        0,
    );
    await_event(&mut engine, "schema");
    for (operation, column, kind, value, expected) in [
        ("like", 1, "text", "Al%", 2),
        ("not_like", 1, "text", "Al%", 1),
        ("like", 1, "text", "B_b", 1),
        ("in", 0, "integer", "1, 3", 2),
        ("in", 1, "text", "'Bob', 'Nobody'", 1),
        (
            "sql",
            99,
            "text",
            "id >= 2 AND (name LIKE 'Al%' OR name IS NULL)",
            2,
        ),
        ("sql", 99, "text", "name = 'Alice' OR id IN (2, 4)", 3),
    ] {
        let applied = apply_result_view(
            &mut engine,
            query.id,
            vec![ffi::ResultFilterDto {
                column,
                operation: operation.into(),
                value_kind: kind.into(),
                value: value.into(),
            }],
            vec![],
        );
        assert!(applied.accepted, "{operation}: {}", applied.error);
        assert_eq!(
            await_event(&mut engine, "result_view_applied").result_view_rows,
            expected,
            "{operation}: {value}"
        );
    }
    assert!(shutdown(&mut engine).accepted);
}

#[test]
fn sql_highlight_spans_use_utf16_offsets_for_qt_text() {
    let spans = sql_highlight_spans("SELECT 'é', 1 -- 😀\nNULL", "sqlite");
    let found: Vec<_> = spans.iter().map(|s| (s.start, s.length, s.kind)).collect();
    assert_eq!(
        found,
        [
            (0, 6, ffi::SqlHighlightKind::Keyword),
            (7, 3, ffi::SqlHighlightKind::String),
            (12, 1, ffi::SqlHighlightKind::Number),
            (14, 5, ffi::SqlHighlightKind::Comment),
            (20, 4, ffi::SqlHighlightKind::Keyword),
        ]
    );
}

#[test]
fn text_finder_returns_case_folded_byte_ranges_across_sources() {
    let finder = text_finder("sElEcT é");
    let ranges = |source| -> Vec<_> {
        text_finder_find_all(&finder, source, 5)
            .iter()
            .map(|range| (range.start, range.end))
            .collect()
    };
    assert_eq!(ranges("SELECT é; select É"), [(0, 9), (11, 20)]);
    assert_eq!(ranges("x select é"), [(2, 11)]);
    assert!(text_finder_find_all(&text_finder(""), "abc", 5).is_empty());
}

#[test]
fn execution_rejects_a_timeout_above_the_query_preference_limit() {
    let mut engine = new_engine();
    let connection = connect_sqlite(&mut engine, ":memory:", false);
    await_event(&mut engine, "connected");
    let limit_ms = u64::from(query_preference_limits().max_timeout_seconds) * 1000;
    let rejected = execute_with_profile(
        &mut engine,
        connection.id,
        "SELECT 1",
        100,
        limit_ms + 1,
        "",
    );
    assert!(!rejected.accepted);
    assert!(rejected.error.contains("timeout"), "{}", rejected.error);
    let accepted = execute_with_profile(&mut engine, connection.id, "SELECT 1", 100, limit_ms, "");
    assert!(accepted.accepted, "{}", accepted.error);
}

#[test]
fn new_history_retention_uses_the_storage_default() {
    let policy = history_policy_default();
    assert!(policy.enabled);
    assert_eq!((policy.max_age_days, policy.max_records), (90, 10_000));
}

#[test]
fn search_errors_name_the_input_they_belong_to() {
    let pattern = "x".repeat(16 * 1024 + 1);
    let found = text_find("x", &pattern, 0, false, false, false);
    assert!(!found.valid);
    assert_eq!(found.error_field, ffi::TextSearchField::Needle);
    let empty = text_replace_all("x", "", "y", false, false);
    assert_eq!(empty.error_field, ffi::TextSearchField::Needle);
    let limits = text_limits();
    let replacement = "y".repeat(limits.max_document_bytes as usize);
    let grown = text_replace_all("xx", "x", &replacement, false, false);
    assert_eq!(grown.error_field, ffi::TextSearchField::Replacement);
    assert_eq!(limits.max_document_bytes, 16 * 1024 * 1024);
    assert_eq!(limits.max_search_pattern_bytes, 16 * 1024);
    assert!(text_replacement_error(limits.max_document_bytes, 1, 1).is_empty());
    assert!(text_replacement_error(limits.max_document_bytes, 1, 2).contains("16 MiB"));
}

#[test]
fn value_chunks_are_bounded_by_the_driver_window() {
    assert_eq!(value_chunk_max_bytes(), 64 * 1024);
}

#[test]
fn grid_cell_policies_cover_every_kind_in_order() {
    let policies = grid_cell_kind_policies();
    let kinds: Vec<_> = policies.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            ffi::GridCellKind::Value,
            ffi::GridCellKind::Binary,
            ffi::GridCellKind::Deferred,
            ffi::GridCellKind::FallbackText,
            ffi::GridCellKind::Unavailable,
        ]
    );
    assert!(policies[0].inline_editable && !policies[1].inline_editable);
    assert!(policies[4].blocks_row_delete);
    assert!(grid_row_insert_error_policy(9_999).is_empty());
    assert!(!grid_row_insert_error_policy(10_000).is_empty());
}

#[test]
fn object_kind_policy_crosses_the_bridge() {
    let table = object_kind_traits_policy("table");
    assert!(table.relation && table.opens_object_tab && table.has_detail_pane);
    assert_eq!(table.detail_pane, 5);
    assert!(!object_kind_traits_policy("view").has_detail_pane);
    assert!(!sidebar_child_visible_policy("table", "index"));
    assert!(object_kind_traits_policy("schema").search_descends);
    let mut search = navigator_filter_search("orders");
    let node = |kind: &str, has_more| ffi::NavigatorSearchNodeDto {
        kind: kind.into(),
        name: "orders".into(),
        qualified_name: String::new(),
        error: String::new(),
        loading: false,
        has_more,
        resumed: false,
    };
    let visit = navigator_search_visit(&mut search, &node("schema", true));
    assert!(visit.matches && visit.step == ffi::NavigatorStepDto::Load);
    let visit = navigator_search_visit(&mut search, &node("function", true));
    assert!(visit.matches && visit.step == ffi::NavigatorStepDto::Skip);
    assert!(object_action_unavailable_reason("drop", "sqlite", "view", "").is_empty());
    assert!(object_action_unavailable_reason("rename", "sqlite", "view", "").contains("SQLite"));
}

#[test]
fn result_views_share_the_rust_result_budget() {
    assert_eq!(result_view_byte_budget(), 64 * 1024 * 1024);
    assert!(page_lease_fits(1256, 1000));
    assert!(!page_lease_fits(1255, 1000));
}

#[test]
fn desktop_cadences_come_from_their_owning_crates() {
    assert_eq!(update_check_interval_seconds(), 24 * 60 * 60);
    assert_eq!(diagnostics_memory_sample_interval_seconds(), 60);
    assert_eq!(diagnostics_export_destination("report"), "report.zip");
}

#[test]
fn query_presentation_and_transition_are_typed() {
    let failed = query_presentation(ffi::QueryStateDto::Failed, "syntax error");
    assert!(failed.tone == ffi::ToneDto::Error);
    assert!(failed.pane == ffi::PaneDto::Messages);
    assert!(!failed.has_toast);
    assert_eq!(failed.message, "Failed. Retry the query.");
    let running = query_presentation(ffi::QueryStateDto::Running, "");
    assert!(running.busy && running.tone == ffi::ToneDto::Neutral);
    let kept = query_transition(ffi::QueryStateDto::Failed, ffi::QueryEventDto::Disconnect);
    assert!(kept.allowed && kept.state == ffi::QueryStateDto::Failed);
    let ready = query_transition(
        ffi::QueryStateDto::Connecting,
        ffi::QueryEventDto::SessionReady,
    );
    assert!(ready.allowed && ready.state == ffi::QueryStateDto::Idle);
    let illegal = query_transition(ffi::QueryStateDto::Idle, ffi::QueryEventDto::CancelSettled);
    assert!(!illegal.allowed);
    assert_eq!(
        illegal.error,
        "CancelSettled is not a valid event in the Idle state"
    );
    let unknown = query_transition(
        ffi::QueryStateDto { repr: 200 },
        ffi::QueryEventDto::Connect,
    );
    assert!(!unknown.allowed);
    assert_eq!(unknown.error, "Unknown query state 200.");
}

#[test]
fn a_failed_panel_shows_its_error_only_in_the_placeholder() {
    let failed = panel_presentation(
        ffi::PanelKindDto::SavedSql,
        ffi::PanelStateDto::Failed,
        "permission denied",
    );
    assert!(failed.body == ffi::BodyDto::FailedPlaceholder);
    assert!(!failed.has_toast);
    assert_eq!(
        failed.message,
        "Could not load saved queries: permission denied. Refresh to retry."
    );
    let missed = panel_transition(ffi::PanelStateDto::Ready, ffi::PanelEventDto::FilterMissed);
    assert!(missed.allowed && missed.state == ffi::PanelStateDto::NoMatch);
    let testing = profile_test_presentation(ffi::ProfileTestStateDto::Testing, "");
    assert!(testing.busy && testing.tone == ffi::ToneDto::Neutral);
    let cancelled = export_transition(ffi::ExportStateDto::Running, ffi::ExportEventDto::Cancel);
    assert!(cancelled.allowed && cancelled.state == ffi::ExportStateDto::Cancelling);
    assert!(export_presentation(ffi::ExportStateDto::Succeeded, "").tone == ffi::ToneDto::Success);
}

#[test]
fn updater_state_crosses_the_bridge() {
    let mut flow = update_flow_new();
    let checking = update_flow_step(&mut flow, ffi::UpdateFlowEventDto::Check);
    assert!(checking.allowed && checking.state == ffi::UpdaterStateDto::Checking);
    assert!(update_flow_step(&mut flow, ffi::UpdateFlowEventDto::Found).allowed);
    let refused = update_flow_step(&mut flow, ffi::UpdateFlowEventDto::Install);
    assert!(!refused.allowed && !refused.error.is_empty());
    assert!(update_flow_download(&mut flow, "2.0.0").allowed);
    assert_eq!(
        update_flow_downloaded(&mut flow, true, false),
        ffi::UpdateDownloadEndDto::Ready
    );
    let ready = update_flow_step(&mut flow, ffi::UpdateFlowEventDto::AskToInstall);
    assert!(ready.allowed && ready.staged && ready.state == ffi::UpdaterStateDto::ReadyToInstall);
    assert_eq!(update_flow_baseline(&flow, "1.0.0"), "2.0.0");
    let failed = updater_presentation(ffi::UpdaterStateDto::Failed, "feed signature is invalid");
    assert_eq!(
        failed.message,
        "Update failed: feed signature is invalid. Retry."
    );
}

#[test]
fn grid_edit_state_crosses_the_bridge() {
    let pending = ffi::GridEditStateDto {
        edits: ffi::EditPhaseDto::Pending,
        transaction: ffi::TransactionPhaseDto::Inactive,
    };
    let planning = grid_edit_transition(pending, ffi::GridEditEventDto::Plan);
    assert!(planning.allowed);
    assert!(planning.state.edits == ffi::EditPhaseDto::Planning);
    assert!(grid_edit_presentation(planning.state, "").busy);
    let illegal = grid_edit_transition(pending, ffi::GridEditEventDto::Applied);
    assert!(!illegal.allowed);
    assert!(illegal.state.edits == ffi::EditPhaseDto::Pending);
    let failed = grid_edit_presentation(
        ffi::GridEditStateDto {
            edits: ffi::EditPhaseDto::Failed,
            transaction: ffi::TransactionPhaseDto::Inactive,
        },
        "constraint failed",
    );
    assert!(failed.tone == ffi::ToneDto::Error);
    assert_eq!(
        failed.message,
        "Could not apply the grid changes: constraint failed. Correct the changes, then apply them again."
    );
}

#[test]
fn row_status_policy_carries_kind_retry_and_message() {
    let failed = row_status_policy(ffi::RowStatusCauseDto::ChildrenFailed, "timeout");
    assert!(failed.kind == ffi::RowStatusKindDto::Failed);
    assert!(failed.retry == ffi::RowRetryDto::Refresh);
    assert_eq!(
        failed.message,
        "Could not load children: timeout. Refresh to retry."
    );
    let pending = row_status_policy(ffi::RowStatusCauseDto::Connecting, "");
    assert!(pending.kind == ffi::RowStatusKindDto::Loading);
    assert!(pending.retry == ffi::RowRetryDto::None);
    let missing = row_status_policy(ffi::RowStatusCauseDto::ObjectUnavailable, "");
    assert!(missing.kind == ffi::RowStatusKindDto::Unavailable);
    let saved = row_status_policy(ffi::RowStatusCauseDto::ChildrenCachedFailed, "timeout");
    assert!(saved.kind == ffi::RowStatusKindDto::Failed);
    assert!(saved.message.starts_with("Showing saved children."));
    assert_eq!(panel_notice_milliseconds(), 6_000);
    assert_eq!(filter_delay_milliseconds(), 150);
    assert_eq!(layout_save_delay_milliseconds(), 300);
    assert_eq!(tab_count_sample_milliseconds(), 1_000);
    assert_eq!(recovery_save_delay_milliseconds(), 350);
    assert_eq!(completion_delay_milliseconds(), 60);
    assert_eq!(json_menu_retry_milliseconds(), 20);
    assert_eq!(trust_validity_poll_milliseconds(), 50);
    assert_eq!(update_progress_poll_milliseconds(), 50);
    assert_eq!(update_startup_check_delay_milliseconds(), 5_000);
    assert_eq!(signal_coalesce_milliseconds(), 200);
    assert_eq!(startup_poll_milliseconds(), 10);
    assert_eq!(run_clock_milliseconds(), 1_000);
    assert_eq!(recent_history_rows(), 50);
    assert_eq!(
        recovery_hint_text(ffi::RecoveryHintDto::RefineOrRetry),
        "Refine the text or retry."
    );
    assert_eq!(
        recovery_hint_text(ffi::RecoveryHintDto::RetryRecovery),
        "Retry recovery or close without saving."
    );
}

#[test]
fn open_transactions_explain_which_actions_wait_for_commit() {
    let open = transaction_guard_policy(true);
    assert!(open.apply_edits.contains("before applying grid changes"));
    let idle = transaction_guard_policy(false);
    assert!(idle.apply_edits.is_empty());
}

#[test]
fn the_undo_of_applied_changes_crosses_the_bridge_with_its_refusal() {
    let live = ffi::AppliedChangesDto {
        shown: true,
        connected: true,
        ..Default::default()
    };
    let free = grid_undo_rule(live);
    assert!(free.offered && free.refusal.is_empty());
    let staged = grid_undo_rule(ffi::AppliedChangesDto {
        staged: true,
        ..live
    });
    assert!(!staged.offered);
    assert_eq!(
        staged.refusal,
        "Apply or discard the staged changes, then undo."
    );
    let transaction = grid_undo_rule(ffi::AppliedChangesDto {
        transaction_active: true,
        ..live
    });
    assert!(transaction.offered);
    assert_eq!(
        transaction.refusal,
        transaction_guard_policy(true).apply_edits
    );
}

#[test]
fn list_filters_match_labels_through_the_core_filter() {
    let filter = text_filter_query(" Order ");
    assert!(!text_filter_blank(&filter));
    assert!(text_filter_accepts(&filter, "customer_ORDERS"));
    assert!(!text_filter_accepts(&filter, "customers"));
    assert!(text_filter_blank(&text_filter_query("  ")));
}

#[test]
fn profile_forms_follow_the_driver() {
    let mysql = profile_driver_form("mysql");
    assert!(mysql.server && mysql.user_optional && mysql.database_help.contains("no database"));
    let sqlite = profile_driver_form("sqlite");
    assert!(!sqlite.server && !sqlite.user_optional);
    assert!(mysql.connect_by.is_empty() && !mysql.database_required);
    let oracle = profile_driver_form("oracle");
    assert!(oracle.server && !oracle.user_optional && oracle.database_required);
    assert!(oracle.database_help.is_empty());
    let choices: Vec<_> = oracle
        .connect_by
        .iter()
        .map(|choice| (choice.code.as_str(), choice.label.as_str()))
        .collect();
    assert_eq!(choices, [("service_name", "Service name"), ("sid", "SID")]);
    assert_eq!(profile_port_for_driver(5432, "oracle"), 1521);
    assert_eq!(profile_port_for_driver(1521, "mariadb"), 3306);
}

#[test]
fn navigator_structure_and_templates_come_from_rust() {
    let table = object_kind_traits_policy("table");
    assert!(table.diagram && table.has_initial_pane && table.initial_pane == 5);
    assert!(object_kind_traits_policy("connection").connection);
    assert!(object_kind_traits_policy("column").column);
    assert!(object_kind_traits_policy("index").repeats_across_parents);
    assert!(sql_template_unavailable_reason("select", false, false).is_empty());
    assert!(sql_template_unavailable_reason("update", true, false).contains("column"));
    assert_eq!(
        sql_template_unavailable_reason("merge", true, true),
        "Unknown SQL template."
    );
}

#[test]
fn history_reads_validate_their_time_in_rust() {
    let mut engine = new_engine();
    for submit in [
        open_object_data(
            &mut engine,
            1,
            r#"["db","t"]"#,
            ffi::ObjectDataTimeMode::AsOf,
            "yesterday",
            100,
            0,
        ),
        edit_target_request(
            &mut engine,
            1,
            r#"["db","t"]"#,
            ffi::ObjectDataTimeMode::AsOf,
            "2026-10-26 25:00:00",
            1,
        ),
    ] {
        assert!(!submit.accepted);
        assert_eq!(
            submit.error,
            "Enter a time as YYYY-MM-DD HH:MM:SS with up to six fraction digits"
        );
    }
    assert!(relation_subtype_history_policy("system_versioned"));
    assert!(!relation_subtype_history_policy("materialized_view"));
}

#[test]
fn sql_editor_execution_auto_commits_and_sql_begin_opens_a_transaction() {
    let mut engine = new_engine();
    let c = connect_sqlite(&mut engine, ":memory:", false);
    assert!(c.accepted);
    await_event(&mut engine, "connected");
    let finished = |engine: &mut BridgeEngine, sql: &str| {
        let query = execute(engine, c.id, sql, 100, 0);
        assert!(query.accepted);
        await_event(engine, "schema");
        assert!(fetch_page(engine, query.id).accepted);
        await_event(engine, "query_finished")
    };
    finished(&mut engine, "CREATE TABLE t(x)");
    let write = finished(&mut engine, "INSERT INTO t VALUES (1)");
    assert!(write.has_transaction_state);
    assert!(!write.transaction_active);
    let begin = finished(&mut engine, "BEGIN");
    assert!(begin.has_transaction_state);
    assert!(begin.transaction_active);
}

#[test]
fn run_all_shortcut_id_round_trips_and_retired_ids_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("preferences.sqlite");
    let mut engine = new_engine_with_storage(path.to_str().unwrap());
    let preferences = |command: &str| ffi::EditorPreferencesDto {
        version: 2,
        font_family: String::new(),
        font_size: 13,
        format_indent: 2,
        format_uppercase_keywords: true,
        shortcuts: vec![ffi::ShortcutOverrideDto {
            command: command.into(),
            sequence: "Ctrl+Alt+R".into(),
        }],
    };
    assert!(editor_preferences_set(&mut engine, preferences("run_all"), 1).accepted);
    await_event(&mut engine, "editor_preferences");
    assert!(editor_preferences_get(&mut engine, 2).accepted);
    let loaded = await_event(&mut engine, "editor_preferences").editor_preferences;
    assert_eq!(loaded.shortcuts.len(), 1);
    assert_eq!(loaded.shortcuts[0].command, "run_all");
    assert_eq!(loaded.shortcuts[0].sequence, "Ctrl+Alt+R");
    for retired in ["commit", "rollback"] {
        let rejected = editor_preferences_set(&mut engine, preferences(retired), 3);
        assert!(!rejected.accepted);
        assert!(rejected.error.contains("Unknown shortcut command"));
    }
}
#[test]
fn grid_shortcut_ids_round_trip_with_their_snake_case_names() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("preferences.sqlite");
    let mut engine = new_engine_with_storage(path.to_str().unwrap());
    let ids = [
        "grid_add_row",
        "grid_duplicate_row",
        "grid_delete_rows",
        "grid_restore_rows",
        "grid_set_null",
        "grid_edit_cell",
        "grid_apply_edits",
        "grid_discard_edits",
        "grid_undo",
        "grid_redo",
    ];
    let preferences = ffi::EditorPreferencesDto {
        version: 2,
        font_family: String::new(),
        font_size: 13,
        format_indent: 2,
        format_uppercase_keywords: true,
        shortcuts: ids
            .iter()
            .enumerate()
            .map(|(index, id)| ffi::ShortcutOverrideDto {
                command: (*id).into(),
                sequence: format!("Ctrl+Alt+F{}", index + 1),
            })
            .collect(),
    };
    assert!(editor_preferences_set(&mut engine, preferences, 1).accepted);
    await_event(&mut engine, "editor_preferences");
    assert!(editor_preferences_get(&mut engine, 2).accepted);
    let loaded = await_event(&mut engine, "editor_preferences").editor_preferences;
    let loaded: Vec<_> = loaded
        .shortcuts
        .iter()
        .map(|s| (s.command.as_str(), s.sequence.as_str()))
        .collect();
    let expected: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, format!("Ctrl+Alt+F{}", index + 1)))
        .collect();
    assert_eq!(
        loaded,
        expected
            .iter()
            .map(|(id, sequence)| (*id, sequence.as_str()))
            .collect::<Vec<_>>()
    );
    let rejected = editor_preferences_set(
        &mut engine,
        ffi::EditorPreferencesDto {
            version: 2,
            font_family: String::new(),
            font_size: 13,
            format_indent: 2,
            format_uppercase_keywords: true,
            shortcuts: vec![ffi::ShortcutOverrideDto {
                command: "grid_paste_rows".into(),
                sequence: String::new(),
            }],
        },
        3,
    );
    assert!(!rejected.accepted);
    assert!(rejected.error.contains("Unknown shortcut command"));
}
