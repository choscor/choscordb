use choscordb_storage::{
    ConnectionProfile, MAX_PROFILE_FOLDERS, ProfileFolder, Storage, StorageError,
    profile_folder_name_error,
};

fn profile(id: &str, name: &str) -> ConnectionProfile {
    serde_json::from_value(serde_json::json!({
        "id":id, "name":name, "group_id":null, "credential_ref":null,
        "configuration":{"driver":"sqlite","path":"/tmp/app.db","read_only":false}
    }))
    .unwrap()
}

#[test]
fn a_folder_keeps_its_connections_until_it_is_deleted() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("meta.sqlite");
    {
        let mut storage = Storage::open(&path).unwrap();
        storage.save_profile(&profile("one", "One")).unwrap();
        storage.save_profile(&profile("two", "Two")).unwrap();
        storage.save_profile_folder("work", "  Work ").unwrap();
        storage.move_profile_to_folder("one", Some("work")).unwrap();
    }
    let mut storage = Storage::open(&path).unwrap();
    assert_eq!(
        storage.profile_folders().unwrap(),
        [ProfileFolder {
            id: "work".into(),
            name: "Work".into(),
            collapsed: false,
        }]
    );
    let folder_of = |storage: &Storage, id: &str| storage.profile(id).unwrap().unwrap().group_id;
    assert_eq!(folder_of(&storage, "one").as_deref(), Some("work"));
    assert_eq!(folder_of(&storage, "two"), None);
    storage.save_profile_folder("work", "Clients").unwrap();
    storage.set_profile_folder_collapsed("work", true).unwrap();
    assert!(storage.profile_folders().unwrap()[0].collapsed);
    storage.set_profile_folder_collapsed("work", false).unwrap();
    assert!(!storage.profile_folders().unwrap()[0].collapsed);
    assert!(storage.set_profile_folder_collapsed("gone", true).is_err());
    assert_eq!(storage.profile_folders().unwrap()[0].name, "Clients");
    storage.delete_profile_folder("work").unwrap();
    assert!(storage.profile_folders().unwrap().is_empty());
    assert_eq!(folder_of(&storage, "one"), None);
    assert_eq!(storage.profiles().unwrap().len(), 2);
}

#[test]
fn a_connection_leaves_a_folder_and_a_missing_target_changes_nothing() {
    let mut storage = Storage::in_memory().unwrap();
    storage.save_profile(&profile("one", "One")).unwrap();
    storage.save_profile_folder("work", "Work").unwrap();
    storage.move_profile_to_folder("one", Some("work")).unwrap();
    assert!(matches!(
        storage.move_profile_to_folder("one", Some("gone")),
        Err(StorageError::FolderMissing)
    ));
    assert_eq!(
        storage.profile("one").unwrap().unwrap().group_id.as_deref(),
        Some("work")
    );
    storage.move_profile_to_folder("one", None).unwrap();
    assert_eq!(storage.profile("one").unwrap().unwrap().group_id, None);
    assert!(matches!(
        storage.move_profile_to_folder("gone", None),
        Err(StorageError::ProfileMissing)
    ));
    assert!(matches!(
        storage.delete_profile_folder("gone"),
        Err(StorageError::FolderMissing)
    ));
}

#[test]
fn folder_names_are_unique_and_visible() {
    let mut storage = Storage::in_memory().unwrap();
    storage.save_profile_folder("a", "Équipe").unwrap();
    for name in ["", "  ", "équipe", "line\nbreak", &"x".repeat(129)] {
        assert!(matches!(
            storage.save_profile_folder("b", name),
            Err(StorageError::InvalidFolder(_))
        ));
    }
    storage.save_profile_folder("a", "équipe").unwrap();
    let folders = storage.profile_folders().unwrap();
    assert_eq!(profile_folder_name_error(&folders, "a", "ÉQUIPE"), None);
    assert_eq!(
        profile_folder_name_error(&folders, "", "ÉQUIPE").as_deref(),
        Some("A folder with the name ÉQUIPE exists.")
    );
}

#[test]
fn folders_and_connections_come_in_name_order_with_a_limit() {
    let mut storage = Storage::in_memory().unwrap();
    for (id, name) in [("1", "beta"), ("2", "Alpha"), ("3", "gamma")] {
        storage.save_profile(&profile(id, name)).unwrap();
        storage.save_profile_folder(id, name).unwrap();
    }
    let names: Vec<_> = storage
        .profile_folders()
        .unwrap()
        .into_iter()
        .map(|folder| folder.name)
        .collect();
    assert_eq!(names, ["Alpha", "beta", "gamma"]);
    let names: Vec<_> = storage
        .profiles()
        .unwrap()
        .into_iter()
        .map(|profile| profile.name)
        .collect();
    assert_eq!(names, ["Alpha", "beta", "gamma"]);
    for index in 3..MAX_PROFILE_FOLDERS {
        storage
            .save_profile_folder(&format!("f{index}"), &format!("Folder {index}"))
            .unwrap();
    }
    assert!(matches!(
        storage.save_profile_folder("extra", "Extra"),
        Err(StorageError::InvalidFolder(_))
    ));
    storage.save_profile_folder("1", "Renamed").unwrap();
}
