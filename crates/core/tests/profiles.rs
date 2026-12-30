use choscordb_core::{
    ConnectionProfile, Engine, EngineConfig, Event, FolderChange, ProfileConfiguration,
};
use std::time::{Duration, Instant};
fn profile(id: &str) -> ConnectionProfile {
    ConnectionProfile {
        id: id.into(),
        name: "Local".into(),
        group_id: None,
        configuration: ProfileConfiguration::Sqlite {
            path: ":memory:".into(),
            read_only: false,
        },
        credential_ref: None,
        proxy_credential_ref: None,
        ssh_jump_credential_refs: Default::default(),
        ssh_jump_private_key_refs: Default::default(),
        environment: Default::default(),
        environment_label: None,
        color: Default::default(),
        safety: Default::default(),
        tls_credential_ref: None,
        ssh_credential_ref: None,
        ssh_private_key_ref: None,
        row_limit: 0,
        assistant: Default::default(),
    }
}
fn event(engine: &mut Engine) -> Event {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = engine.try_event() {
            return event;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn profiles_round_trip_and_survive_engine_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let config = EngineConfig {
        storage_path: Some(dir.path().join("nested/meta.sqlite")),
        ..Default::default()
    };
    let mut engine = Engine::new(config.clone(), vec![]).unwrap();
    engine.profile_save(profile("one"), 1).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileSaved {
            request_token: 1,
            ..
        }
    ));
    let mut updated = profile("one");
    updated.name = "Updated".into();
    engine.profile_save(updated.clone(), 2).unwrap();
    assert!(
        matches!(event(&mut engine), Event::ProfileSaved { profile, .. } if *profile == updated)
    );
    engine
        .profile_duplicate("one".into(), "two".into(), "Copy".into(), 3)
        .unwrap();
    assert!(
        matches!(event(&mut engine), Event::ProfileSaved { profile, .. } if profile.id == "two")
    );
    engine.profile_delete("one".into(), 4).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileDeleted {
            request_token: 4,
            ..
        }
    ));
    drop(engine);
    let mut engine = Engine::new(config, vec![]).unwrap();
    engine.profile_list(5).unwrap();
    assert!(
        matches!(event(&mut engine), Event::Profiles { request_token: 5, profiles, .. } if profiles.len() == 1 && profiles[0].id == "two")
    );
}
#[test]
fn a_new_folder_takes_a_connection_and_a_failure_has_one_event() {
    let mut engine = Engine::new(EngineConfig::default(), vec![]).unwrap();
    engine.profile_save(profile("one"), 1).unwrap();
    event(&mut engine);
    let save = |name: &str| FolderChange::Save {
        id: None,
        name: name.into(),
        profile: Some("one".into()),
    };
    engine.profile_change_folder(save("Work"), 2).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileFoldersChanged { request_token: 2 }
    ));
    engine.profile_list(3).unwrap();
    let Event::Profiles {
        profiles, folders, ..
    } = event(&mut engine)
    else {
        panic!("expected the profiles")
    };
    assert_eq!(folders[0].name, "Work");
    assert_eq!(profiles[0].group_id.as_ref(), Some(&folders[0].id));
    engine.profile_change_folder(save("work"), 4).unwrap();
    assert!(
        matches!(event(&mut engine), Event::ProfileFailed { request_token: 4, error } if error.message == "A folder with the name work exists.")
    );
}
#[test]
fn initialization_failure_is_async_and_redacted() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::new(
        EngineConfig {
            storage_path: Some(dir.path().into()),
            ..Default::default()
        },
        vec![],
    )
    .unwrap();
    engine.profile_list(42).unwrap();
    match event(&mut engine) {
        Event::ProfileFailed {
            request_token: 42,
            error,
        } => {
            assert!(!error.message.contains(&dir.path().display().to_string()));
            assert!(
                error
                    .message
                    .starts_with("Could not open the saved connections."),
                "{}",
                error.message
            );
            assert_eq!(error.kind, choscordb_driver_api::ErrorKind::Io);
        }
        other => panic!("unexpected {other:?}"),
    }
}
#[test]
fn bounded_submission_and_shutdown_never_wait_for_event_consumption() {
    let engine = Engine::new(
        EngineConfig {
            command_capacity: 1,
            event_capacity: 1,
            ..Default::default()
        },
        vec![],
    )
    .unwrap();
    let start = Instant::now();
    let mut full = false;
    for token in 0..100 {
        if engine.profile_list(token) == Err(choscordb_core::SubmitError::QueueFull) {
            full = true;
            break;
        }
    }
    assert!(full);
    engine.initiate_shutdown();
    assert_eq!(
        engine.profile_list(100),
        Err(choscordb_core::SubmitError::ShuttingDown)
    );
    drop(engine);
    assert!(start.elapsed() < Duration::from_secs(1));
}
#[test]
fn profile_test_does_not_persist_or_create_a_session() {
    let mut engine = Engine::new(
        EngineConfig::default(),
        vec![std::sync::Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    engine.test_profile(profile("test"), None, 7).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileTested { request_token: 7 }
    ));
    engine.profile_list(8).unwrap();
    assert!(matches!(event(&mut engine), Event::Profiles { profiles, .. } if profiles.is_empty()));
}
#[test]
fn invalid_profiles_are_rejected_before_queueing() {
    let engine = Engine::new(EngineConfig::default(), vec![]).unwrap();
    let mut invalid = profile("bad");
    invalid.name.clear();
    assert_eq!(
        engine.profile_save(invalid, 1),
        Err(choscordb_core::SubmitError::InvalidInput)
    );
    assert_eq!(
        engine.profile_delete("x".repeat(65537), 2),
        Err(choscordb_core::SubmitError::ResourceLimit)
    );
}

#[test]
fn a_missing_connection_error_names_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::new(
        EngineConfig {
            storage_path: Some(dir.path().join("meta.sqlite")),
            ..Default::default()
        },
        vec![],
    )
    .unwrap();
    engine
        .profile_duplicate("missing".into(), "copy".into(), "Copy".into(), 7)
        .unwrap();
    match event(&mut engine) {
        Event::ProfileFailed {
            request_token: 7,
            error,
        } => assert_eq!(error.message, "Connection no longer exists"),
        other => panic!("unexpected {other:?}"),
    }
}
#[test]
fn the_row_limit_of_a_profile_is_saved_and_must_be_a_listed_choice() {
    let dir = tempfile::tempdir().unwrap();
    let config = EngineConfig {
        storage_path: Some(dir.path().join("meta.sqlite")),
        ..Default::default()
    };
    let mut engine = Engine::new(config.clone(), vec![]).unwrap();
    engine.profile_save(profile("one"), 1).unwrap();
    event(&mut engine);
    engine.profile_set_row_limit("one".into(), 500, 2).unwrap();
    assert!(
        matches!(event(&mut engine), Event::ProfileSaved { request_token: 2, profile, .. } if profile.row_limit == 500)
    );
    engine.profile_set_row_limit("one".into(), 123, 3).unwrap();
    assert!(
        matches!(event(&mut engine), Event::ProfileFailed { request_token: 3, error } if error.message == "The row limit is not one of the listed choices.")
    );
    engine
        .profile_set_row_limit("missing".into(), 100, 4)
        .unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileFailed {
            request_token: 4,
            ..
        }
    ));
    drop(engine);
    let mut engine = Engine::new(config, vec![]).unwrap();
    engine.profile_list(5).unwrap();
    assert!(
        matches!(event(&mut engine), Event::Profiles { profiles, .. } if profiles[0].row_limit == 500)
    );
}

#[test]
fn a_data_file_that_cannot_open_says_why() {
    let newer = |path: &std::path::Path| {
        drop(choscordb_storage::Storage::open(path).unwrap());
        rusqlite::Connection::open(path)
            .unwrap()
            .execute("INSERT INTO schema_migrations(version) VALUES (1000)", [])
            .unwrap();
    };
    let damaged = |path: &std::path::Path| std::fs::write(path, [7; 8192]).unwrap();
    type Prepare<'a> = &'a dyn Fn(&std::path::Path);
    let cases: [(Prepare, &str); 2] = [
        (
            &newer,
            "Could not open the saved connections. A newer version of ChoscorDB saved this data. Update ChoscorDB to open it.",
        ),
        (
            &damaged,
            "Could not open the saved connections. The ChoscorDB data file is damaged.",
        ),
    ];
    for (prepare, message) in cases {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("choscordb.sqlite");
        prepare(&path);
        let before = std::fs::read(&path).unwrap();
        let config = EngineConfig {
            storage_path: Some(path.clone()),
            ..Default::default()
        };
        let mut engine = Engine::new(config, vec![]).unwrap();
        engine.profile_list(1).unwrap();
        match event(&mut engine) {
            Event::ProfileFailed { error, .. } => assert_eq!(error.message, message),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}
