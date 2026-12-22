use crate::server::Operation;
use choscordb_core::schema_graph_layout;
use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, ObjectDataTime, ObjectId, ObjectKind, PageSize,
    QueryOptions, Result, ResultCursor, SchemaObject, Value,
};
use std::io;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::runtime::Runtime;

const BUDGET: usize = 256 * 1024;
const MAX_OBJECTS: usize = 24;
const PATIENCE: Duration = Duration::from_secs(5);

static RUNTIME: LazyLock<io::Result<Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
});

pub(crate) fn runtime() -> io::Result<&'static Runtime> {
    RUNTIME
        .as_ref()
        .map_err(|error| io::Error::from(error.kind()))
}

async fn read(cursor: &mut dyn ResultCursor) -> Result<()> {
    for _ in 0..2 {
        let page = cursor
            .fetch_page_bounded(PageSize::new(100)?, BUDGET)
            .await?;
        assert!(page.estimated_bytes() <= BUDGET);
        assert!(
            page.rows
                .iter()
                .all(|row| row.len() == cursor.columns().len())
        );
        for value in page.rows.iter().flatten() {
            if let Value::Deferred { handle, .. } | Value::DeferredFallback { handle, .. } = value {
                drop(cursor.load_value(*handle).await);
            }
        }
        if !page.has_more {
            break;
        }
    }
    cursor.close().await
}

async fn query(connection: &mut dyn Connection, sql: &str) -> Result<()> {
    let mut cursor = connection
        .execute_bounded(sql, QueryOptions::default(), BUDGET)
        .await?;
    read(&mut *cursor).await
}

pub(crate) async fn perform(connection: &mut dyn Connection, operation: &Operation) -> Result<()> {
    let id = |object: &String| ObjectId(object.clone());
    match operation {
        Operation::Databases => drop(connection.list_databases().await?),
        Operation::Children(parent) => {
            drop(connection.load_metadata(parent.as_ref().map(id)).await?);
        }
        Operation::Ddl(object) => drop(connection.object_ddl(&id(object)).await?),
        Operation::Graph(object) => {
            schema_graph_layout(&connection.load_object_graph(&id(object)).await?);
        }
        Operation::EditTarget(object) => {
            drop(connection.inspect_edit_target(&id(object)).await?);
        }
        Operation::EditQuery { sql, columns } => {
            drop(connection.inspect_edit_query(sql, columns.clone()).await?);
        }
        Operation::Cells {
            object,
            sql,
            columns,
        } => {
            let object = id(object);
            let cells = connection
                .inspect_result_cells(Some(&object), sql, columns.clone())
                .await?;
            assert_eq!(cells.len(), columns.len());
        }
        Operation::Open(object) => {
            let mut cursor = connection
                .open_object(&id(object), &ObjectDataTime::default(), BUDGET)
                .await?;
            read(&mut *cursor).await?;
        }
        Operation::Query(sql) => {
            query(connection, sql).await?;
            connection.commit().await?;
        }
        Operation::Plan(sql) => drop(connection.explain_plan_rows(sql).await?),
    }
    Ok(())
}

async fn inspect(connection: &mut dyn Connection, object: &SchemaObject) {
    drop(connection.object_ddl(&object.id).await);
    if !matches!(object.kind, ObjectKind::Table | ObjectKind::View) {
        return;
    }
    drop(connection.load_object_graph(&object.id).await);
    drop(connection.inspect_edit_target(&object.id).await);
    if let Ok(mut cursor) = connection
        .open_object(&object.id, &ObjectDataTime::default(), BUDGET)
        .await
    {
        let names: Vec<String> = cursor
            .columns()
            .iter()
            .map(|column| column.name.clone())
            .collect();
        drop(read(&mut *cursor).await);
        drop(cursor);
        let sql = format!("SELECT * FROM {}", object.qualified_name);
        drop(connection.inspect_edit_query(&sql, names.clone()).await);
        drop(
            connection
                .inspect_result_cells(Some(&object.id), &sql, names)
                .await,
        );
        drop(query(connection, &sql).await);
    }
}

async fn walk(connection: &mut dyn Connection) {
    let mut parents: Vec<Option<ObjectId>> = vec![None];
    let mut seen = 0;
    while let Some(parent) = parents.pop() {
        for object in connection.load_metadata(parent).await.unwrap_or_default() {
            seen += 1;
            if seen > MAX_OBJECTS {
                return;
            }
            inspect(connection, &object).await;
            if object.has_children {
                parents.push(Some(object.id));
            }
        }
    }
}

pub(crate) fn explore(driver: &dyn DatabaseDriver, options: ConnectionOptions) -> io::Result<()> {
    let runtime = RUNTIME
        .as_ref()
        .map_err(|error| io::Error::from(error.kind()))?;
    runtime.block_on(async {
        let Ok(mut connection) = driver.connect(options).await else {
            return;
        };
        drop(tokio::time::timeout(PATIENCE, walk(&mut *connection)).await);
        drop(connection.close().await);
    });
    Ok(())
}
