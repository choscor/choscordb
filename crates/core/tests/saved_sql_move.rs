use choscordb_core::{SavedSqlMoveError, import_saved_sql_files, move_saved_sql_entry};
use std::{fs, path::Path};

fn saved_root() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir_all(directory.path().join("reports/daily")).unwrap();
    fs::write(directory.path().join("a.sql"), "SELECT 1;").unwrap();
    fs::write(directory.path().join("reports/b.sql"), "SELECT 2;").unwrap();
    directory
}

#[test]
fn a_file_moves_into_a_folder_and_back_to_the_root() {
    let directory = saved_root();
    let root = directory.path();
    let moved = move_saved_sql_entry(root, Path::new("a.sql"), Path::new("reports")).unwrap();
    assert_eq!(moved.from, root.join("a.sql"));
    assert_eq!(moved.to, root.join("reports/a.sql"));
    assert!(!root.join("a.sql").exists());
    assert_eq!(
        fs::read_to_string(root.join("reports/a.sql")).unwrap(),
        "SELECT 1;"
    );
    let back = move_saved_sql_entry(root, Path::new("reports/b.sql"), Path::new("")).unwrap();
    assert_eq!(back.to, root.join("b.sql"));
    assert_eq!(fs::read_to_string(root.join("b.sql")).unwrap(), "SELECT 2;");
    assert!(!root.join("reports/b.sql").exists());
}

#[test]
fn a_folder_moves_with_its_files_and_relocates_open_paths() {
    let directory = saved_root();
    let root = directory.path();
    fs::create_dir(root.join("archive")).unwrap();
    let moved = move_saved_sql_entry(root, Path::new("reports"), Path::new("archive")).unwrap();
    assert!(root.join("archive/reports/b.sql").is_file());
    assert!(root.join("archive/reports/daily").is_dir());
    assert!(!root.join("reports").exists());
    assert_eq!(
        moved.relocate(&root.join("reports/b.sql")),
        Some(root.join("archive/reports/b.sql"))
    );
    assert_eq!(
        moved.relocate(&root.join("reports")),
        Some(root.join("archive/reports"))
    );
    assert_eq!(moved.relocate(&root.join("reports-old/b.sql")), None);
    assert_eq!(moved.relocate(&root.join("a.sql")), None);
}

#[test]
fn a_drop_on_the_current_folder_changes_nothing() {
    let directory = saved_root();
    let root = directory.path();
    let moved =
        move_saved_sql_entry(root, Path::new("reports/b.sql"), Path::new("reports")).unwrap();
    assert_eq!(moved.from, moved.to);
    assert!(root.join("reports/b.sql").is_file());
}

#[test]
fn a_folder_cannot_move_into_itself_or_a_descendant() {
    let directory = saved_root();
    let root = directory.path();
    for target in ["reports", "reports/daily"] {
        assert!(matches!(
            move_saved_sql_entry(root, Path::new("reports"), Path::new(target)),
            Err(SavedSqlMoveError::IntoItself)
        ));
    }
    assert!(root.join("reports/daily").is_dir());
}

#[test]
fn a_name_conflict_is_refused_and_keeps_both_files() {
    let directory = saved_root();
    let root = directory.path();
    fs::write(root.join("reports/a.sql"), "SELECT 'other';").unwrap();
    let error = move_saved_sql_entry(root, Path::new("a.sql"), Path::new("reports")).unwrap_err();
    assert!(matches!(error, SavedSqlMoveError::NameConflict(ref name) if name == "a.sql"));
    assert_eq!(
        error.to_string(),
        "A file or folder with the name a.sql is in the target folder."
    );
    assert_eq!(fs::read_to_string(root.join("a.sql")).unwrap(), "SELECT 1;");
    assert_eq!(
        fs::read_to_string(root.join("reports/a.sql")).unwrap(),
        "SELECT 'other';"
    );
    fs::create_dir(root.join("daily")).unwrap();
    assert!(matches!(
        move_saved_sql_entry(root, Path::new("daily"), Path::new("reports")),
        Err(SavedSqlMoveError::NameConflict(_))
    ));
}

#[test]
fn a_missing_source_or_target_is_an_error() {
    let directory = saved_root();
    let root = directory.path();
    let error =
        move_saved_sql_entry(root, Path::new("gone.sql"), Path::new("reports")).unwrap_err();
    assert!(matches!(error, SavedSqlMoveError::SourceMissing(ref name) if name == "gone.sql"));
    assert_eq!(error.to_string(), "gone.sql does not exist.");
    assert!(matches!(
        move_saved_sql_entry(root, Path::new("gone/a.sql"), Path::new("")),
        Err(SavedSqlMoveError::SourceMissing(_))
    ));
    assert!(matches!(
        move_saved_sql_entry(root, Path::new("a.sql"), Path::new("nowhere")),
        Err(SavedSqlMoveError::TargetMissing)
    ));
    assert!(root.join("a.sql").is_file());
}

#[test]
fn paths_outside_the_saved_folder_are_refused() {
    let directory = saved_root();
    let root = directory.path();
    for (source, target) in [
        ("../a.sql", ""),
        ("a.sql", ".."),
        ("a.sql", "/tmp"),
        ("", ""),
    ] {
        assert!(
            matches!(
                move_saved_sql_entry(root, Path::new(source), Path::new(target)),
                Err(SavedSqlMoveError::OutsideRoot)
            ),
            "{source} -> {target}"
        );
    }
    fs::write(root.join("notes.txt"), "text").unwrap();
    assert!(matches!(
        move_saved_sql_entry(root, Path::new("notes.txt"), Path::new("reports")),
        Err(SavedSqlMoveError::NotSavedEntry(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_symlink_is_not_moved() {
    let directory = saved_root();
    let root = directory.path();
    std::os::unix::fs::symlink(root.join("a.sql"), root.join("link.sql")).unwrap();
    assert!(matches!(
        move_saved_sql_entry(root, Path::new("link.sql"), Path::new("reports")),
        Err(SavedSqlMoveError::NotSavedEntry(_))
    ));
    std::os::unix::fs::symlink(root.join("reports"), root.join("linked")).unwrap();
    assert!(matches!(
        move_saved_sql_entry(root, Path::new("a.sql"), Path::new("linked")),
        Err(SavedSqlMoveError::TargetMissing)
    ));
}

#[test]
fn external_sql_files_import_into_a_folder() {
    let directory = saved_root();
    let root = directory.path();
    let outside = tempfile::tempdir().unwrap();
    let first = outside.path().join("first.sql");
    let second = outside.path().join("second.SQL");
    fs::write(&first, "SELECT 'first';").unwrap();
    fs::write(&second, "SELECT 'second';").unwrap();
    let imported =
        import_saved_sql_files(root, Path::new("reports"), &[first.clone(), second]).unwrap();
    assert_eq!(
        imported,
        [
            root.join("reports/first.sql"),
            root.join("reports/second.SQL")
        ]
    );
    assert_eq!(
        fs::read_to_string(root.join("reports/first.sql")).unwrap(),
        "SELECT 'first';"
    );
    assert!(first.is_file());
    let imported = import_saved_sql_files(root, Path::new(""), &[first]).unwrap();
    assert_eq!(imported, [root.join("first.sql")]);
}

#[test]
fn an_import_is_refused_before_it_writes_anything() {
    let directory = saved_root();
    let root = directory.path();
    let outside = tempfile::tempdir().unwrap();
    let fresh = outside.path().join("fresh.sql");
    let clash = outside.path().join("a.sql");
    let text = outside.path().join("notes.txt");
    fs::write(&fresh, "SELECT 'fresh';").unwrap();
    fs::write(&clash, "SELECT 'clash';").unwrap();
    fs::write(&text, "text").unwrap();
    assert!(matches!(
        import_saved_sql_files(root, Path::new(""), &[fresh.clone(), clash]),
        Err(SavedSqlMoveError::NameConflict(ref name)) if name == "a.sql"
    ));
    assert_eq!(fs::read_to_string(root.join("a.sql")).unwrap(), "SELECT 1;");
    assert!(matches!(
        import_saved_sql_files(root, Path::new(""), &[fresh.clone(), text]),
        Err(SavedSqlMoveError::NotSavedEntry(_))
    ));
    assert!(matches!(
        import_saved_sql_files(root, Path::new(""), &[fresh.clone(), fresh.clone()]),
        Err(SavedSqlMoveError::NameConflict(_))
    ));
    assert!(matches!(
        import_saved_sql_files(root, Path::new(""), &[outside.path().join("gone.sql")]),
        Err(SavedSqlMoveError::Document(_))
    ));
    assert!(matches!(
        import_saved_sql_files(root, Path::new("nowhere"), std::slice::from_ref(&fresh)),
        Err(SavedSqlMoveError::TargetMissing)
    ));
    assert!(!root.join("fresh.sql").exists());
}
