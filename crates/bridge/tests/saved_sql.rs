use choscordb_bridge::*;

#[test]
fn keyword_files_become_snippets_in_completion() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_str().unwrap();
    std::fs::write(
        directory.path().join("active.sql"),
        "-- keyword: active_users\nSELECT * FROM users WHERE active;\n",
    )
    .unwrap();
    let listing = saved_sql_list_directory(root, "name");
    assert_eq!(listing.error, "");
    assert_eq!(listing.entries[0].keyword, "active_users");
    let catalog = completion_catalog(
        listing.snippets,
        ffi::CompletionStructureDto::default(),
        false,
    );
    let reply = complete_sql(&catalog, "act", 3, true);
    assert_eq!(reply.items.len(), 1);
    assert_eq!(reply.items[0].label, "active_users");
    assert_eq!(
        reply.items[0].insert_text,
        "SELECT * FROM users WHERE active;\n"
    );
    assert_eq!(reply.items[0].kind, "snippet");
    assert_eq!(
        saved_sql_list_directory(root, "size").error,
        "Unknown saved SQL sort: size"
    );
    let codes: Vec<_> = saved_sql_sorts()
        .into_iter()
        .map(|sort| sort.code)
        .collect();
    assert_eq!(codes, ["name", "modified"]);
}

#[test]
fn folder_and_keyword_changes_report_errors_as_text() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_str().unwrap();
    assert_eq!(saved_sql_create_folder(root, "", "reports"), "");
    assert_eq!(
        saved_sql_create_folder(root, "", "reports"),
        "A folder or file with this name exists."
    );
    let file = directory.path().join("reports/q.sql");
    std::fs::write(&file, "SELECT 1;").unwrap();
    assert_eq!(saved_sql_set_keyword(root, file.to_str().unwrap(), "q"), "");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "-- keyword: q\nSELECT 1;"
    );
    assert_eq!(
        saved_sql_set_keyword(root, file.to_str().unwrap(), "no spaces"),
        "A keyword has 1 to 64 letters, digits or underscores."
    );
}

#[test]
fn a_move_relocates_open_paths_and_reports_conflicts_as_text() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::create_dir(root.join("reports")).unwrap();
    std::fs::write(root.join("a.sql"), "SELECT 1;").unwrap();
    let root_text = root.to_str().unwrap();
    let open = vec![
        root.join("a.sql").to_string_lossy().into_owned(),
        "/elsewhere/a.sql".to_owned(),
    ];
    let moved = saved_sql_move(root_text, "a.sql", "reports", open);
    assert_eq!(moved.error, "");
    let target = root.join("reports/a.sql").to_string_lossy().into_owned();
    assert_eq!(moved.path, target);
    assert_eq!(
        moved.open_paths,
        [target.clone(), "/elsewhere/a.sql".to_owned()]
    );
    std::fs::write(root.join("a.sql"), "SELECT 2;").unwrap();
    let refused = saved_sql_move(root_text, "a.sql", "reports", Vec::new());
    assert_eq!(
        refused.error,
        "A file or folder with the name a.sql is in the target folder."
    );
    assert!(refused.open_paths.is_empty());
    assert_eq!(
        saved_sql_move(root_text, "reports", "reports", Vec::new()).error,
        "A folder cannot move into itself or into a folder in it."
    );
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("b.sql");
    std::fs::write(&file, "SELECT 3;").unwrap();
    let file = file.to_string_lossy().into_owned();
    assert_eq!(
        saved_sql_import(root_text, "reports", vec![file.clone()]),
        ""
    );
    assert_eq!(
        std::fs::read_to_string(root.join("reports/b.sql")).unwrap(),
        "SELECT 3;"
    );
    assert_eq!(
        saved_sql_import(root_text, "reports", vec![file]),
        "A file or folder with the name b.sql is in the target folder."
    );
    assert!(saved_sql_drag_expand_milliseconds() > 0);
}
