use crate::text::{pick, rest};
use arbitrary::{Result, Unstructured};
use choscordb_core::{
    CsvReadOptions, ImportEncoding, ImportFile, ImportFileFormat, ImportRead, count_import_rows,
    read_import_file,
};
use choscordb_driver_api::{ConnectionOptions, Secret, TlsIdentity};
use choscordb_driver_sqlite::SqliteDriver;
use choscordb_pins::PinStore;
use choscordb_storage::Storage;
use rusqlite::hooks::{AuthAction, Authorization};
use std::io;
use std::path::{Path, PathBuf};

const NOW: i64 = 1_700_000_000;

fn with_file(
    bytes: &[u8],
    name: &str,
    read: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join(name);
    std::fs::write(&path, bytes)?;
    read(&path)
}

fn import(input: &mut Unstructured<'_>) -> Result<(Vec<u8>, ImportFileFormat, ImportEncoding)> {
    let format = if input.arbitrary()? {
        ImportFileFormat::Json
    } else {
        ImportFileFormat::Csv(CsvReadOptions {
            delimiter: pick(input, b",;\t|")?,
            quote: pick(input, b"\"'")?,
            header: input.arbitrary()?,
            null_text: pick(input, &["", "NULL"])?.into(),
        })
    };
    let encoding = pick(input, &[ImportEncoding::Utf8, ImportEncoding::Latin1])?;
    Ok((input.bytes(input.len())?.to_vec(), format, encoding))
}

pub(crate) fn import_file(data: &[u8]) -> io::Result<()> {
    let Ok((bytes, format, encoding)) = import(&mut Unstructured::new(data)) else {
        return Ok(());
    };
    with_file(&bytes, "import", |path| {
        let file = ImportFile {
            path: path.into(),
            format,
            encoding,
        };
        drop(read_import_file(&file, ImportRead::Preview));
        drop(read_import_file(&file, ImportRead::All));
        drop(count_import_rows(&file));
        Ok(())
    })
}

pub(crate) fn pin_file(data: &[u8]) -> io::Result<()> {
    with_file(data, "pins.json", |path| {
        let folder = path.parent().unwrap_or(path);
        let store = PinStore::for_application_data(folder);
        let loaded = store.load();
        if !loaded.pins.is_empty() {
            store.save(&loaded.pins).map_err(io::Error::other)?;
            assert_eq!(store.load().pins, loaded.pins);
        }
        Ok(())
    })
}

fn read_everything(storage: &mut Storage) {
    drop(storage.restore_workspace());
    drop(storage.restore_workspace_tabs());
    drop(storage.history(100, 0));
    drop(storage.search_history("select", 100, 0));
    drop(storage.pending_credential_cleanup());
    drop(storage.appearance_layout());
    drop(storage.editor_preferences());
    drop(storage.query_preferences());
    drop(storage.hidden_result_columns("p"));
    drop(storage.cached_children("p", None, NOW));
    for profile in storage.profiles().unwrap_or_default() {
        drop(
            profile
                .configuration
                .connection_options(Some(Secret::new("secret")), None),
        );
        profile.tags();
        drop(storage.duplicate_profile(&profile.id, "copy", "Copy"));
    }
}

const SAVED_RECORDS: &[&str] = &[
    "INSERT INTO connection_profiles VALUES (coalesce(iif(json_valid(?1), ?1 ->> '$.id', NULL), 'p'), ?1)",
    "INSERT INTO editor_documents VALUES (coalesce(iif(json_valid(?1), coalesce(?1 ->> '$.id', ?1 ->> '$.Sql.id'), NULL), 'd'), 0, ?1)",
    "INSERT INTO query_history VALUES (coalesce(iif(json_valid(?1), ?1 ->> '$.id', NULL), 'h'), coalesce(iif(json_valid(?1), ?1 ->> '$.timestamp', NULL), 0), ?1)",
    "INSERT INTO metadata_cache VALUES ('p', '', ?1, 9000000000)",
    "INSERT INTO appearance_layout VALUES (1, ?1)",
    "INSERT INTO settings VALUES ('history_policy', ?1)",
    "INSERT INTO settings VALUES ('editor_preferences', ?1)",
    "INSERT INTO settings VALUES ('query_preferences', ?1)",
    "INSERT INTO settings VALUES ('result_column_layouts', ?1)",
    "INSERT INTO pending_credential_cleanup VALUES (?1)",
];

fn saved_record(path: &Path, insert: &str, record: &str) -> rusqlite::Result<()> {
    let database = rusqlite::Connection::open(path)?;
    database.pragma_update(None, "synchronous", false)?;
    database.execute_batch("PRAGMA ignore_check_constraints=1")?;
    database.execute(insert, [record])?;
    Ok(())
}

pub(crate) fn profile_store(data: &[u8]) -> io::Result<()> {
    with_file(&[], "profiles.sqlite", |path| {
        let whole_file = data.starts_with(b"SQLite format 3\0");
        if whole_file {
            std::fs::write(path, data)?;
        } else {
            drop(Storage::open(path).map_err(io::Error::other)?);
            let mut input = Unstructured::new(data);
            let Ok(insert) = pick(&mut input, SAVED_RECORDS) else {
                return Ok(());
            };
            if saved_record(path, insert, &rest(&mut input)).is_err() {
                return Ok(());
            }
        }
        if let Ok(mut storage) = Storage::open(path) {
            read_everything(&mut storage);
        }
        Ok(())
    })
}

fn build_database(path: &Path, sql: &str) -> rusqlite::Result<()> {
    let mut database = rusqlite::Connection::open(path)?;
    database.pragma_update(None, "synchronous", false)?;
    let mut steps = 0;
    database.progress_handler(
        1000,
        Some(move || {
            steps += 1;
            steps > 50
        }),
    )?;
    database.authorizer(Some(
        |context: rusqlite::hooks::AuthContext<'_>| match context.action {
            AuthAction::Attach { .. } => Authorization::Deny,
            _ => Authorization::Allow,
        },
    ))?;
    for statement in sql.split_inclusive(';') {
        drop(database.execute_batch(statement));
    }
    Ok(())
}

pub(crate) fn sqlite_file(data: &[u8]) -> io::Result<()> {
    with_file(&[], "data.sqlite", |path| {
        if data.starts_with(b"SQLite format 3\0") {
            std::fs::write(path, data)?;
        } else {
            drop(build_database(path, &String::from_utf8_lossy(data)));
        }
        crate::driver::explore(
            &SqliteDriver,
            ConnectionOptions::Sqlite {
                path: path.into(),
                read_only: true,
            },
        )
    })
}

pub(crate) fn certificate_file(data: &[u8]) -> io::Result<()> {
    with_file(data, "identity", |path| {
        let identity = |key_path: Option<PathBuf>| TlsIdentity {
            path: path.into(),
            key_path,
            password: Some(Secret::new("secret")),
        };
        drop(choscordb_tls_material::root_certificates(path));
        drop(choscordb_tls_material::client_identity(&identity(None)));
        drop(choscordb_tls_material::client_identity(&identity(Some(
            path.into(),
        ))));
        Ok(())
    })
}
