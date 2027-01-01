use choscordb_core::{
    ConnectionProfile, CredentialUpdate, CredentialUpdates, Engine, EngineConfig, Event,
    FolderChange, PostgresTls, ProfileConfiguration, ProfileFolder, ProfileImport, ProfileSecrets,
    SubmitError,
};
use choscordb_credentials::{CredentialError, CredentialStore, Secret};
use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, DriverCapabilities, SshAuthentication, SshTunnel,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Default)]
struct Vault {
    items: Mutex<HashMap<String, String>>,
    fail_put: AtomicBool,
    fail_delete: AtomicBool,
}

#[test]
fn database_and_ssh_secrets_have_independent_secure_references() {
    let directory = tempfile::tempdir().unwrap();
    let metadata = directory.path().join("metadata.sqlite");
    let vault = Arc::new(Vault::default());
    let mut engine = Engine::new_with_credentials(
        EngineConfig {
            storage_path: Some(metadata.clone()),
            ..Default::default()
        },
        vec![],
        vault.clone(),
    )
    .unwrap();
    engine
        .profile_save_with_secrets(
            profile(),
            CredentialUpdates {
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                proxy: CredentialUpdate::Keep,
                tls: CredentialUpdate::Keep,
                database: CredentialUpdate::Replace(Secret::new("database-secret")),
                ssh: CredentialUpdate::Replace(Secret::new("ssh-secret")),
            },
            90,
        )
        .unwrap();
    let Event::ProfileSaved { profile, .. } = event(&mut engine) else {
        panic!("profile save failed")
    };
    let database_ref = profile.credential_ref.clone().unwrap();
    let ssh_ref = profile.ssh_credential_ref.clone().unwrap();
    assert_ne!(database_ref, ssh_ref);
    assert_eq!(
        vault.get(&database_ref).unwrap().expose(),
        "database-secret"
    );
    assert_eq!(vault.get(&ssh_ref).unwrap().expose(), "ssh-secret");
    let bytes = std::fs::read(&metadata).unwrap();
    for secret in ["database-secret", "ssh-secret"] {
        assert!(
            !bytes
                .windows(secret.len())
                .any(|value| value == secret.as_bytes())
        );
    }

    engine
        .profile_save_with_secrets(
            *profile,
            CredentialUpdates {
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                proxy: CredentialUpdate::Keep,
                tls: CredentialUpdate::Keep,
                database: CredentialUpdate::Keep,
                ssh: CredentialUpdate::Clear,
            },
            91,
        )
        .unwrap();
    let Event::ProfileSaved { profile, .. } = event(&mut engine) else {
        panic!("profile update failed")
    };
    assert_eq!(profile.credential_ref.as_ref(), Some(&database_ref));
    assert!(profile.ssh_credential_ref.is_none());
    assert_eq!(vault.items.lock().unwrap().len(), 1);
}

#[test]
fn an_undone_delete_brings_back_the_connection_and_its_password() {
    let vault = Arc::new(Vault::default());
    let mut engine =
        Engine::new_with_credentials(EngineConfig::default(), vec![], vault.clone()).unwrap();
    engine
        .profile_save_with_secret(
            profile(),
            CredentialUpdate::Replace(Secret::new("database-secret")),
            1,
        )
        .unwrap();
    let Event::ProfileSaved { profile: saved, .. } = event(&mut engine) else {
        panic!("save failed")
    };
    engine.profile_delete(saved.id.clone(), 2).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileDeleted { warning: None, .. }
    ));
    assert!(vault.items.lock().unwrap().is_empty());
    engine.profile_undo_delete(saved.id.clone(), 3).unwrap();
    let Event::ProfileSaved {
        profile: restored, ..
    } = event(&mut engine)
    else {
        panic!("undo failed")
    };
    assert_eq!(restored, saved);
    let reference = restored.credential_ref.unwrap();
    assert_eq!(vault.get(&reference).unwrap().expose(), "database-secret");
    engine.profile_undo_delete(saved.id.clone(), 4).unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileFailed { .. }));
    engine.profile_list(5).unwrap();
    let Event::Profiles { profiles, .. } = event(&mut engine) else {
        panic!("list failed")
    };
    assert_eq!(profiles.len(), 1);
}

#[test]
fn unchecked_profile_policy_clears_every_saved_secret_even_with_draft_replacements() {
    let vault = Arc::new(Vault::default());
    let mut engine =
        Engine::new_with_credentials(EngineConfig::default(), vec![], vault.clone()).unwrap();
    engine
        .profile_save_with_credential_policy(
            profile(),
            CredentialUpdates {
                database: CredentialUpdate::Replace(Secret::new("database-marker")),
                ssh: CredentialUpdate::Replace(Secret::new("ssh-marker")),
                tls: CredentialUpdate::Replace(Secret::new("tls-marker")),
                proxy: CredentialUpdate::Replace(Secret::new("proxy-marker")),
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jumps: Default::default(),
                ssh_jump_private_keys: Default::default(),
            },
            true,
            101,
        )
        .unwrap();
    let Event::ProfileSaved { profile: saved, .. } = event(&mut engine) else {
        panic!("initial save failed")
    };
    assert!(saved.credential_ref.is_some());
    assert!(saved.ssh_credential_ref.is_some());
    assert!(saved.tls_credential_ref.is_some());
    assert!(saved.proxy_credential_ref.is_some());
    assert_eq!(vault.items.lock().unwrap().len(), 4);

    engine
        .profile_save_with_credential_policy(
            *saved,
            CredentialUpdates {
                database: CredentialUpdate::Replace(Secret::new("transient-only")),
                ssh: CredentialUpdate::Keep,
                tls: CredentialUpdate::Keep,
                proxy: CredentialUpdate::Keep,
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jumps: Default::default(),
                ssh_jump_private_keys: Default::default(),
            },
            false,
            102,
        )
        .unwrap();
    let Event::ProfileSaved { profile: saved, .. } = event(&mut engine) else {
        panic!("unchecked save failed")
    };
    assert!(saved.credential_ref.is_none());
    assert!(saved.ssh_credential_ref.is_none());
    assert!(saved.tls_credential_ref.is_none());
    assert!(saved.proxy_credential_ref.is_none());
    assert!(vault.items.lock().unwrap().is_empty());
}

#[test]
fn blank_database_password_does_not_create_a_credential() {
    let vault = Arc::new(Vault::default());
    let mut engine =
        Engine::new_with_credentials(EngineConfig::default(), vec![], vault.clone()).unwrap();
    engine
        .profile_save_with_credential_policy(
            profile(),
            CredentialUpdates {
                database: CredentialUpdate::Replace(Secret::new("")),
                ssh: CredentialUpdate::Keep,
                tls: CredentialUpdate::Keep,
                proxy: CredentialUpdate::Keep,
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jumps: Default::default(),
                ssh_jump_private_keys: Default::default(),
            },
            true,
            103,
        )
        .unwrap();
    let Event::ProfileSaved { profile, .. } = event(&mut engine) else {
        panic!("passwordless profile save failed")
    };
    assert!(profile.credential_ref.is_none());
    assert!(vault.items.lock().unwrap().is_empty());
}
impl CredentialStore for Vault {
    fn get(&self, r: &str) -> choscordb_credentials::Result<Secret> {
        self.items
            .lock()
            .unwrap()
            .get(r)
            .cloned()
            .map(Secret::new)
            .ok_or(CredentialError::Missing)
    }
    fn put(&self, r: &str, s: &Secret) -> choscordb_credentials::Result<()> {
        if self.fail_put.load(Ordering::SeqCst) {
            return Err(CredentialError::Unavailable);
        }
        self.items
            .lock()
            .unwrap()
            .insert(r.into(), s.expose().into());
        Ok(())
    }
    fn delete(&self, r: &str) -> choscordb_credentials::Result<()> {
        if self.fail_delete.load(Ordering::SeqCst) {
            return Err(CredentialError::Unavailable);
        }
        self.items.lock().unwrap().remove(r);
        Ok(())
    }
}
fn profile() -> ConnectionProfile {
    ConnectionProfile {
        id: "p".into(),
        name: "Remote".into(),
        group_id: None,
        configuration: ProfileConfiguration::Postgres {
            proxy: None,
            ssh: None,
            host: "localhost".into(),
            port: 5432,
            database: "db".into(),
            user: "u".into(),
            tls: PostgresTls::default(),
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
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(e) = engine.try_event() {
            return e;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn save(engine: &mut Engine, p: ConnectionProfile, s: &str) -> ConnectionProfile {
    engine
        .profile_save_with_secret(p, CredentialUpdate::Replace(Secret::new(s)), 1)
        .unwrap();
    match event(engine) {
        Event::ProfileSaved { profile, .. } => *profile,
        e => panic!("{e:?}"),
    }
}
#[test]
fn replacement_is_copy_on_write_and_keep_cannot_forge_references() {
    let vault = Arc::new(Vault::default());
    let mut engine =
        Engine::new_with_credentials(EngineConfig::default(), vec![], vault.clone()).unwrap();
    let first = save(&mut engine, profile(), "original-private-password");
    vault.fail_put.store(true, Ordering::SeqCst);
    engine
        .profile_save_with_secret(
            first.clone(),
            CredentialUpdate::Replace(Secret::new("replacement")),
            2,
        )
        .unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileFailed { .. }));
    assert_eq!(
        vault
            .get(first.credential_ref.as_ref().unwrap())
            .unwrap()
            .expose(),
        "original-private-password"
    );
    vault.fail_put.store(false, Ordering::SeqCst);
    let mut forged = first.clone();
    forged.credential_ref = Some("foreign".into());
    engine.profile_save(forged, 3).unwrap();
    assert!(
        matches!(event(&mut engine),Event::ProfileSaved{profile,..} if profile.credential_ref==first.credential_ref)
    );
    let second = save(&mut engine, first.clone(), "new-private-password");
    assert_ne!(first.credential_ref, second.credential_ref);
    assert_eq!(vault.items.lock().unwrap().len(), 1);
    engine
        .profile_save_with_secret(second, CredentialUpdate::Clear, 4)
        .unwrap();
    assert!(
        matches!(event(&mut engine),Event::ProfileSaved{profile,..} if profile.credential_ref.is_none())
    );
    assert!(vault.items.lock().unwrap().is_empty());
}
#[test]
fn cleanup_failures_are_committed_and_recovered_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metadata.sqlite");
    let config = EngineConfig {
        storage_path: Some(path.clone()),
        ..Default::default()
    };
    let vault = Arc::new(Vault::default());
    let mut engine = Engine::new_with_credentials(config.clone(), vec![], vault.clone()).unwrap();
    let first = save(&mut engine, profile(), "secret-marker-never-in-metadata");
    vault.fail_delete.store(true, Ordering::SeqCst);
    let second = save(&mut engine, first, "replacement-marker-never-in-metadata");
    engine.profile_delete(second.id, 4).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileDeleted {
            warning: Some(_),
            ..
        }
    ));
    let store = choscordb_storage::Storage::open(&path).unwrap();
    assert!(store.profiles().unwrap().is_empty());
    assert_eq!(store.pending_credential_cleanup().unwrap().len(), 2);
    let bytes = std::fs::read(&path).unwrap();
    for marker in [
        b"secret-marker-never-in-metadata".as_slice(),
        b"replacement-marker-never-in-metadata".as_slice(),
    ] {
        assert!(!bytes.windows(marker.len()).any(|b| b == marker));
    }
    drop(engine);
    vault.fail_delete.store(false, Ordering::SeqCst);
    let mut engine = Engine::new_with_credentials(config, vec![], vault.clone()).unwrap();
    engine.profile_list(5).unwrap();
    assert!(matches!(event(&mut engine), Event::Profiles { .. }));
    assert!(vault.items.lock().unwrap().is_empty());
    assert!(store.pending_credential_cleanup().unwrap().is_empty());
}
#[test]
fn failed_metadata_publication_removes_new_key_and_preserves_old() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("meta.sqlite");
    let vault = Arc::new(Vault::default());
    let mut engine = Engine::new_with_credentials(
        EngineConfig {
            storage_path: Some(path.clone()),
            ..Default::default()
        },
        vec![],
        vault.clone(),
    )
    .unwrap();
    let first = save(&mut engine, profile(), "old");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TRIGGER deny_save BEFORE UPDATE ON connection_profiles BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    engine
        .profile_save_with_secret(
            first.clone(),
            CredentialUpdate::Replace(Secret::new("new")),
            2,
        )
        .unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileFailed { .. }));
    assert_eq!(vault.items.lock().unwrap().len(), 1);
    assert_eq!(
        vault
            .get(first.credential_ref.as_ref().unwrap())
            .unwrap()
            .expose(),
        "old"
    );
    assert_eq!(
        choscordb_storage::Storage::open(path)
            .unwrap()
            .profile("p")
            .unwrap(),
        Some(first)
    );
}
struct PasswordDriver {
    received: Arc<Mutex<Vec<(String, String)>>>,
}
#[async_trait::async_trait]
impl DatabaseDriver for PasswordDriver {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        let ConnectionOptions::Postgres {
            password,
            ssh_secret,
            ..
        } = options
        else {
            panic!()
        };
        self.received.lock().unwrap().push((
            password.map(|p| p.expose().to_owned()).unwrap_or_default(),
            ssh_secret
                .map(|p| p.expose().to_owned())
                .unwrap_or_default(),
        ));
        choscordb_driver_sqlite::SqliteDriver
            .connect(ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            })
            .await
    }
}
#[test]
fn connect_and_test_resolve_credentials_without_persisting_overrides() {
    let vault = Arc::new(Vault::default());
    let received = Arc::new(Mutex::new(vec![]));
    let mut engine = Engine::new_with_credentials(
        EngineConfig::default(),
        vec![Arc::new(PasswordDriver {
            received: received.clone(),
        })],
        vault.clone(),
    )
    .unwrap();
    let p = save(&mut engine, profile(), "saved");
    engine.test_profile(p.clone(), None, 2).unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileTested { .. }));
    engine.connect_profile(p.clone(), None).unwrap();
    assert!(matches!(event(&mut engine), Event::Connected { .. }));
    engine
        .test_profile(p.clone(), Some(Secret::new("once")), 3)
        .unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileTested { .. }));
    assert_eq!(
        *received.lock().unwrap(),
        vec![
            ("saved".into(), String::new()),
            ("saved".into(), String::new()),
            ("once".into(), String::new())
        ]
    );
    vault.items.lock().unwrap().clear();
    engine.test_profile(p.clone(), None, 4).unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileFailed { .. }));
    engine.connect_profile(p, None).unwrap();
    assert!(matches!(event(&mut engine), Event::ConnectionFailed { .. }));
    assert_eq!(received.lock().unwrap().len(), 3);
    assert_eq!(
        engine.test_profile(profile(), Some(Secret::new("x".repeat(16385))), 5),
        Err(SubmitError::ResourceLimit)
    );
}

#[test]
fn connect_resolves_saved_ssh_secret_and_session_overrides() {
    let vault = Arc::new(Vault::default());
    let received = Arc::new(Mutex::new(vec![]));
    let mut engine = Engine::new_with_credentials(
        EngineConfig::default(),
        vec![Arc::new(PasswordDriver {
            received: received.clone(),
        })],
        vault,
    )
    .unwrap();
    let mut value = profile();
    let ProfileConfiguration::Postgres { ssh, .. } = &mut value.configuration else {
        panic!()
    };
    *ssh = Some(SshTunnel {
        options: Default::default(),
        host: "bastion.example".into(),
        port: 22,
        user: "operator".into(),
        authentication: SshAuthentication::Password,
        identity_source: choscordb_driver_api::SshIdentitySource::File,
        identity_file: None,
    });
    engine
        .profile_save_with_secrets(
            value,
            CredentialUpdates {
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                proxy: CredentialUpdate::Keep,
                tls: CredentialUpdate::Keep,
                database: CredentialUpdate::Replace(Secret::new("saved-db")),
                ssh: CredentialUpdate::Replace(Secret::new("saved-ssh")),
            },
            20,
        )
        .unwrap();
    let Event::ProfileSaved { profile, .. } = event(&mut engine) else {
        panic!()
    };
    engine
        .test_profile_with_secrets(*profile.clone(), ProfileSecrets::default(), 21)
        .unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileTested { .. }));
    engine
        .connect_profile_with_secrets(
            *profile,
            ProfileSecrets {
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                proxy: None,
                tls: None,
                database: Some(Secret::new("once-db")),
                ssh: Some(Secret::new("once-ssh")),
            },
        )
        .unwrap();
    assert!(matches!(event(&mut engine), Event::Connected { .. }));
    assert_eq!(
        *received.lock().unwrap(),
        vec![
            ("saved-db".into(), "saved-ssh".into()),
            ("once-db".into(), "once-ssh".into())
        ]
    );
}
#[test]
fn cleanup_never_deletes_shared_profile_reference() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("meta.sqlite");
    let vault = Arc::new(Vault::default());
    let mut store = choscordb_storage::Storage::open(&path).unwrap();
    let mut p = profile();
    p.credential_ref = Some("shared".into());
    store.save_profile(&p).unwrap();
    p.id = "other".into();
    store.save_profile(&p).unwrap();
    vault
        .put("shared", &Secret::new("shared-password"))
        .unwrap();
    let mut engine = Engine::new_with_credentials(
        EngineConfig {
            storage_path: Some(path),
            ..Default::default()
        },
        vec![],
        vault.clone(),
    )
    .unwrap();
    engine.profile_delete("p".into(), 1).unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileDeleted { .. }));
    assert!(vault.get("shared").is_ok());
    engine.profile_delete("other".into(), 2).unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileDeleted { .. }));
    assert!(vault.get("shared").is_err());
}

#[derive(Default)]
struct BlockingVault {
    entered: std::sync::atomic::AtomicUsize,
    released: Mutex<bool>,
    changed: std::sync::Condvar,
}
impl CredentialStore for BlockingVault {
    fn get(&self, _: &str) -> choscordb_credentials::Result<Secret> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.changed.wait(released).unwrap();
        }
        Ok(Secret::new("resolved"))
    }
    fn put(&self, _: &str, _: &Secret) -> choscordb_credentials::Result<()> {
        Ok(())
    }
    fn delete(&self, _: &str) -> choscordb_credentials::Result<()> {
        Ok(())
    }
}
#[test]
fn blocked_os_prompt_keeps_submission_bounded_and_shutdown_nonblocking() {
    let vault = Arc::new(BlockingVault::default());
    let received = Arc::new(Mutex::new(vec![]));
    let mut engine = Engine::new_with_credentials(
        EngineConfig {
            command_capacity: 1,
            ..Default::default()
        },
        vec![Arc::new(PasswordDriver { received })],
        vault.clone(),
    )
    .unwrap();
    let mut p = profile();
    p.credential_ref = Some("blocked".into());
    engine.connect_profile(p.clone(), None).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while vault.entered.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..5 {
        engine.connect_profile(p.clone(), None).unwrap();
    }
    loop {
        if matches!(event(&mut engine), Event::ConnectionFailed { .. }) {
            break;
        }
    }
    assert_eq!(vault.entered.load(Ordering::SeqCst), 1);
    let started = Instant::now();
    engine.initiate_shutdown();
    assert_eq!(engine.profile_list(10), Err(SubmitError::ShuttingDown));
    drop(engine);
    assert!(started.elapsed() < Duration::from_secs(1));
    *vault.released.lock().unwrap() = true;
    vault.changed.notify_all();
}

#[derive(Default)]
struct PublishingVault {
    inner: Vault,
    entered: AtomicBool,
    release: Mutex<bool>,
    changed: std::sync::Condvar,
}
impl CredentialStore for PublishingVault {
    fn get(&self, r: &str) -> choscordb_credentials::Result<Secret> {
        self.inner.get(r)
    }
    fn delete(&self, r: &str) -> choscordb_credentials::Result<()> {
        self.inner.delete(r)
    }
    fn put(&self, r: &str, s: &Secret) -> choscordb_credentials::Result<()> {
        self.inner.put(r, s)?;
        self.entered.store(true, Ordering::SeqCst);
        let mut release = self.release.lock().unwrap();
        while !*release {
            release = self.changed.wait(release).unwrap();
        }
        Ok(())
    }
}
#[test]
fn another_engine_cannot_cleanup_an_inflight_publication() {
    let dir = tempfile::tempdir().unwrap();
    let config = EngineConfig {
        storage_path: Some(dir.path().join("meta.sqlite")),
        ..Default::default()
    };
    let vault = Arc::new(PublishingVault::default());
    let mut first = Engine::new_with_credentials(config.clone(), vec![], vault.clone()).unwrap();
    first
        .profile_save_with_secret(
            profile(),
            CredentialUpdate::Replace(Secret::new("protected")),
            1,
        )
        .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while !vault.entered.load(Ordering::SeqCst) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut second = Engine::new_with_credentials(config, vec![], vault.clone()).unwrap();
    second.profile_list(2).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let premature = second.try_event();
    *vault.release.lock().unwrap() = true;
    vault.changed.notify_all();
    assert!(
        premature.is_none(),
        "another metadata worker bypassed publication lock: {premature:?}"
    );
    let Event::ProfileSaved { profile, .. } = event(&mut first) else {
        panic!()
    };
    assert!(matches!(event(&mut second), Event::Profiles { .. }));
    assert_eq!(
        vault
            .get(profile.credential_ref.as_ref().unwrap())
            .unwrap()
            .expose(),
        "protected"
    );
}

struct MysqlPasswordDriver(Arc<Mutex<Vec<String>>>);
#[async_trait::async_trait]
impl DatabaseDriver for MysqlPasswordDriver {
    fn id(&self) -> &'static str {
        "mysql"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        let ConnectionOptions::Mysql { password, .. } = options else {
            panic!("wrong options")
        };
        self.0
            .lock()
            .unwrap()
            .push(password.map(|p| p.expose().to_owned()).unwrap_or_default());
        choscordb_driver_sqlite::SqliteDriver
            .connect(ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            })
            .await
    }
}
#[test]
fn mysql_profiles_resolve_saved_credentials_and_allow_transient_override() {
    let received = Arc::new(Mutex::new(vec![]));
    let mut engine = Engine::new_with_credentials(
        EngineConfig::default(),
        vec![Arc::new(MysqlPasswordDriver(received.clone()))],
        Arc::new(Vault::default()),
    )
    .unwrap();
    let mut p = profile();
    p.configuration = ProfileConfiguration::Mysql {
        proxy: None,
        ssh: None,
        host: "db.example".into(),
        port: 3306,
        database: "inventory".into(),
        user: "reader".into(),
        tls: PostgresTls::default(),
    };
    let p = save(&mut engine, p, "saved-mysql");
    engine.test_profile(p.clone(), None, 2).unwrap();
    assert!(matches!(event(&mut engine), Event::ProfileTested { .. }));
    engine.connect_profile(p.clone(), None).unwrap();
    assert!(matches!(event(&mut engine), Event::Connected { .. }));
    engine
        .connect_profile(p, Some(Secret::new("once-mysql")))
        .unwrap();
    assert!(matches!(event(&mut engine), Event::Connected { .. }));
    assert_eq!(
        *received.lock().unwrap(),
        vec!["saved-mysql", "saved-mysql", "once-mysql"]
    );
}

#[test]
fn tls_identity_password_has_an_independent_secure_reference_and_cleanup() {
    let directory = tempfile::tempdir().unwrap();
    let metadata = directory.path().join("metadata.sqlite");
    let vault = Arc::new(Vault::default());
    let mut engine = Engine::new_with_credentials(
        EngineConfig {
            storage_path: Some(metadata.clone()),
            ..Default::default()
        },
        vec![],
        vault.clone(),
    )
    .unwrap();
    engine
        .profile_save_with_secrets(
            profile(),
            CredentialUpdates {
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                proxy: CredentialUpdate::Keep,
                database: CredentialUpdate::Replace(Secret::new("database-marker")),
                ssh: CredentialUpdate::Replace(Secret::new("ssh-marker")),
                tls: CredentialUpdate::Replace(Secret::new("tls-password-marker")),
            },
            800,
        )
        .unwrap();
    let Event::ProfileSaved { profile: saved, .. } = event(&mut engine) else {
        panic!("save failed")
    };
    let reference = saved
        .tls_credential_ref
        .clone()
        .expect("TLS reference must be saved");
    assert_eq!(
        vault.get(&reference).unwrap().expose(),
        "tls-password-marker"
    );
    assert_ne!(Some(&reference), saved.credential_ref.as_ref());
    assert_ne!(Some(&reference), saved.ssh_credential_ref.as_ref());
    assert!(
        !std::fs::read(&metadata)
            .unwrap()
            .windows(19)
            .any(|b| b == b"tls-password-marker")
    );
    engine
        .profile_save_with_secrets(
            *saved,
            CredentialUpdates {
                ssh_private_key: CredentialUpdate::Keep,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                proxy: CredentialUpdate::Keep,
                database: CredentialUpdate::Keep,
                ssh: CredentialUpdate::Keep,
                tls: CredentialUpdate::Clear,
            },
            801,
        )
        .unwrap();
    let Event::ProfileSaved { profile: saved, .. } = event(&mut engine) else {
        panic!("save failed")
    };
    assert!(saved.tls_credential_ref.is_none());
    assert!(matches!(
        vault.get(&reference),
        Err(CredentialError::Missing)
    ));
    assert_eq!(vault.items.lock().unwrap().len(), 2);
}

struct TlsDriver {
    id: &'static str,
    seen: Arc<Mutex<Vec<Option<String>>>>,
}
#[async_trait::async_trait]
impl DatabaseDriver for TlsDriver {
    fn id(&self) -> &'static str {
        self.id
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        let identity = match options {
            ConnectionOptions::Postgres { tls_identity, .. }
            | ConnectionOptions::Mysql { tls_identity, .. } => tls_identity,
            _ => panic!("network options expected"),
        };
        self.seen
            .lock()
            .unwrap()
            .push(identity.and_then(|i| i.password.map(|p| p.expose().to_owned())));
        choscordb_driver_sqlite::SqliteDriver
            .connect(ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            })
            .await
    }
}

#[test]
fn tls_password_resolution_and_transient_override_match_for_test_and_connect() {
    for driver in ["postgres", "mysql"] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let vault = Arc::new(Vault::default());
        vault
            .put("tls-reference", &Secret::new("stored-tls"))
            .unwrap();
        let mut engine = Engine::new_with_credentials(
            EngineConfig::default(),
            vec![Arc::new(TlsDriver {
                id: driver,
                seen: seen.clone(),
            })],
            vault,
        )
        .unwrap();
        let profile: ConnectionProfile = serde_json::from_value(serde_json::json!({
            "id":"tls", "name":"TLS", "group_id":null,"credential_ref":null,"tls_credential_ref":"tls-reference",
            "configuration":{"driver":driver,"host":"localhost","port":5432,"database":"db","user":"u",
                "tls":{"mode":"VerifyFull","root_certificate_path":null,"client_identity_path":"identity.p12"}}
        })).unwrap();
        engine.test_profile(profile.clone(), None, 900).unwrap();
        assert!(matches!(event(&mut engine), Event::ProfileTested { .. }));
        engine.connect_profile(profile.clone(), None).unwrap();
        assert!(matches!(event(&mut engine), Event::Connected { .. }));
        engine
            .test_profile_with_secrets(
                profile.clone(),
                ProfileSecrets {
                    ssh_private_key: None,
                    ssh_jump_private_keys: Default::default(),
                    ssh_jumps: Default::default(),
                    tls: Some(Secret::new("override")),
                    ..Default::default()
                },
                901,
            )
            .unwrap();
        assert!(matches!(event(&mut engine), Event::ProfileTested { .. }));
        engine
            .connect_profile_with_secrets(
                profile,
                ProfileSecrets {
                    ssh_private_key: None,
                    ssh_jump_private_keys: Default::default(),
                    ssh_jumps: Default::default(),
                    tls: Some(Secret::new("")),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(matches!(event(&mut engine), Event::Connected { .. }));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                Some("stored-tls".into()),
                Some("stored-tls".into()),
                Some("override".into()),
                Some("".into())
            ]
        );
    }
}

fn import(id: &str, folder: &str, password: Option<&str>) -> ProfileImport {
    ProfileImport {
        profile: ConnectionProfile {
            id: id.into(),
            name: format!("Server {id}"),
            ..profile()
        },
        folder: folder.into(),
        password: password.map(Secret::new),
        ssh_secret: None,
    }
}
fn listed(engine: &mut Engine) -> (Vec<ConnectionProfile>, Vec<ProfileFolder>) {
    engine.profile_list(9).unwrap();
    match event(engine) {
        Event::Profiles {
            profiles, folders, ..
        } => (profiles, folders),
        other => panic!("{other:?}"),
    }
}
#[test]
fn an_import_fills_folders_and_its_undo_leaves_no_trace() {
    let vault = Arc::new(Vault::default());
    let mut engine =
        Engine::new_with_credentials(EngineConfig::default(), vec![], vault.clone()).unwrap();
    engine
        .profile_change_folder(
            FolderChange::Save {
                id: None,
                name: "Work".into(),
                profile: None,
            },
            1,
        )
        .unwrap();
    event(&mut engine);
    let imports = vec![
        import("a", "work", Some("hidden")),
        import("b", "Shop", None),
        import("c", "Shop", None),
        import("d", "", None),
    ];
    engine.profile_import(imports, 2).unwrap();
    let Event::ProfilesImported { imported, .. } = event(&mut engine) else {
        panic!("the import failed")
    };
    assert_eq!(imported.profiles, ["a", "b", "c", "d"]);
    assert_eq!(imported.folders.len(), 1);
    let (profiles, folders) = listed(&mut engine);
    assert_eq!((profiles.len(), folders.len()), (4, 2));
    let saved = profiles.iter().find(|profile| profile.id == "a").unwrap();
    assert_eq!(
        vault
            .get(saved.credential_ref.as_ref().unwrap())
            .unwrap()
            .expose(),
        "hidden"
    );
    engine.profile_import_undo(imported, 3).unwrap();
    assert!(matches!(
        event(&mut engine),
        Event::ProfileFoldersChanged { request_token: 3 }
    ));
    let (profiles, folders) = listed(&mut engine);
    assert!(profiles.is_empty());
    assert_eq!(folders.len(), 1);
    assert!(vault.items.lock().unwrap().is_empty());
}
#[test]
fn a_failed_import_keeps_nothing() {
    let vault = Arc::new(Vault::default());
    let mut engine =
        Engine::new_with_credentials(EngineConfig::default(), vec![], vault.clone()).unwrap();
    vault.fail_put.store(true, Ordering::SeqCst);
    let imports = vec![
        import("a", "Shop", None),
        import("b", "Shop", Some("hidden")),
    ];
    engine.profile_import(imports, 1).unwrap();
    let Event::ProfileFailed { error, .. } = event(&mut engine) else {
        panic!("the import must fail")
    };
    assert!(
        error.message.starts_with("Could not import Server b."),
        "{}",
        error.message
    );
    assert!(!error.message.contains("hidden"));
    let (profiles, folders) = listed(&mut engine);
    assert!(profiles.is_empty() && folders.is_empty());
}

struct SavedConnection {
    engine: Engine,
    vault: Arc<Vault>,
    profile: ConnectionProfile,
}

fn saved_connection(driver: impl DatabaseDriver + 'static) -> SavedConnection {
    let vault = Arc::new(Vault::default());
    let mut engine = Engine::new_with_credentials(
        EngineConfig::default(),
        vec![Arc::new(driver)],
        vault.clone(),
    )
    .unwrap();
    let profile = save(&mut engine, profile(), "old");
    SavedConnection {
        engine,
        vault,
        profile,
    }
}

fn accepting() -> PasswordDriver {
    PasswordDriver {
        received: Default::default(),
    }
}

struct RefusingDriver;
#[async_trait::async_trait]
impl DatabaseDriver for RefusingDriver {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(
        &self,
        _: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        Err(choscordb_driver_api::DriverError::new(
            choscordb_driver_api::ErrorKind::Authentication,
            "password authentication failed",
        ))
    }
}

impl SavedConnection {
    fn connect_and_save(&mut self, password: &str) {
        self.engine
            .connect_profile_saving_password(
                self.profile.clone(),
                ProfileSecrets {
                    database: Some(Secret::new(password)),
                    ..Default::default()
                },
                40,
            )
            .unwrap();
    }

    fn change(&mut self, edit: impl FnOnce(&mut ConnectionProfile)) {
        let mut changed = self.profile.clone();
        edit(&mut changed);
        self.engine.profile_save(changed, 30).unwrap();
        assert!(matches!(
            event(&mut self.engine),
            Event::ProfileSaved { .. }
        ));
    }

    fn outcome(&mut self) -> Result<ConnectionProfile, String> {
        loop {
            match event(&mut self.engine) {
                Event::ProfileSaved {
                    request_token: 40,
                    profile,
                    warning: None,
                } => return Ok(*profile),
                Event::ProfileFailed {
                    request_token: 40,
                    error,
                } => return Err(error.message),
                Event::Connected { .. } | Event::ProfileDeleted { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }

    fn stored(&mut self) -> Vec<ConnectionProfile> {
        listed(&mut self.engine).0
    }

    fn password(&mut self) -> String {
        let reference = self.stored()[0].credential_ref.clone().unwrap();
        self.vault.get(&reference).unwrap().expose().to_owned()
    }
}

#[test]
fn a_password_that_worked_is_saved_and_changes_nothing_else() {
    let mut saved = saved_connection(accepting());
    saved.connect_and_save("typed");
    let mut profile = saved.outcome().unwrap();
    assert_eq!(saved.password(), "typed");
    assert_eq!(saved.vault.items.lock().unwrap().len(), 1);
    assert_ne!(profile.credential_ref, saved.profile.credential_ref);
    profile.credential_ref = saved.profile.credential_ref.clone();
    assert_eq!(profile, saved.profile);
}

#[test]
fn a_password_that_the_server_refused_is_not_saved() {
    let mut saved = saved_connection(RefusingDriver);
    saved.connect_and_save("wrong");
    assert!(matches!(
        event(&mut saved.engine),
        Event::ConnectionFailed { .. }
    ));
    assert_eq!(saved.password(), "old");
}

#[test]
fn a_blank_password_keeps_the_saved_password() {
    let mut saved = saved_connection(accepting());
    saved.connect_and_save("");
    assert!(matches!(event(&mut saved.engine), Event::Connected { .. }));
    assert_eq!(saved.password(), "old");
}

#[test]
fn a_rename_during_the_connect_is_kept_with_the_password() {
    let mut saved = saved_connection(accepting());
    saved.change(|profile| profile.name = "Renamed".into());
    saved.connect_and_save("typed");
    assert_eq!(saved.outcome().unwrap().name, "Renamed");
    assert_eq!(saved.stored()[0].name, "Renamed");
    assert_eq!(saved.password(), "typed");
}

#[test]
fn a_connection_deleted_during_the_connect_stays_deleted() {
    let mut saved = saved_connection(accepting());
    saved
        .engine
        .profile_delete(saved.profile.id.clone(), 31)
        .unwrap();
    saved.connect_and_save("typed");
    assert_eq!(saved.outcome().unwrap_err(), "Connection no longer exists");
    assert!(saved.stored().is_empty());
    assert!(saved.vault.items.lock().unwrap().is_empty());
}

#[test]
fn a_password_is_not_saved_for_another_server() {
    let mut saved = saved_connection(accepting());
    saved.change(|profile| {
        let ProfileConfiguration::Postgres { host, .. } = &mut profile.configuration else {
            unreachable!()
        };
        *host = "other.example.com".into();
    });
    saved.connect_and_save("typed");
    assert_eq!(
        saved.outcome().unwrap_err(),
        "The connection changed while it opened."
    );
    assert_eq!(saved.password(), "old");
}

#[test]
fn a_newer_password_is_not_replaced() {
    let mut saved = saved_connection(accepting());
    save(&mut saved.engine, saved.profile.clone(), "newer");
    saved.connect_and_save("typed");
    assert!(saved.outcome().is_err());
    assert_eq!(saved.password(), "newer");
}

#[test]
fn a_password_that_the_credential_store_refuses_is_reported() {
    let mut saved = saved_connection(accepting());
    saved.vault.fail_put.store(true, Ordering::SeqCst);
    saved.connect_and_save("typed");
    assert!(saved.outcome().is_err());
    assert_eq!(saved.password(), "old");
}

#[test]
fn a_saved_password_keeps_the_proxy_password() {
    let mut saved = saved_connection(accepting());
    let ProfileConfiguration::Postgres { proxy, .. } = &mut saved.profile.configuration else {
        unreachable!()
    };
    *proxy = Some(choscordb_driver_api::SocksProxy {
        protocol: Default::default(),
        host: "proxy.example.com".into(),
        port: 1080,
        username: Some("agent".into()),
    });
    saved
        .engine
        .profile_save_with_secrets(
            saved.profile.clone(),
            CredentialUpdates {
                database: CredentialUpdate::Keep,
                ssh: CredentialUpdate::Keep,
                ssh_private_key: CredentialUpdate::Keep,
                tls: CredentialUpdate::Keep,
                proxy: CredentialUpdate::Replace(Secret::new("proxy-secret")),
                ssh_jumps: Default::default(),
                ssh_jump_private_keys: Default::default(),
            },
            32,
        )
        .unwrap();
    let Event::ProfileSaved { profile, .. } = event(&mut saved.engine) else {
        panic!("the proxy was not saved")
    };
    saved.profile = *profile;
    saved.connect_and_save("typed");
    let reference = saved.outcome().unwrap().proxy_credential_ref.unwrap();
    assert_eq!(
        saved.vault.get(&reference).unwrap().expose(),
        "proxy-secret"
    );
    assert_eq!(saved.password(), "typed");
}

#[test]
fn a_password_that_finds_a_full_queue_is_reported() {
    let vault = Arc::new(BlockingVault::default());
    let mut engine = Engine::new_with_credentials(
        EngineConfig {
            command_capacity: 1,
            ..Default::default()
        },
        vec![Arc::new(accepting())],
        vault.clone(),
    )
    .unwrap();
    let mut blocked = profile();
    blocked.credential_ref = Some("blocked".into());
    engine.connect_profile(blocked, None).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while vault.entered.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
    }
    engine.profile_list(1).unwrap();
    assert_eq!(engine.profile_list(2), Err(SubmitError::QueueFull));
    engine
        .connect_profile_saving_password(
            profile(),
            ProfileSecrets {
                database: Some(Secret::new("typed")),
                ..Default::default()
            },
            40,
        )
        .unwrap();
    assert!(matches!(event(&mut engine), Event::Connected { .. }));
    let Event::ProfileFailed {
        request_token: 40,
        error,
    } = event(&mut engine)
    else {
        panic!("the lost password was not reported")
    };
    assert_eq!(error.message, SubmitError::QueueFull.to_string());
    *vault.released.lock().unwrap() = true;
    vault.changed.notify_all();
}
