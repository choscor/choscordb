use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;

async fn database(schema: &str) -> (tempfile::TempDir, Box<dyn Connection>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("large.sqlite");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!("BEGIN;{schema}COMMIT;"))
        .unwrap();
    let connection = SqliteDriver
        .connect(ConnectionOptions::Sqlite {
            path,
            read_only: false,
        })
        .await
        .unwrap();
    (directory, connection)
}

fn group(name: &str) -> Option<ObjectId> {
    Some(ObjectId(format!(r#"["main","group","{name}"]"#)))
}

async fn names(connection: &mut dyn Connection, parent: &str, limit: u32) -> Vec<String> {
    let (mut names, mut offset) = (Vec::new(), 0);
    loop {
        let page = connection
            .load_metadata_page(group(parent), offset, limit)
            .await
            .unwrap();
        names.extend(page.objects.into_iter().map(|object| object.name));
        match page.next_offset {
            Some(next) => {
                assert_eq!(next, names.len() as u64);
                assert!(next > offset);
                offset = next;
            }
            None => return names,
        }
    }
}

fn numbered(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|n| format!("{prefix}_{n:06}")).collect()
}

#[tokio::test]
async fn a_schema_with_very_many_views_lists_each_one_in_order() {
    let (_directory, mut connection) = database(
        "PRAGMA writable_schema=ON;
         WITH RECURSIVE n(x) AS (SELECT 0 UNION ALL SELECT x+1 FROM n WHERE x<11999)
         INSERT INTO sqlite_schema(type,name,tbl_name,rootpage,sql)
         SELECT 'view',printf('view_%06d',x),printf('view_%06d',x),0,
                printf('CREATE VIEW view_%06d AS SELECT 1',x) FROM n;",
    )
    .await;
    let views = numbered("view", 12_000);
    for limit in [1_000, 4_000, 10_000] {
        assert_eq!(names(&mut *connection, "view", limit).await, views);
    }
    let error = connection.load_metadata(group("view")).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::ResourceLimit);
}

#[tokio::test]
async fn a_schema_with_more_than_one_megabyte_of_table_names_opens() {
    let prefix = "t".repeat(1_500);
    let schema: String = (0..800)
        .map(|n| format!("CREATE TABLE {prefix}_{n:06}(x);"))
        .collect();
    let (_directory, mut connection) = database(&schema).await;
    let root = connection
        .load_metadata_page(Some(ObjectId(r#"["main"]"#.into())), 0, 1_000)
        .await
        .unwrap();
    assert_eq!(root.objects.len(), 3);
    assert_eq!(root.next_offset, None);
    assert_eq!(
        names(&mut *connection, "table", 1_000).await,
        numbered(&prefix, 800)
    );
}

#[tokio::test]
async fn a_list_loads_in_pages_while_a_result_is_open() {
    let schema: String = (0..30)
        .map(|n| format!("CREATE TABLE table_{n:06}(x);"))
        .collect();
    let (_directory, mut connection) = database(&schema).await;
    let mut cursor = connection
        .execute(
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<5000) SELECT x FROM n",
            QueryOptions::default(),
        )
        .await
        .unwrap();
    assert!(
        cursor
            .fetch_page(PageSize::default())
            .await
            .unwrap()
            .has_more
    );
    assert_eq!(
        names(&mut *connection, "table", 7).await,
        numbered("table", 30)
    );
    assert!(
        !cursor
            .fetch_page(PageSize::default())
            .await
            .unwrap()
            .rows
            .is_empty()
    );
    cursor.close().await.unwrap();
}

#[tokio::test]
async fn long_index_definitions_make_shorter_pages_and_one_oversized_definition_fails() {
    let condition = |bytes: usize| format!("x <> '{}'", "y".repeat(bytes));
    let schema: String = std::iter::once("CREATE TABLE t(x);".to_owned())
        .chain((0..30).map(|n| {
            format!(
                "CREATE INDEX index_{n:06} ON t(x) WHERE {};",
                condition(100_000)
            )
        }))
        .collect();
    let (_directory, mut connection) = database(&schema).await;
    let first = connection
        .load_metadata_page(group("index"), 0, 1_000)
        .await
        .unwrap();
    assert!((2..30).contains(&first.objects.len()));
    assert!(
        first
            .objects
            .iter()
            .all(|index| index.properties.len() == 4)
    );
    assert_eq!(
        names(&mut *connection, "index", 1_000).await,
        numbered("index", 30)
    );
    let (_other, mut oversized) = database(&format!(
        "CREATE TABLE t(x);CREATE INDEX i ON t(x) WHERE {};",
        condition(1024 * 1024)
    ))
    .await;
    let error = oversized
        .load_metadata_page(group("index"), 0, 1_000)
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::ResourceLimit);
}
