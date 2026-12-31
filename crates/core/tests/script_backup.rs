use choscordb_core::{BackupDirection, BackupRequest, Engine, EngineConfig, Event};
use choscordb_driver_api::*;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
#[path = "support/fake_server.rs"]
mod fake_server;
use fake_server::{FakeDriver, Fault, Shared, Tables};

const UNCHANGED: &str = "The database did not change.";
const ALL_OR_NONE: &str = "has all of the backup or none of it.";
const NO_FILE: &str = "No backup file was written.";
const LEFT: &str = "drop them: ";
const USER_TABLE: &str = "customers";
const PRODUCTS: [&str; 5] = ["oracle", "sqlserver", "clickhouse", "mongodb", "influxdb"];
const FAULTS: [Fault; 5] = [
    Fault::Refused,
    Fault::LostBefore,
    Fault::LostAfter,
    Fault::Cancelled,
    Fault::LosesOneRow,
];

fn options(id: &str) -> ConnectionOptions {
    macro_rules! options {
        ($variant:ident { $($field:ident: $value:expr),* }) => {
            ConnectionOptions::$variant {
                $($field: $value,)*
                host: "db.example".into(),
                port: 6000,
                user: "owner".into(),
                password: None,
                tls: TlsMode::Disable,
                root_certificate: None,
                tls_identity: None,
                proxy: None,
                proxy_secret: None,
                ssh: None,
                ssh_secret: None,
                ssh_jump_secrets: Default::default(),
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
            }
        };
    }
    match id {
        "oracle" => options!(Oracle {
            service: OracleService::ServiceName("SHOP".into())
        }),
        "sqlserver" => options!(SqlServer {
            database: "SHOP".into()
        }),
        "clickhouse" => options!(ClickHouse {
            database: "SHOP".into()
        }),
        id => options!(Nosql {
            engine: NosqlEngine::from_id(id).unwrap(),
            database: "SHOP".into()
        }),
    }
}

fn object(kind: &str, name: &str) -> BackupObject {
    BackupObject {
        label: name.into(),
        taken: Some(format!("TAKEN {name}")),
        create: vec![format!("CREATE {kind} {name}")],
        drop: Some(format!("DROP {kind} {name}")),
        belongs_to_table: kind == "TABLE",
        ..Default::default()
    }
}

fn table(name: &str) -> BackupObject {
    BackupObject {
        rows: Some(BackupRows {
            source: name.into(),
            columns: vec![BackupColumn::plain("id", "INTEGER")],
            insert: format!("INSERT INTO {name} (id) VALUES "),
            batch: BackupInsert::Direct,
            count: Some(format!("SELECT COUNT(*) FROM {name}")),
        }),
        ..object("TABLE", name)
    }
}

fn script() -> BackupScript {
    let late = |object: BackupObject| BackupObject {
        after_rows: true,
        ..object
    };
    let index = BackupObject {
        label: "the index of orders".into(),
        taken: None,
        create: vec!["ALTER TABLE orders ADD INDEX".into()],
        drop: None,
        belongs_to_table: true,
        ..late(BackupObject::default())
    };
    BackupScript {
        scope: "SHOP".into(),
        names_scope: false,
        objects: vec![
            table("people"),
            object("VIEW", "names"),
            table("orders"),
            index,
            late(object("TRIGGER", "audit")),
        ],
        left_out: Vec::new(),
    }
}

fn tables(rows: &[(&str, u64)]) -> Tables {
    let rows = rows.iter();
    rows.map(|(name, rows)| ((*name).to_owned(), *rows))
        .collect()
}

fn whole() -> Tables {
    tables(&[
        (USER_TABLE, 9),
        ("people", 2),
        ("names", 0),
        ("orders", 3),
        ("audit", 0),
    ])
}

struct Trial {
    id: &'static str,
    engine: Engine,
    server: Shared,
    connection: ConnectionId,
    folder: tempfile::TempDir,
}

type Ended = std::result::Result<Vec<String>, DriverError>;

impl Trial {
    fn new(id: &'static str) -> Self {
        let server = Shared::default();
        {
            let mut server = server.lock().unwrap();
            server.script = Some(script());
            server.tables = whole();
        }
        let driver = FakeDriver {
            id,
            server: server.clone(),
        };
        let config = EngineConfig {
            cancellation_grace: Duration::from_millis(500),
            ..Default::default()
        };
        let mut engine = Engine::new(config, vec![Arc::new(driver)]).unwrap();
        let connection = engine.connect(id, options(id)).unwrap();
        Self::until(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        Self {
            id,
            engine,
            server,
            connection,
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn until(engine: &mut Engine, wanted: impl Fn(&Event) -> bool) -> Event {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match engine.try_event() {
                Some(event) if wanted(&event) => return event,
                Some(_) => {}
                None => std::thread::sleep(Duration::from_micros(200)),
            }
            assert!(Instant::now() < deadline, "the engine sent no event");
        }
    }

    fn file(&self) -> std::path::PathBuf {
        self.folder.path().join("shop.backup")
    }

    fn set(&mut self, tables: Tables, faults: Vec<(usize, Fault)>) {
        let mut server = self.server.lock().unwrap();
        server.steps.clear();
        server.faults = faults;
        server.tables = tables;
        server.lost = false;
        drop(server);
        let id = self.id;
        let new = self.engine.connect(id, options(id)).unwrap();
        Self::until(&mut self.engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        let old = std::mem::replace(&mut self.connection, new);
        if self.engine.disconnect(old).is_ok() {
            Self::until(
                &mut self.engine,
                |event| matches!(event, Event::Disconnected { connection } if *connection == old),
            );
        }
    }

    fn start(&mut self, direction: BackupDirection, file: &Path, codes: &[&str]) -> Ended {
        let codes: Vec<String> = codes.iter().map(|code| (*code).to_owned()).collect();
        let request = BackupRequest::new(direction, file.to_str().unwrap(), "", &codes).unwrap();
        let run = self.engine.start_backup(self.connection, request).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut output = Vec::new();
        loop {
            if std::mem::take(&mut self.server.lock().unwrap().cancel) {
                self.engine.cancel_export(run).unwrap();
            }
            match self.engine.try_event() {
                Some(Event::BackupOutput { line, .. }) => output.push(line),
                Some(Event::BackupFinished { .. }) => return Ok(output),
                Some(Event::BackupFailed { error, .. }) => return Err(error),
                Some(_) => {}
                None => std::thread::sleep(Duration::from_micros(100)),
            }
            assert!(Instant::now() < deadline, "the job did not end");
        }
    }

    fn backup(&mut self, codes: &[&str]) -> Ended {
        self.start(BackupDirection::Backup, &self.file(), codes)
    }

    fn restore(&mut self, codes: &[&str]) -> Ended {
        self.start(BackupDirection::Restore, &self.file(), codes)
    }

    fn state(&self) -> (Tables, usize) {
        let server = self.server.lock().unwrap();
        (server.tables.clone(), server.steps.len())
    }

    fn files(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.folder.path()).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

fn before() -> Tables {
    tables(&[(USER_TABLE, 9)])
}

fn problem(ended: &Ended, after: &Tables) -> Option<String> {
    let correct = match ended {
        Ok(_) => *after == whole(),
        Err(error) if error.message.ends_with(UNCHANGED) => *after == before(),
        Err(error) if error.message.ends_with(ALL_OR_NONE) => {
            *after == before() || *after == whole()
        }
        Err(error) => error.message.rsplit_once(LEFT).is_some_and(|(_, named)| {
            let named = named.split_once(". ").map_or(named, |(names, _)| names);
            let named: Vec<&str> = named.split(", ").collect();
            let mut left = after.keys().filter(|name| *name != USER_TABLE);
            after.get(USER_TABLE) == Some(&9) && left.all(|name| named.contains(&&**name))
        }),
    };
    (!correct).then(|| format!("{ended:?} but the server has {after:?}"))
}

#[test]
fn a_restore_gives_back_each_object_and_row() {
    for id in PRODUCTS {
        let mut trial = Trial::new(id);
        let output = trial.backup(&["leave_out"]).unwrap();
        assert!(output.contains(&"orders: 3 rows".to_owned()), "{output:?}");
        trial.set(before(), Vec::new());
        let output = trial.restore(&[]).unwrap();
        assert!(output.contains(&"people: 2 rows".to_owned()), "{output:?}");
        assert_eq!(trial.state().0, whole(), "{id}");
        let error = trial.restore(&[]).unwrap_err();
        assert_eq!(
            error.message,
            "The database already has people. Rename or drop it, or restore into an empty database. The database did not change."
        );
        assert_eq!(trial.state().0, whole(), "{id}");
        if NosqlEngine::from_id(id).is_some() {
            continue;
        }
        trial.set(before(), Vec::new());
        trial.restore(&["tables_only"]).unwrap();
        let tables = trial.state().0;
        assert!(tables.contains_key("orders") && !tables.contains_key("names"));
    }
}

#[test]
fn no_fault_pair_hides_a_partial_restore() {
    let mut problems = Vec::new();
    for id in PRODUCTS {
        let mut trial = Trial::new(id);
        trial.backup(&[]).unwrap();
        trial.set(before(), Vec::new());
        trial.restore(&[]).unwrap();
        let steps = trial.state().1;
        let mut check = |trial: &mut Trial, faults: Vec<(usize, Fault)>| {
            let name = format!("{id} {faults:?}");
            trial.set(before(), faults);
            let ended = trial.restore(&[]);
            let (after, used) = trial.state();
            problems.extend(problem(&ended, &after).map(|text| format!("{name}: {text}")));
            used
        };
        for first in 0..steps {
            for fault in FAULTS {
                let used = check(&mut trial, vec![(first, fault)]);
                for second in first + 1..used {
                    for other in FAULTS {
                        check(&mut trial, vec![(first, fault), (second, other)]);
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_backup_that_fails_keeps_the_older_file() {
    for id in PRODUCTS {
        let mut trial = Trial::new(id);
        trial.backup(&["leave_out"]).unwrap();
        let older = std::fs::read(trial.file()).unwrap();
        let steps = trial.state().1;
        for step in 0..steps {
            for fault in FAULTS
                .into_iter()
                .filter(|fault| *fault != Fault::LosesOneRow)
            {
                trial.set(whole(), vec![(step, fault)]);
                let ended = trial.backup(&["leave_out"]);
                let place = format!("{id} {step} {fault:?}");
                match ended {
                    Ok(_) => {
                        trial.set(before(), Vec::new());
                        trial.restore(&[]).expect(&place);
                        assert_eq!(trial.state().0, whole(), "{place}");
                    }
                    Err(error) => {
                        assert!(error.message.ends_with(NO_FILE), "{place}: {error:?}");
                        assert_eq!(std::fs::read(trial.file()).unwrap(), older, "{place}");
                    }
                }
                assert_eq!(trial.files(), ["shop.backup"], "{place}");
            }
        }
    }
}

#[test]
fn parts_that_cannot_be_saved_stop_the_backup_or_are_named() {
    let mut trial = Trial::new("oracle");
    let part = "PHOTOS (its column FACE has a type that ChoscorDB cannot copy)";
    trial.server.lock().unwrap().script = Some(BackupScript {
        left_out: vec![part.into()],
        ..script()
    });
    let error = trial.backup(&[]).unwrap_err();
    assert_eq!(
        error.message,
        format!(
            "ChoscorDB cannot back up these parts of SHOP: {part}. To back up the rest, turn on \"Leave out the parts that ChoscorDB cannot back up\". No backup file was written."
        )
    );
    assert!(trial.files().is_empty());
    let output = trial.backup(&["leave_out"]).unwrap();
    assert!(output.contains(&format!("Left out: {part}")), "{output:?}");
}

#[test]
fn a_backup_goes_only_to_the_same_product_and_place() {
    let mut oracle = Trial::new("oracle");
    oracle.backup(&[]).unwrap();
    let mut other = Trial::new("clickhouse");
    other.set(before(), Vec::new());
    let file = oracle.file();
    let error = other
        .start(BackupDirection::Restore, &file, &[])
        .unwrap_err();
    assert_eq!(
        error.message,
        "This backup is from Oracle. Choose a connection of the same product. The database did not change."
    );
    let mut redis = Trial::new("redis");
    redis.backup(&[]).unwrap();
    let mut valkey = Trial::new("valkey");
    valkey.set(before(), Vec::new());
    valkey
        .start(BackupDirection::Restore, &redis.file(), &[])
        .unwrap();
    assert_eq!(valkey.state().0, whole());
    let mut mongodb = Trial::new("mongodb");
    let error = mongodb
        .start(BackupDirection::Restore, &redis.file(), &[])
        .unwrap_err();
    assert_eq!(
        error.message,
        "This backup is from Redis. Choose a connection of the same product. The database did not change."
    );
    other.set(whole(), Vec::new());
    other.server.lock().unwrap().script = Some(BackupScript {
        scope: "STORE".into(),
        names_scope: true,
        ..script()
    });
    other.backup(&[]).unwrap();
    other.set(before(), Vec::new());
    let error = other.restore(&[]).unwrap_err();
    assert_eq!(
        error.message,
        "A part of this backup names the database STORE. Restore into a database with that name. The connection uses SHOP. The database did not change."
    );
    std::fs::write(&file, "CREATE TABLE people").unwrap();
    let error = oracle.restore(&[]).unwrap_err();
    assert_eq!(
        error.message,
        "This file is not a backup that ChoscorDB wrote. The database did not change."
    );
}
