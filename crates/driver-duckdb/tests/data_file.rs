use choscordb_driver_api::*;
use choscordb_driver_duckdb::data_file_view;
use std::path::{Path, PathBuf};
#[path = "support/engine.rs"]
mod engine;
use engine::{driver, memory, options, query};

async fn open(path: &Path) -> Box<dyn Connection> {
    driver().connect(options(path, true)).await.unwrap()
}

async fn refused(path: &Path) -> DriverError {
    match driver().connect(options(path, true)).await {
        Ok(_) => panic!("{} opened", path.display()),
        Err(error) => error,
    }
}

async fn rows(connection: &mut dyn Connection, path: &Path) -> Vec<Row> {
    let object = data_file_view(path).unwrap().id;
    let mut cursor = connection
        .open_object(&object, &ObjectDataTime::Current, usize::MAX)
        .await
        .unwrap();
    engine::drain(&mut *cursor).await.unwrap()
}

fn write(folder: &Path, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn values(rows: &[Row]) -> Vec<Vec<Value>> {
    rows.iter().map(|row| row.to_vec()).collect()
}

const QUOTED_NAME: &str = if cfg!(windows) {
    "it's 'new' sales"
} else {
    "it's \"new\" sales"
};

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_csv_file_opens_as_a_view_with_typed_columns() {
    let folder = tempfile::tempdir().unwrap();
    let file = write(
        folder.path(),
        &format!("{QUOTED_NAME}.csv"),
        "id,o'clock,zip,day\r\n1,\"a, b\",007,31/12/2026\r\n2,,010,01/01/2027\r\n",
    );
    let mut db = open(&file).await;
    assert!(db.notices().is_empty());
    assert_eq!(
        values(&rows(&mut *db, &file).await),
        [
            vec![
                Value::Integer(1),
                text("a, b"),
                text("007"),
                Value::Date("2026-12-31".into())
            ],
            vec![
                Value::Integer(2),
                Value::Null,
                text("010"),
                Value::Date("2027-01-01".into())
            ],
        ]
    );
    let counted = query(
        &mut *db,
        &format!(
            "SELECT count(*) FROM \"{}\" WHERE \"o'clock\" IS NULL",
            QUOTED_NAME.replace('"', "\"\"")
        ),
    )
    .await
    .unwrap();
    assert_eq!(values(&counted), [[Value::Integer(1)]]);
    let mut sibling = db.sibling_sessions().unwrap().open().await.unwrap();
    assert_eq!(rows(&mut *sibling, &file).await.len(), 2);
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_parquet_file_and_packed_csv_files_open_as_views() {
    let folder = tempfile::tempdir().unwrap();
    let mut source = memory().await;
    for name in ["big.parquet", "big.csv.gz", "big.TSV.zst"] {
        let file = folder.path().join(name);
        let format = match name {
            "big.parquet" => "FORMAT parquet",
            "big.csv.gz" => "FORMAT csv, COMPRESSION gzip",
            _ => "FORMAT csv, COMPRESSION zstd, DELIMITER '\t'",
        };
        query(
            &mut *source,
            &format!(
                "COPY (SELECT i AS id, 'user ' || i AS name FROM range(5000) t(i)) TO '{}' ({format})",
                file.display()
            ),
        )
        .await
        .unwrap();
        let mut db = open(&file).await;
        let shown = values(&rows(&mut *db, &file).await);
        assert_eq!(shown.len(), 5000, "{name}");
        assert_eq!(shown[4999], [Value::Integer(4999), text("user 4999")]);
    }
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_name_with_pattern_characters_opens_only_that_file() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "data1.csv", "a\nwrong\n");
    let file = write(folder.path(), "data[1].csv", "a\nright\n");
    let mut db = open(&file).await;
    assert_eq!(values(&rows(&mut *db, &file).await), [[text("right")]]);
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn short_rows_do_not_hide_other_rows() {
    let folder = tempfile::tempdir().unwrap();
    let file = write(folder.path(), "long.csv", "a,b\n1,2\n3\n4,5,6\n");
    let mut db = open(&file).await;
    assert!(db.notices().is_empty());
    assert_eq!(rows(&mut *db, &file).await.len(), 3);

    let file = write(folder.path(), "short.csv", "a,b\n1,2\n3,\"4\n5\"\n9\n");
    let mut db = open(&file).await;
    assert_eq!(
        values(&rows(&mut *db, &file).await)[1..],
        [
            [Value::Integer(3), text("4\n5")],
            [Value::Integer(9), Value::Null]
        ]
    );
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn lines_above_the_header_give_a_notice() {
    let folder = tempfile::tempdir().unwrap();
    let file = write(
        folder.path(),
        "report.csv",
        "Report\nmade today\nid,name\n1,a\n",
    );
    let mut db = open(&file).await;
    assert_eq!(
        db.notices(),
        ["The first 2 lines of report.csv are not shown, because they do not match the columns."]
    );
    assert_eq!(
        values(&rows(&mut *db, &file).await),
        [[Value::Integer(1), text("a")]]
    );
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_small_file_gets_its_types_from_each_row() {
    let folder = tempfile::tempdir().unwrap();
    let mut content = String::from("id,amount\n");
    for row in 0..30_000 {
        content.push_str(&format!("{row},1.5\n"));
    }
    content.push_str("x,none\n");
    let file = write(folder.path(), "mixed.csv", content);
    let mut db = open(&file).await;
    let shown = values(&rows(&mut *db, &file).await);
    assert_eq!(shown[30_000], [text("x"), text("none")]);
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn each_common_encoding_shows_the_same_text() {
    let folder = tempfile::tempdir().unwrap();
    let content = "id,name\n1,café\n";
    let latin: Vec<u8> = content.chars().map(|c| c as u8).collect();
    let mut little = vec![0xFF, 0xFE];
    little.extend(content.encode_utf16().flat_map(u16::to_le_bytes));
    let mut marked = vec![0xEF, 0xBB, 0xBF];
    marked.extend(content.as_bytes());
    for (name, bytes) in [
        ("plain.csv", content.as_bytes().to_vec()),
        ("marked.csv", marked),
        ("latin.csv", latin),
        ("little.csv", little),
    ] {
        let file = write(folder.path(), name, bytes);
        let mut db = open(&file).await;
        assert_eq!(
            values(&rows(&mut *db, &file).await),
            [[Value::Integer(1), text("café")]],
            "{name}"
        );
    }
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_data_file_stays_unchanged() {
    let folder = tempfile::tempdir().unwrap();
    let file = write(folder.path(), "a.csv", "id,b\n1,2\n");
    let mut db = driver().connect(options(&file, false)).await.unwrap();
    for sql in [
        "CREATE TABLE t (id INT)".to_owned(),
        "DROP VIEW a".to_owned(),
        format!("COPY (SELECT 1) TO '{}'", file.display()),
        format!("EXPLAIN ANALYZE COPY (SELECT 1) TO '{}'", file.display()),
        "ATTACH ':memory:' AS other".to_owned(),
    ] {
        let error = query(&mut *db, &sql).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Unsupported, "{sql}");
        assert!(error.message.contains("only reads a data file"), "{sql}");
    }
    let backup = folder.path().join("backup.duckdb");
    let error = db.copy_database(&backup).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
    assert!(!backup.exists());
    let error = db.restore_database(&file).await.unwrap_err();
    assert!(error.message.contains("only reads a data file"));
    for sql in [
        "SUMMARIZE a",
        "EXPLAIN (ANALYZE, FORMAT JSON) SELECT b AS comment FROM a",
        "DESCRIBE a",
        "FROM a",
        "EXPLAIN SELECT * FROM a",
        "SHOW TABLES",
        "SET threads = 1",
        "BEGIN",
        "ROLLBACK",
    ] {
        query(&mut *db, sql)
            .await
            .unwrap_or_else(|error| panic!("{sql}: {}", error.message));
    }
    assert_eq!(
        db.list_databases().await.unwrap_err().kind,
        ErrorKind::Unsupported
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"id,b\n1,2\n");
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn an_unusable_file_is_a_typed_error() {
    let folder = tempfile::tempdir().unwrap();
    let missing = refused(&folder.path().join("missing.csv")).await;
    assert_eq!(missing.kind, ErrorKind::Io);
    assert!(missing.message.contains("missing.csv"));
    let directory = folder.path().join("folder.parquet");
    std::fs::create_dir(&directory).unwrap();
    assert_eq!(refused(&directory).await.kind, ErrorKind::Io);
    let damaged = write(folder.path(), "damaged.parquet", "not parquet at all");
    let error = refused(&damaged).await;
    assert_eq!(error.message, "It is damaged or not a Parquet file.");
    let bytes = folder.path().join("picture.csv");
    std::fs::write(
        &bytes,
        (0..4000_u32)
            .map(|n| (n * n % 251) as u8)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let error = refused(&bytes).await;
    assert!(!error.message.contains("strict_mode"), "{}", error.message);
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_limited_connection_to_a_data_file_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let file = write(folder.path(), "a.csv", "id\n1\n");
    let Err(error) = driver().connect_confined(options(&file, true)).await else {
        panic!("a limited connection opened a data file");
    };
    assert_eq!(error.kind, ErrorKind::Unsupported);
    assert!(
        error.message.contains("CSV or Parquet"),
        "{}",
        error.message
    );
}
