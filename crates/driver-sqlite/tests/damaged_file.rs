use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;

fn replace(bytes: &mut [u8], from: &[u8], to: &[u8]) {
    let at = bytes
        .windows(from.len())
        .position(|part| part == from)
        .unwrap();
    bytes[at..at + to.len()].copy_from_slice(to);
}

#[tokio::test]
async fn a_column_that_is_not_text_is_an_error_and_the_connection_stays_open() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("damaged.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE a(id MARKEDTYPE); CREATE TABLE b(markedname INT);")
        .unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    replace(&mut bytes, b"MARKEDTYPE", b"\xff\xfe");
    replace(&mut bytes, b"markedname", b"\xff\xfe");
    std::fs::write(&path, bytes).unwrap();
    let options = ConnectionOptions::Sqlite {
        path: path.to_str().unwrap().into(),
        read_only: false,
    };
    let mut db = SqliteDriver.connect(options).await.unwrap();
    for table in ["a", "b"] {
        let object = ObjectId(format!("[\"main\",\"{table}\"]"));
        let failures = [
            db.execute(&format!("SELECT * FROM {table}"), QueryOptions::default())
                .await
                .err(),
            db.open_object(&object, &ObjectDataTime::Current, 1 << 20)
                .await
                .err(),
        ];
        for failure in failures {
            let failure = failure.unwrap();
            assert_eq!(failure.kind, ErrorKind::Query, "{table}: {failure:?}");
        }
    }
    let mut cursor = db
        .execute("SELECT 1", QueryOptions::default())
        .await
        .unwrap();
    let page = cursor
        .fetch_page(PageSize::new(100).unwrap())
        .await
        .unwrap();
    assert_eq!(page.rows, [[Value::Integer(1)]]);
}
