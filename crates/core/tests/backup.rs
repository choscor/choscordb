use choscordb_core::{
    BackupDirection, BackupFamily, BackupField, BackupPlan, BackupRequest, BackupTarget, Engine,
    Event, ToolLocations, backup_next_step, plan_backup,
};
use choscordb_driver_api::{ConnectionOptions, ErrorKind, Secret, SshTunnel, TlsMode};
use std::path::{Path, PathBuf};

fn server(driver: &str, tls: TlsMode, ssh: Option<SshTunnel>) -> ConnectionOptions {
    server_at(driver, "db.example", "shop", tls, ssh)
}

fn server_at(
    driver: &str,
    host: &str,
    database: &str,
    tls: TlsMode,
    ssh: Option<SshTunnel>,
) -> ConnectionOptions {
    macro_rules! options {
        ($variant:ident) => {
            ConnectionOptions::$variant {
                proxy: None,
                proxy_secret: None,
                host: host.into(),
                port: 6000,
                database: database.into(),
                user: "owner".into(),
                password: Some(Secret::new("p4ss")),
                ssh_secret: None,
                ssh_jump_secrets: Default::default(),
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
                tls,
                root_certificate: Some("/certs/root.pem".into()),
                tls_identity: None,
                ssh,
            }
        };
    }
    match driver {
        "postgres" => options!(Postgres),
        "mysql" => options!(Mysql),
        "clickhouse" => options!(ClickHouse),
        _ => options!(Mariadb),
    }
}

fn request(
    _driver: &str,
    direction: BackupDirection,
    file: &Path,
    folder: &Path,
    codes: &[&str],
) -> BackupRequest {
    let codes: Vec<String> = codes.iter().map(|code| (*code).to_owned()).collect();
    BackupRequest::new(
        direction,
        file.to_str().unwrap(),
        folder.to_str().unwrap(),
        &codes,
    )
    .unwrap()
}

fn tool_folder(names: &[&str]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for name in names {
        std::fs::write(
            folder
                .path()
                .join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
            "",
        )
        .unwrap();
    }
    folder
}

fn tool(plan: BackupPlan) -> choscordb_core::ToolCommand {
    match plan {
        BackupPlan::Tool(command) => command,
        other => panic!("{other:?}"),
    }
}

fn exe(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn each_driver_lists_its_options_with_defaults() {
    let codes = |driver, direction| -> Vec<(&str, bool)> {
        BackupFamily::from_driver(driver)
            .unwrap()
            .options(direction)
            .iter()
            .map(|option| (option.code, option.default))
            .collect()
    };
    assert_eq!(
        codes("postgres", BackupDirection::Backup),
        [
            ("custom_format", true),
            ("schema_only", false),
            ("data_only", false),
            ("clean", false),
            ("create", false),
            ("no_owner", false),
        ]
    );
    assert_eq!(
        codes("postgres", BackupDirection::Restore)[..2],
        [("backup_first", true), ("single_transaction", true)]
    );
    assert_eq!(codes("mariadb", BackupDirection::Backup).len(), 7);
    assert_eq!(
        codes("mysql", BackupDirection::Restore),
        [("backup_first", true), ("force", false)]
    );
    assert_eq!(
        codes("sqlite", BackupDirection::Restore),
        [("backup_first", true)]
    );
    assert!(codes("sqlite", BackupDirection::Backup).is_empty());
}

#[test]
fn a_path_problem_names_its_field_before_the_backup_starts() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("shop.dump");
    let file = file.to_str().unwrap();
    let missing = folder.path().join("none/shop.dump");
    let field = |direction, file: &str, tools: &str| {
        BackupRequest::problem(BackupFamily::Postgres, direction, file, tools)
            .map(|(field, _)| field)
    };
    let backup = BackupDirection::Backup;
    assert_eq!(field(backup, "", ""), Some(BackupField::File));
    assert_eq!(field(backup, file, ""), None);
    assert_eq!(field(backup, file, "bin"), Some(BackupField::ToolFolder));
    assert_eq!(
        field(backup, missing.to_str().unwrap(), ""),
        Some(BackupField::File)
    );
    assert_eq!(
        field(BackupDirection::Restore, file, ""),
        Some(BackupField::File)
    );
}

#[test]
fn only_a_database_copy_needs_a_new_file() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("shop.backup");
    std::fs::write(&file, "old").unwrap();
    let problem = |driver| {
        let family = BackupFamily::from_driver(driver).unwrap();
        BackupRequest::problem(family, BackupDirection::Backup, file.to_str().unwrap(), "")
    };
    for (driver, name) in [("sqlite", "SQLite"), ("duckdb", "DuckDB")] {
        let message = format!("Choose a new file. {name} cannot back up into an existing file.");
        assert_eq!(problem(driver), Some((BackupField::File, message)));
    }
    for driver in ["postgres", "mysql", "mariadb", "oracle", "redis"] {
        assert_eq!(problem(driver), None, "{driver}");
    }
}

#[test]
fn the_extension_names_the_kind_of_backup() {
    let extension = |driver, options: &[&str]| {
        let options: Vec<_> = options.iter().map(|code| (*code).to_owned()).collect();
        BackupFamily::from_driver(driver)
            .unwrap()
            .extension(&options)
    };
    assert_eq!(extension("postgres", &["custom_format"]), "dump");
    assert_eq!(extension("postgres", &["clean"]), "sql");
    assert_eq!(extension("mysql", &[]), "sql");
    assert_eq!(extension("sqlite", &[]), "sqlite");
    assert_eq!(extension("duckdb", &[]), "duckdb");
    assert_eq!(extension("clickhouse", &[]), "backup");
}

#[test]
fn a_client_tool_failure_gives_the_step_that_solves_it() {
    let version = backup_next_step(
        "pg_dump stopped with exit code 1: aborting because of server version mismatch.",
    );
    assert!(version.unwrap().starts_with("Choose a tool folder"));
    let exists =
        backup_next_step("pg_restore stopped with exit code 1: relation \"t\" already exists.");
    assert!(exists.unwrap().starts_with("Turn on"));
    assert_eq!(
        backup_next_step("mysql stopped with exit code 1: denied."),
        None
    );
}

#[test]
fn requests_reject_bad_paths() {
    let new =
        |direction, file, folder| BackupRequest::new(direction, file, folder, &[]).unwrap_err();
    let backup = BackupDirection::Backup;
    assert_eq!(new(backup, " ", ""), "Choose a backup file.");
    assert_eq!(
        new(backup, "shop.dump", ""),
        "Enter the full path of the file."
    );
    assert_eq!(
        new(backup, "/tmp/a.dump", "bin"),
        "Enter the full path of the tool folder."
    );
    assert_eq!(BackupFamily::from_driver("unknown"), None);
    for (driver, family) in [
        ("sqlite", BackupFamily::Sqlite),
        ("duckdb", BackupFamily::Duckdb),
    ] {
        assert_eq!(BackupFamily::from_driver(driver), Some(family));
    }
}

#[test]
fn options_are_checked_against_the_connected_database() {
    let tools = tool_folder(&["mysqldump", "pg_dump"]);
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("shop.sql");
    let plan = |driver: &str, codes: &[&str]| {
        plan_backup(
            &BackupTarget::from_options(&server(driver, TlsMode::Prefer, None)),
            &request(driver, BackupDirection::Backup, &file, tools.path(), codes),
            &[],
        )
        .unwrap_err()
    };
    let error = plan("mysql", &["custom_format"]);
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    assert_eq!(error.message, "MySQL has no backup option custom_format.");
    assert_eq!(
        plan("postgres", &["schema_only", "data_only"]).message,
        "Choose schema only or data only, not both."
    );
}

#[test]
fn postgres_backup_runs_pg_dump_with_the_connection_settings() {
    let tools = tool_folder(&["pg_dump"]);
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("shop.dump");
    let target = BackupTarget::from_options(&server("postgres", TlsMode::VerifyFull, None));
    let command = tool(
        plan_backup(
            &target,
            &request(
                "postgres",
                BackupDirection::Backup,
                &file,
                Path::new(""),
                &["no_owner", "custom_format"],
            ),
            &[tools.path().to_path_buf()],
        )
        .unwrap(),
    );
    assert_eq!(command.program, exe(tools.path(), "pg_dump"));
    assert_eq!(
        command.args,
        [
            "--host=db.example".to_owned(),
            "--port=6000".into(),
            "--username=owner".into(),
            "--dbname=dbname='shop'".into(),
            "--no-password".into(),
            "--verbose".into(),
            "--format=custom".into(),
            "--no-owner".into(),
            format!("--file={}", file.display()),
        ]
    );
    assert_eq!(
        command.env,
        [
            ("PGSSLMODE", "verify-full".to_owned()),
            ("PGSSLROOTCERT", "/certs/root.pem".into()),
        ]
    );
    assert_eq!(command.password_env, "PGPASSWORD");
    assert_eq!(command.password.as_ref().unwrap().expose(), "p4ss");
    assert!(command.preview().starts_with("$ PGPASSWORD=<hidden> "));
    assert!(!command.preview().contains("p4ss"));

    let plain = tool(
        plan_backup(
            &target,
            &request(
                "postgres",
                BackupDirection::Backup,
                &file,
                Path::new(""),
                &[],
            ),
            &[tools.path().to_path_buf()],
        )
        .unwrap(),
    );
    assert!(plain.args.contains(&"--format=plain".to_owned()));
}

#[test]
fn a_missing_tool_names_the_tool_and_the_fix() {
    let empty = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("shop.dump");
    let target = BackupTarget::from_options(&server("postgres", TlsMode::Prefer, None));
    let error = plan_backup(
        &target,
        &request(
            "postgres",
            BackupDirection::Backup,
            &file,
            Path::new(""),
            &[],
        ),
        &[empty.path().to_path_buf()],
    )
    .unwrap_err();
    assert_eq!(
        error.message,
        "pg_dump was not found. Install the PostgreSQL client tools, or choose the folder that contains them."
    );
    let error = plan_backup(
        &target,
        &request(
            "postgres",
            BackupDirection::Backup,
            &file,
            empty.path(),
            &[],
        ),
        &[],
    )
    .unwrap_err();
    assert_eq!(
        error.message,
        format!(
            "pg_dump is not in {}. Choose the folder that contains the PostgreSQL client tools.",
            empty.path().display()
        )
    );
}

#[test]
fn the_newest_installed_client_is_found_without_path() {
    let computer = tempfile::tempdir().unwrap();
    let file_name = |name: &str| format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let install = |folder: &str, tool: &str| {
        let bin = computer.path().join(folder);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(file_name(tool)), "").unwrap();
        bin
    };
    let programs = computer.path().join("Program Files");
    let locations = ToolLocations {
        root: computer.path().to_path_buf(),
        programs: Some(programs),
    };
    let found = |family, tool: &str, path: Option<&Path>| {
        locations
            .folders(family, path.map(Path::as_os_str))
            .into_iter()
            .find(|folder| folder.join(file_name(tool)).is_file())
    };
    assert_eq!(found(BackupFamily::Postgres, "pg_dump", None), None);

    let shared = install("opt/homebrew/bin", "pg_dump");
    assert_eq!(found(BackupFamily::Postgres, "pg_dump", None), Some(shared));
    for (family, tool, older, newest) in [
        (
            BackupFamily::Postgres,
            "pg_dump",
            "Program Files/PostgreSQL/9.6/bin",
            "Program Files/PostgreSQL/17/bin",
        ),
        (
            BackupFamily::Postgres,
            "pg_dump",
            "Applications/Postgres.app/Contents/Versions/latest/bin",
            "opt/homebrew/opt/postgresql@18/bin",
        ),
        (
            BackupFamily::Mysql,
            "mysqldump",
            "Program Files/MySQL/MySQL Server 8.0/bin",
            "Program Files/MySQL/MySQL Server 8.4/bin",
        ),
        (
            BackupFamily::Mariadb,
            "mariadb-dump",
            "opt/homebrew/opt/mariadb/bin",
            "Program Files/MariaDB 11.4/bin",
        ),
    ] {
        install(older, tool);
        let newest = install(newest, tool);
        assert_eq!(found(family, tool, None), Some(newest), "{tool}");
    }
    let chosen = install("chosen", "pg_dump");
    assert_eq!(
        found(BackupFamily::Postgres, "pg_dump", Some(&chosen)),
        Some(chosen)
    );
}

#[test]
fn pg_restore_accepts_only_archives() {
    let tools = tool_folder(&["pg_restore"]);
    let files = tempfile::tempdir().unwrap();
    let plain = files.path().join("plain.sql");
    std::fs::write(&plain, "CREATE TABLE t (a int);").unwrap();
    let archive = files.path().join("shop.dump");
    std::fs::write(&archive, b"PGDMP\x01\x0e").unwrap();
    let target = BackupTarget::from_options(&server("postgres", TlsMode::Disable, None));
    let plan = |file: &Path| {
        plan_backup(
            &target,
            &request(
                "postgres",
                BackupDirection::Restore,
                file,
                tools.path(),
                &["single_transaction", "clean"],
            ),
            &[],
        )
    };
    assert_eq!(
        plan(&plain).unwrap_err().message,
        "pg_restore needs a custom or tar archive. Run a plain SQL backup with Run SQL file."
    );
    let command = tool(plan(&archive).unwrap());
    assert_eq!(
        command.args[6..],
        [
            "--single-transaction".to_owned(),
            "--clean".into(),
            "--if-exists".into(),
            archive.to_str().unwrap().into(),
        ]
    );
    assert_eq!(command.env[0], ("PGSSLMODE", "disable".to_owned()));
    assert_eq!(
        plan(&files.path().join("gone.dump")).unwrap_err().message,
        format!(
            "{} is not a file.",
            files.path().join("gone.dump").display()
        )
    );
}

#[test]
fn mysql_and_mariadb_use_their_own_tools_and_tls_flags() {
    let tools = tool_folder(&["mysqldump", "mysql"]);
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("shop.sql");
    std::fs::write(&file, "SELECT 1;").unwrap();
    let mysql = BackupTarget::from_options(&server("mysql", TlsMode::VerifyCa, None));
    let backup = tool(
        plan_backup(
            &mysql,
            &request(
                "mysql",
                BackupDirection::Backup,
                &file,
                tools.path(),
                &["triggers", "schema_only"],
            ),
            &[],
        )
        .unwrap(),
    );
    assert_eq!(backup.program, exe(tools.path(), "mysqldump"));
    assert_eq!(
        backup.args,
        [
            "--host=db.example".to_owned(),
            "--port=6000".into(),
            "--protocol=TCP".into(),
            "--user=owner".into(),
            "--ssl-mode=VERIFY_CA".into(),
            "--ssl-ca=/certs/root.pem".into(),
            "--verbose".into(),
            "--comments".into(),
            "--loose-set-gtid-purged=OFF".into(),
            "--skip-routines".into(),
            "--triggers".into(),
            "--skip-events".into(),
            "--no-data".into(),
            "--skip-add-drop-table".into(),
            format!("--result-file={}", file.display()),
            "shop".into(),
        ]
    );
    assert_eq!(backup.password_env, "MYSQL_PWD");
    assert_eq!(backup.password.as_ref().unwrap().expose(), "p4ss");
    assert_eq!(backup.stdin, None);

    let mariadb = BackupTarget::from_options(&server("mariadb", TlsMode::Require, None));
    let other = request(
        "mariadb",
        BackupDirection::Restore,
        &file,
        tools.path(),
        &[],
    );
    let error = plan_backup(&mariadb, &other, &[]).unwrap_err();
    assert!(error.message.starts_with("mariadb is not in "), "{error}");
    let native = tool_folder(&["mariadb-dump", "mariadb"]);
    let restore = tool(
        plan_backup(
            &mariadb,
            &request(
                "mariadb",
                BackupDirection::Restore,
                &file,
                native.path(),
                &["force"],
            ),
            &[],
        )
        .unwrap(),
    );
    assert_eq!(restore.program, exe(native.path(), "mariadb"));
    assert_eq!(
        restore.args[4..],
        [
            "--ssl".to_owned(),
            "--ssl-ca=/certs/root.pem".into(),
            "--binary-mode".into(),
            "--database=shop".into(),
            "--force".into(),
        ]
    );
    assert_eq!(restore.stdin.as_deref(), Some(file.as_path()));
    assert!(
        restore
            .preview()
            .ends_with(&format!("< {}", file.display()))
    );

    let dump = tool(
        plan_backup(
            &mariadb,
            &request(
                "mariadb",
                BackupDirection::Backup,
                &out.path().join("new.sql"),
                native.path(),
                &[],
            ),
            &[],
        )
        .unwrap(),
    );
    assert_eq!(dump.program, exe(native.path(), "mariadb-dump"));
}

#[test]
fn tunnels_and_proxies_are_unavailable() {
    let tunnel = SshTunnel {
        host: "bastion".into(),
        port: 22,
        user: "ops".into(),
        authentication: choscordb_driver_api::SshAuthentication::Agent,
        identity_file: None,
        identity_source: Default::default(),
        options: Default::default(),
    };
    let target = BackupTarget::from_options(&server("postgres", TlsMode::Prefer, Some(tunnel)));
    let out = tempfile::tempdir().unwrap();
    let error = plan_backup(
        &target,
        &request(
            "postgres",
            BackupDirection::Backup,
            &out.path().join("a.dump"),
            Path::new(""),
            &[],
        ),
        &[],
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
    assert_eq!(
        error.message,
        "Backup and restore cannot use an SSH tunnel. The client tools connect to the server directly."
    );
}

#[test]
fn a_connection_without_a_client_tool_writes_a_script() {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("shop.backup");
    let target = BackupTarget::from_options(&server("clickhouse", TlsMode::Prefer, None));
    let plan = |codes: &[&str]| {
        let backup = BackupDirection::Backup;
        let request = request("clickhouse", backup, &file, Path::new(""), codes);
        plan_backup(&target, &request, &[])
    };
    let BackupPlan::Script(script) = plan(&["leave_out"]).unwrap() else {
        panic!("a ClickHouse backup uses no tool");
    };
    assert!(script.leave_out && script.file == file);
    assert_eq!(
        plan(&["same_moment"]).unwrap_err().message,
        "ClickHouse has no backup option same_moment."
    );
}

fn wait(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(event) = engine.try_event()
            && predicate(&event)
        {
            return event;
        }
        assert!(std::time::Instant::now() < until, "event timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn the_engine_backs_up_a_sqlite_database_into_a_new_file() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("db.sqlite");
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch("CREATE TABLE t (a INTEGER); INSERT INTO t VALUES (1), (2);")
        .unwrap();
    let mut engine = Engine::new(
        Default::default(),
        vec![std::sync::Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: database,
                read_only: true,
            },
        )
        .unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    let backup = dir.path().join("it's backup.sqlite");
    let settled = |event: &Event| {
        matches!(
            event,
            Event::BackupOutput { .. } | Event::BackupFinished { .. } | Event::BackupFailed { .. }
        )
    };
    let start = |engine: &mut Engine| {
        engine
            .start_backup(
                connection,
                request(
                    "sqlite",
                    BackupDirection::Backup,
                    &backup,
                    Path::new(""),
                    &[],
                ),
            )
            .unwrap()
    };
    let run = start(&mut engine);
    let Event::BackupOutput { run: shown, line } = wait(&mut engine, settled) else {
        panic!("no output");
    };
    assert_eq!(shown, run);
    assert!(line.starts_with("VACUUM INTO '"), "{line}");
    let Event::BackupOutput { line, .. } = wait(&mut engine, settled) else {
        panic!("no output");
    };
    assert_eq!(line, format!("Saved the backup as {}", backup.display()));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    let event = wait(&mut engine, settled);
    assert!(
        matches!(event, Event::BackupFinished { run: done, kept: None, .. } if done == run),
        "{event:?}"
    );
    let rows: i64 = rusqlite::Connection::open(&backup)
        .unwrap()
        .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 2);

    start(&mut engine);
    let event = wait(&mut engine, |event| {
        matches!(
            event,
            Event::BackupFinished { .. } | Event::BackupFailed { .. }
        )
    });
    assert!(
        matches!(&event, Event::BackupFailed { error, .. }
            if error.message == "Choose a new file. SQLite cannot back up into an existing file. No backup file was written."),
        "{event:?}"
    );
}

#[test]
fn local_mysql_uses_tcp_and_postgres_quotes_the_database() {
    let tools = tool_folder(&["mysqldump", "pg_dump"]);
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("shop.sql");
    let command = |driver: &str, database: &str| {
        tool(
            plan_backup(
                &BackupTarget::from_options(&server_at(
                    driver,
                    "localhost",
                    database,
                    TlsMode::Prefer,
                    None,
                )),
                &request(driver, BackupDirection::Backup, &file, tools.path(), &[]),
                &[],
            )
            .unwrap(),
        )
    };
    let mysql = command("mysql", "shop");
    assert_eq!(
        mysql.args[..4],
        [
            "--host=localhost".to_owned(),
            "--port=6000".into(),
            "--protocol=TCP".into(),
            "--user=owner".into(),
        ]
    );
    let postgres = command("postgres", r"host=evil it's\x");
    assert!(
        postgres
            .args
            .contains(&r"--dbname=dbname='host=evil it\'s\\x'".to_owned()),
        "{:?}",
        postgres.args
    );
}

#[cfg(unix)]
const FAKE_PG_TOOL: &str = "#!/bin/sh\necho \"password=$PGPASSWORD\"\nfor arg in \"$@\"; do case \"$arg\" in --file=*) printf PGDMP > \"${arg#--file=}\";; esac; done\n";

struct LocalDriver;
#[async_trait::async_trait]
impl choscordb_driver_api::DatabaseDriver for LocalDriver {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn capabilities(&self) -> choscordb_driver_api::DriverCapabilities {
        Default::default()
    }
    async fn connect(
        &self,
        _: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn choscordb_driver_api::Connection>> {
        choscordb_driver_sqlite::SqliteDriver
            .connect(ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            })
            .await
    }
}

struct SavedPassword;
impl choscordb_credentials::CredentialStore for SavedPassword {
    fn get(&self, reference: &str) -> choscordb_credentials::Result<choscordb_credentials::Secret> {
        assert_eq!(reference, "saved-ref");
        Ok(choscordb_credentials::Secret::new("saved-password"))
    }
    fn put(&self, _: &str, _: &choscordb_credentials::Secret) -> choscordb_credentials::Result<()> {
        panic!("a backup must not save a credential")
    }
    fn delete(&self, _: &str) -> choscordb_credentials::Result<()> {
        panic!("a backup must not delete a credential")
    }
}

#[cfg(unix)]
#[test]
fn saved_profiles_give_the_tool_their_password_and_keep_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let tools = tempfile::tempdir().unwrap();
    for name in ["pg_dump", "pg_restore"] {
        let script = tools.path().join(name);
        std::fs::write(&script, FAKE_PG_TOOL).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = tempfile::tempdir().unwrap();
    let archive = out.path().join("shop.dump");
    std::fs::write(&archive, b"PGDMP").unwrap();
    for safety in ["silent", "read_only"] {
        let profile: choscordb_core::ConnectionProfile =
            serde_json::from_value(serde_json::json!({
                "id":"saved", "name":"Saved", "credential_ref":"saved-ref", "safety":safety,
                "configuration":{"driver":"postgres", "host":"db.example", "port":5432,
                    "database":"shop", "user":"alice", "tls":{"mode":"Disable"}}
            }))
            .unwrap();
        let mut engine = Engine::new_with_credentials(
            Default::default(),
            vec![std::sync::Arc::new(LocalDriver)],
            std::sync::Arc::new(SavedPassword),
        )
        .unwrap();
        let connection = engine.connect_profile(profile, None).unwrap();
        wait(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        let mut run = |direction, file: &Path| {
            engine
                .start_backup(
                    connection,
                    request("postgres", direction, file, tools.path(), &[]),
                )
                .unwrap();
            let mut lines = Vec::new();
            loop {
                match wait(&mut engine, |event| {
                    matches!(
                        event,
                        Event::BackupOutput { .. }
                            | Event::BackupFinished { .. }
                            | Event::BackupFailed { .. }
                    )
                }) {
                    Event::BackupOutput { line, .. } => lines.push(line),
                    Event::BackupFinished { .. } => return Ok(lines),
                    Event::BackupFailed { error, .. } => return Err(error),
                    _ => unreachable!(),
                }
            }
        };
        let lines = run(BackupDirection::Backup, &out.path().join("new.dump")).unwrap();
        assert!(lines[0].starts_with("$ PGPASSWORD=<hidden> "), "{lines:?}");
        assert_eq!(lines[1], "password=saved-password");
        let restored = run(BackupDirection::Restore, &archive);
        if safety == "read_only" {
            let error = restored.unwrap_err();
            assert_eq!(error.kind, ErrorKind::Unsupported);
            assert_eq!(
                error.message,
                "This connection is read-only. A restore can change data."
            );
        } else {
            assert_eq!(restored.unwrap()[1], "password=saved-password");
        }
    }
}

struct SwitchingDriver;
#[async_trait::async_trait]
impl choscordb_driver_api::DatabaseDriver for SwitchingDriver {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn capabilities(&self) -> choscordb_driver_api::DriverCapabilities {
        Default::default()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn choscordb_driver_api::Connection>> {
        if matches!(&options, ConnectionOptions::Postgres { database, .. } if database == "gone") {
            return Err(choscordb_driver_api::DriverError::new(
                ErrorKind::Connection,
                "database \"gone\" does not exist",
            ));
        }
        LocalDriver.connect(options).await
    }
}

#[cfg(unix)]
#[test]
fn a_failed_database_switch_keeps_the_backup_target_of_the_open_database() {
    use std::os::unix::fs::PermissionsExt;
    let tools = tempfile::tempdir().unwrap();
    let script = tools.path().join("pg_dump");
    std::fs::write(&script, FAKE_PG_TOOL).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = tempfile::tempdir().unwrap();
    let profile = |database: &str| -> choscordb_core::ConnectionProfile {
        serde_json::from_value(serde_json::json!({
            "id":"saved", "name":"Saved", "credential_ref":"saved-ref",
            "configuration":{"driver":"postgres", "host":"db.example", "port":5432,
                "database":database, "user":"alice", "tls":{"mode":"Disable"}}
        }))
        .unwrap()
    };
    let secrets = || choscordb_core::ProfileSecrets {
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        ssh_jumps: Default::default(),
        database: None,
        ssh: None,
        tls: None,
        proxy: None,
    };
    let mut engine = Engine::new_with_credentials(
        Default::default(),
        vec![std::sync::Arc::new(SwitchingDriver)],
        std::sync::Arc::new(SavedPassword),
    )
    .unwrap();
    let connection = engine.connect_profile(profile("shop"), None).unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    let command = |engine: &mut Engine, file: &str| {
        engine
            .start_backup(
                connection,
                request(
                    "postgres",
                    BackupDirection::Backup,
                    &out.path().join(file),
                    tools.path(),
                    &[],
                ),
            )
            .unwrap();
        match wait(engine, |event| {
            matches!(
                event,
                Event::BackupOutput { .. } | Event::BackupFailed { .. }
            )
        }) {
            Event::BackupOutput { line, .. } => line,
            Event::BackupFailed { error, .. } => panic!("{}", error.message),
            _ => unreachable!(),
        }
    };
    engine
        .switch_profile_database(connection, profile("gone"), secrets(), 4)
        .unwrap();
    wait(&mut engine, |event| {
        matches!(
            event,
            Event::DatabaseSwitchFailed {
                request_token: 4,
                ..
            }
        )
    });
    let line = command(&mut engine, "after-failure.dump");
    assert!(line.contains("shop") && !line.contains("gone"), "{line}");
    engine
        .switch_profile_database(connection, profile("other"), secrets(), 5)
        .unwrap();
    wait(&mut engine, |event| {
        matches!(
            event,
            Event::DatabaseSwitched {
                request_token: 5,
                ..
            }
        )
    });
    let line = command(&mut engine, "after-switch.dump");
    assert!(line.contains("other") && !line.contains("shop"), "{line}");
}

fn settled(event: &Event) -> bool {
    matches!(
        event,
        Event::BackupFinished { .. } | Event::BackupFailed { .. }
    )
}

fn error_of(event: Event) -> choscordb_driver_api::DriverError {
    match event {
        Event::BackupFailed { error, .. } => error,
        other => panic!("{other:?}"),
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
struct FakeTools {
    folder: tempfile::TempDir,
    files: tempfile::TempDir,
    engine: Engine,
    connection: choscordb_driver_api::ConnectionId,
}

#[cfg(unix)]
impl FakeTools {
    fn new(driver: &'static str, scripts: &[(&str, &str)]) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        for (name, script) in scripts {
            let path = folder.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut engine = Engine::new(
            Default::default(),
            vec![std::sync::Arc::new(NamedDriver(driver))],
        )
        .unwrap();
        let connection = engine
            .connect(driver, server(driver, TlsMode::Prefer, None))
            .unwrap();
        wait(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        Self {
            folder,
            files: tempfile::tempdir().unwrap(),
            engine,
            connection,
        }
    }

    fn start(&mut self, direction: BackupDirection, file: &str, codes: &[&str]) {
        let request = request(
            "",
            direction,
            &self.files.path().join(file),
            self.folder.path(),
            codes,
        );
        self.engine.start_backup(self.connection, request).unwrap();
    }

    fn run(&mut self, direction: BackupDirection, file: &str, codes: &[&str]) -> Event {
        self.start(direction, file, codes);
        wait(&mut self.engine, settled)
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.files.path().join(file), text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.files.path().join(file)).unwrap()
    }
}

struct NamedDriver(&'static str);
#[async_trait::async_trait]
impl choscordb_driver_api::DatabaseDriver for NamedDriver {
    fn id(&self) -> &'static str {
        self.0
    }
    fn capabilities(&self) -> choscordb_driver_api::DriverCapabilities {
        Default::default()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn choscordb_driver_api::Connection>> {
        LocalDriver.connect(options).await
    }
}

#[cfg(unix)]
const OUTPUT_FILE: &str =
    r#"for arg in "$@"; do case "$arg" in --file=*|--result-file=*) out="${arg#*=}";; esac; done"#;

#[cfg(unix)]
#[test]
fn a_failed_or_incomplete_backup_keeps_the_older_file() {
    for (script, message) in [
        (
            "printf 'half' > \"$out\"; exit 1",
            "pg_dump stopped with exit code 1. The output shows the cause. No backup file was written.",
        ),
        (
            "printf 'half' > \"$out\"; exit 0",
            "The client tool ended without an error, but the backup is incomplete. No backup file was written.",
        ),
    ] {
        let script = format!("{OUTPUT_FILE}\n{script}");
        let mut tools = FakeTools::new("postgres", &[("pg_dump", &script)]);
        tools.write("shop.dump", "the older backup");
        let event = tools.run(BackupDirection::Backup, "shop.dump", &[]);
        assert_eq!(error_of(event).message, message);
        assert_eq!(tools.read("shop.dump"), "the older backup");
        assert_eq!(names(tools.files.path()), ["shop.dump"]);
    }
}

#[cfg(unix)]
#[test]
fn a_cancelled_backup_leaves_no_file_and_keeps_the_older_one() {
    let script = format!("{OUTPUT_FILE}\nprintf half > \"$out\"; echo writing; exec sleep 30");
    let mut tools = FakeTools::new("mysql", &[("mysqldump", &script)]);
    tools.write("shop.sql", "the older backup");
    tools.start(BackupDirection::Backup, "shop.sql", &[]);
    let event = wait(
        &mut tools.engine,
        |event| matches!(event, Event::BackupOutput { line, .. } if line == "writing"),
    );
    let Event::BackupOutput { run, .. } = event else {
        unreachable!()
    };
    tools.engine.cancel_export(run).unwrap();
    let error = error_of(wait(&mut tools.engine, settled));
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert_eq!(
        error.message,
        "The backup was cancelled. No backup file was written."
    );
    assert_eq!(tools.read("shop.sql"), "the older backup");
    assert_eq!(names(tools.files.path()), ["shop.sql"]);
}

#[cfg(unix)]
#[test]
fn a_mysql_restore_refuses_a_cut_file_and_reports_skipped_errors() {
    let ran = "cat > /dev/null; echo ran";
    let mut tools = FakeTools::new("mysql", &[("mysql", ran)]);
    tools.write("cut.sql", "-- MySQL dump 10.13\nCREATE TABLE a (id int);\n");
    let error = error_of(tools.run(BackupDirection::Restore, "cut.sql", &[]));
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    assert!(
        error.message.starts_with("The backup file is incomplete"),
        "{}",
        error.message
    );

    let skips = "cat > /dev/null; echo 'ERROR 1146 (42S02) at line 1: no table' >&2; exit 0";
    let mut tools = FakeTools::new("mysql", &[("mysql", skips)]);
    tools.write("other.sql", "INSERT INTO nope VALUES (1);\n");
    let error = error_of(tools.run(BackupDirection::Restore, "other.sql", &["force"]));
    assert_eq!(
        error.message,
        "mysql continued after errors (1). The output shows each error. The database can contain part of the backup."
    );
}

#[cfg(unix)]
#[test]
fn a_restore_keeps_a_copy_first_and_names_it_after_a_failure() {
    let dump = format!("{OUTPUT_FILE}\nprintf '%s\\n' '-- Dump completed' > \"$out\"");
    let fails = "cat > /dev/null; exit 1";
    let mut tools = FakeTools::new("mysql", &[("mysqldump", &dump), ("mysql", fails)]);
    tools.write("shop.sql", "SELECT 1;\n");
    let error = error_of(tools.run(BackupDirection::Restore, "shop.sql", &["backup_first"]));
    let copy = tools.files.path().join("shop.before-restore.sql");
    assert_eq!(
        error.message,
        format!(
            "mysql stopped with exit code 1. The output shows the cause. The database can contain part of the backup. The database before the restore is in {}.",
            copy.display()
        )
    );
    assert_eq!(tools.read("shop.before-restore.sql"), "-- Dump completed\n");

    let mut tools = FakeTools::new("mysql", &[("mysqldump", "exit 2"), ("mysql", "echo ran")]);
    tools.write("shop.sql", "SELECT 1;\n");
    let error = error_of(tools.run(BackupDirection::Restore, "shop.sql", &["backup_first"]));
    assert!(
        error
            .message
            .ends_with("so the restore did not start. The database did not change."),
        "{}",
        error.message
    );
    assert_eq!(names(tools.files.path()), ["shop.sql"]);
}

#[test]
fn the_engine_restores_a_sqlite_database_and_keeps_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (database, backup) = (dir.path().join("db.sqlite"), dir.path().join("old.sqlite"));
    for (file, sql) in [
        (
            &backup,
            "CREATE TABLE t (a INTEGER); INSERT INTO t VALUES (1), (2);",
        ),
        (&database, "CREATE TABLE later (b INTEGER);"),
    ] {
        rusqlite::Connection::open(file)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }
    let mut engine = Engine::new(
        Default::default(),
        vec![std::sync::Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let options = ConnectionOptions::Sqlite {
        path: database.clone(),
        read_only: false,
    };
    let connection = engine.connect("sqlite", options).unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    let mut restore = |file: &Path| {
        let request = request(
            "",
            BackupDirection::Restore,
            file,
            Path::new(""),
            &["backup_first"],
        );
        engine.start_backup(connection, request).unwrap();
        wait(&mut engine, settled)
    };
    let tables = |file: &Path| -> Vec<String> {
        let db = rusqlite::Connection::open(file).unwrap();
        let mut statement = db.prepare("SELECT name FROM sqlite_schema").unwrap();
        let names = statement.query_map([], |row| row.get(0)).unwrap();
        names.map(Result::unwrap).collect()
    };
    let event = restore(&backup);
    let Event::BackupFinished {
        kept: Some(copy), ..
    } = event
    else {
        panic!("{event:?}");
    };
    assert_eq!(copy, dir.path().join("old.before-restore.sqlite"));
    assert_eq!(tables(&database), ["t"]);
    assert_eq!(
        tables(&dir.path().join("old.before-restore.sqlite")),
        ["later"]
    );

    let text = dir.path().join("notes.sqlite");
    std::fs::write(&text, "not a database").unwrap();
    assert_eq!(
        error_of(restore(&text)).message,
        "The backup file is not a SQLite database. The database did not change."
    );
    assert!(!dir.path().join("notes.before-restore.sqlite").exists());
    assert_eq!(tables(&database), ["t"]);
}

#[test]
fn a_restore_file_that_is_no_archive_is_refused_before_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.bak");
    std::fs::write(&file, "not a backup").unwrap();
    let text = file.to_str().unwrap();
    for family in [
        BackupFamily::Oracle,
        BackupFamily::SqlServer,
        BackupFamily::ClickHouse,
        BackupFamily::Postgres,
        BackupFamily::Sqlite,
    ] {
        let problem = BackupRequest::problem(family, BackupDirection::Restore, text, "");
        let reads_archive = family.only_adds();
        assert_eq!(
            problem.map(|(field, _)| field),
            reads_archive.then_some(BackupField::File),
            "{family:?}"
        );
    }
}
