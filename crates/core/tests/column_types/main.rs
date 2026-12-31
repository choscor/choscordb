mod catalog;
mod copies;
mod nosql_values;
mod script_backups;
mod servers;
mod store_backups;

use catalog::{Catalog, ColumnType, catalog};
use choscordb_driver_api::{
    Column, Connection, EditBatch, EditTarget, GridEditColumn, GridEditRequest, GridEditRow,
    NosqlEngine, ObjectDataTime, ObjectId, PageSize, QueryOptions, ResultCursor, Row, Value,
    parse_grid_edit_value_checked, plan_grid_edits, real_text,
};
use choscordb_export::{ExportFormat, SqlDialect, encode_row};
use choscordb_result_store::{CopyCell, CopyRequest, render_copy_tsv};
use servers::Server;

const SOURCE: &str = "column_type_source";
const COPY: &str = "column_type_copy";
const BUDGET: usize = 8 << 20;

type Check<T = ()> = Result<T, String>;

fn shown(value: &Value) -> (&'static str, String) {
    match value {
        Value::Null => ("null", "NULL".into()),
        Value::Bool(value) => ("boolean", value.to_string()),
        Value::Integer(value) => ("integer", value.to_string()),
        Value::Real(value) => ("real", real_text(*value)),
        Value::Decimal(text) => ("decimal", text.clone()),
        Value::Text(text) => ("text", text.clone()),
        Value::Date(text) => ("date", text.clone()),
        Value::Time(text) => ("time", text.clone()),
        Value::Timestamp(text) => ("timestamp", text.clone()),
        Value::Uuid(text) => ("uuid", text.clone()),
        Value::Json(text) => ("json", text.clone()),
        Value::Binary(bytes) => (
            "binary",
            bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
        ),
        Value::FallbackText { text, .. } => ("fallback", text.clone()),
        Value::Unavailable { reason, .. } => ("unavailable", reason.clone()),
        Value::Deferred { byte_length, .. } => ("deferred", byte_length.to_string()),
        Value::DeferredFallback { byte_length, .. } => {
            ("deferred fallback", byte_length.to_string())
        }
    }
}

async fn read(mut cursor: Box<dyn ResultCursor>) -> Check<(Vec<Column>, Vec<Row>)> {
    let columns = cursor.columns().to_vec();
    let mut rows = Vec::new();
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::default(), BUDGET)
            .await
            .map_err(|error| error.message)?;
        rows.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    cursor.close().await.map_err(|error| error.message)?;
    Ok((columns, rows))
}

async fn query(connection: &mut dyn Connection, sql: &str) -> Check<(Vec<Column>, Vec<Row>)> {
    let options = QueryOptions {
        auto_commit: true,
        ..Default::default()
    };
    let cursor = connection
        .execute_bounded(sql, options, BUDGET)
        .await
        .map_err(|error| format!("{sql}: {}", error.message))?;
    read(cursor)
        .await
        .map_err(|message| format!("{sql}: {message}"))
}

async fn table_id(
    catalog: &Catalog,
    connection: &mut dyn Connection,
    table: &str,
) -> Check<ObjectId> {
    let (_, rows) = query(connection, &catalog.table_id.replace("{table}", table)).await?;
    match rows.as_slice() {
        [row] => Ok(ObjectId(shown(&row[0]).1)),
        _ => Err("the table has no object identifier".into()),
    }
}

fn expected(column: &ColumnType) -> Vec<(String, String)> {
    column
        .values
        .iter()
        .map(|sample| (sample.1.clone(), sample.2.clone()))
        .chain(
            column
                .null()
                .map(|null| ("null".to_owned(), null.to_owned())),
        )
        .collect()
}

fn compare(path: &str, column: &ColumnType, rows: &[Row]) -> Check {
    compare_with(path, &expected(column), rows)
}

fn compare_with(path: &str, expected: &[(String, String)], rows: &[Row]) -> Check {
    let mut cells: Vec<(i64, (String, String))> = rows
        .iter()
        .map(|row| {
            let (kind, text) = shown(&row[1]);
            let id = shown(&row[0]).1.parse().unwrap_or_default();
            (id, (kind.to_owned(), text))
        })
        .collect();
    cells.sort_by_key(|(id, _)| *id);
    let cells: Vec<_> = cells.into_iter().map(|(_, cell)| cell).collect();
    if cells == expected {
        return Ok(());
    }
    let differences: Vec<String> = expected
        .iter()
        .enumerate()
        .filter(|(index, wanted)| cells.get(*index) != Some(wanted))
        .map(|(index, wanted)| format!("expected {wanted:?}, got {:?}", cells.get(index)))
        .collect();
    Err(format!("{path}: {}", differences.join("; ")))
}

fn request(server: &Server, target: &EditTarget, rows: Vec<GridEditRow>) -> GridEditRequest {
    GridEditRequest {
        driver: server.editing,
        qualified_name: target.qualified_name.clone(),
        parameter_style: target.parameter_style.clone(),
        reason: target.reason.clone(),
        object_read_only: !target.reason.is_empty(),
        columns: target
            .columns
            .iter()
            .map(|column| GridEditColumn {
                name: column.name.clone(),
                result_name: column.name.clone(),
                database_type: column.database_type.clone(),
                key: column.key,
                generated: column.generated,
                enum_source_column: String::new(),
                enum_choices: Vec::new(),
            })
            .collect(),
        rows,
    }
}

fn changed(current: Row, original: Option<Row>, touched: Vec<bool>, deleted: bool) -> GridEditRow {
    GridEditRow {
        expressions: vec![None; current.len()],
        inserted: original.is_none(),
        original: original.unwrap_or_default(),
        current,
        touched,
        deleted,
    }
}

async fn apply(
    server: &mut Server,
    target: &EditTarget,
    step: &str,
    rows: Vec<GridEditRow>,
) -> Check {
    let plan = plan_grid_edits(&request(server, target, rows))
        .map_err(|error| format!("{step}: {error}"))?;
    let batch = EditBatch {
        statements: plan
            .statements
            .into_iter()
            .map(|planned| planned.statement)
            .collect(),
    };
    server
        .connection
        .apply_edit_batch(batch)
        .await
        .map(|_| ())
        .map_err(|error| format!("{step}: {}", error.message))
}

async fn same(server: &mut Server, catalog: &Catalog, column: &ColumnType, path: &str) -> Check {
    let same = column.same.as_ref().unwrap_or(&catalog.same);
    let same = same.replace("{a}", "a.v").replace("{b}", "b.v");
    let sql = format!(
        "SELECT a.id FROM {SOURCE} a LEFT JOIN {COPY} b ON a.id = b.id WHERE b.id IS NULL OR NOT ({same}) ORDER BY a.id"
    );
    let (_, rows) = query(&mut *server.connection, &sql).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let changed: Vec<String> = rows
        .iter()
        .filter_map(|row| shown(&row[0]).1.parse::<usize>().ok())
        .map(|id| {
            column
                .values
                .get(id - 1)
                .map_or_else(|| "NULL".into(), |sample| sample.0.clone())
        })
        .collect();
    Err(format!(
        "{path} changed the stored value of {}",
        changed.join(", ")
    ))
}

async fn clear(server: &mut Server) -> Check {
    query(
        &mut *server.connection,
        &format!("DELETE FROM {COPY} WHERE id > 0"),
    )
    .await
    .map(|_| ())
}

async fn edits(server: &mut Server, catalog: &Catalog, column: &ColumnType, rows: &[Row]) -> Check {
    let id = table_id(catalog, &mut *server.connection, COPY).await?;
    let target = server
        .connection
        .inspect_edit_target(&id)
        .await
        .map_err(|error| error.message)?;
    let insert = |row: &Row| changed(row.clone(), None, vec![true, true], false);

    let duplicated = rows.iter().map(insert).collect();
    apply(server, &target, "duplicate a row", duplicated).await?;
    same(server, catalog, column, "duplicating a row").await?;

    let nulled = |row: &Row| vec![row[0].clone(), Value::Null];
    let binary = rows.iter().any(|row| matches!(row[1], Value::Binary(_)));
    if binary {
        return clear(server).await;
    }
    if catalog.inserts_only.is_some() {
        clear(server).await?;
    } else {
        let to_null = rows
            .iter()
            .map(|row| changed(nulled(row), Some(row.clone()), vec![false, true], false))
            .collect();
        apply(server, &target, "set a value to NULL", to_null).await?;
        let from_null = rows
            .iter()
            .map(|row| changed(row.clone(), Some(nulled(row)), vec![false, true], false))
            .collect();
        apply(server, &target, "change NULL to a value", from_null).await?;
        same(server, catalog, column, "updating a row").await?;
        let deleted = rows
            .iter()
            .map(|row| changed(row.clone(), Some(row.clone()), vec![false, false], true))
            .collect();
        apply(server, &target, "delete a row", deleted).await?;
    }
    let typed = rows
        .iter()
        .map(|row| {
            let value = match &row[1] {
                Value::Null => Value::Null,
                value => parse_grid_edit_value_checked(
                    &target.columns[1].database_type,
                    &shown(value).1,
                )?,
            };
            Ok(insert(&vec![row[0].clone(), value]))
        })
        .collect::<Check<Vec<_>>>()?;
    apply(server, &target, "type the shown text", typed).await?;
    if column.typed_as_text.is_none() {
        same(server, catalog, column, "typing the shown text").await?;
    }
    clear(server).await
}

fn encoded(format: &ExportFormat, columns: &[Column], row: &Row) -> Check<String> {
    encode_row(format, columns, row, true).map_err(|error| error.message)
}

fn text_exports(columns: &[Column], rows: &[Row]) -> Check {
    for row in rows {
        if matches!(row[1], Value::Unavailable { .. }) {
            if encode_row(&ExportFormat::JsonLines, columns, row, true).is_ok() {
                return Err("an export hides that the app cannot read the value".into());
            }
            continue;
        }
        let (kind, text) = shown(&row[1]);
        let csv = encoded(&ExportFormat::Csv(Default::default()), columns, row)?;
        let field = match kind {
            "null" => String::new(),
            "binary" => format!("\"\\x{text}\""),
            _ => format!("\"{}\"", text.replace('"', "\"\"")),
        };
        let wanted = format!("\"{}\",{field}\r\n", shown(&row[0]).1);
        if csv != wanted {
            return Err(format!("CSV export wrote {csv:?} instead of {wanted:?}"));
        }
        let json = encoded(&ExportFormat::JsonLines, columns, row)?;
        serde_json::from_str::<serde_json::Value>(&json)
            .map_err(|error| format!("JSON export wrote {json:?}: {error}"))?;
        let copied = render_copy_tsv(CopyRequest {
            rows: vec![vec![Some(CopyCell {
                original: row[1].clone(),
                resolved: None,
                inserted_omitted: false,
            })]],
            resolutions: Vec::new(),
            byte_budget: BUDGET,
        })
        .map_err(|error| format!("copy: {error}"))?;
        let quoted = format!("\"{}\"", text.replace('"', "\"\""));
        if ![&text, &quoted, &format!("0x{text}")].contains(&&copied) {
            return Err(format!("copy wrote {copied:?} instead of {text:?}"));
        }
    }
    Ok(())
}

async fn exports(
    server: &mut Server,
    catalog: &Catalog,
    column: &ColumnType,
    columns: &[Column],
    rows: &[Row],
) -> Check {
    text_exports(columns, rows)?;
    if column.not_exportable.is_some() {
        return Ok(());
    }
    let table = if server.dialect == SqlDialect::Oracle {
        COPY.to_uppercase()
    } else {
        COPY.to_owned()
    };
    let format = ExportFormat::SqlInsert {
        table: vec![table],
        dialect: server.dialect,
    };
    for row in rows {
        let sql = encoded(&format, columns, row)
            .map_err(|message| format!("SQL export of {:?}: {message}", shown(&row[1]).1))?;
        query(
            &mut *server.connection,
            sql.trim_end().trim_end_matches(';'),
        )
        .await
        .map_err(|message| format!("SQL export: {message}"))?;
    }
    same(server, catalog, column, "SQL export").await?;
    clear(server).await
}

async fn check(server: &mut Server, catalog: &Catalog, column: &ColumnType) -> Vec<String> {
    let mut problems = Vec::new();
    let mut note = |result: Check| problems.extend(result.err());
    for table in [SOURCE, COPY] {
        let drop = format!("DROP TABLE IF EXISTS {table}");
        let create = format!(
            "CREATE TABLE {table} (id INT NOT NULL PRIMARY KEY, v {} {})",
            column.declared,
            column.null().unwrap_or_default()
        );
        for sql in [drop, create] {
            if let Err(message) = query(&mut *server.connection, &sql).await {
                note(Err(message));
                return problems;
            }
        }
    }
    let literals = column.values.iter().map(|sample| sample.0.as_str());
    for (id, literal) in (1..).zip(literals.chain(column.null())) {
        let sql = format!("INSERT INTO {SOURCE} (id, v) VALUES ({id}, {literal})");
        note(query(&mut *server.connection, &sql).await.map(|_| ()));
    }
    let sql = format!("SELECT id, v FROM {SOURCE} ORDER BY id");
    let (columns, rows) = match query(&mut *server.connection, &sql).await {
        Ok(result) => result,
        Err(message) => {
            note(Err(message));
            return problems;
        }
    };
    if columns[1].database_type != column.header {
        note(Err(format!(
            "the header shows {:?} instead of {:?}",
            columns[1].database_type, column.header
        )));
    }
    note(compare("the query result", column, &rows));
    note(browse(server, catalog, column).await);
    note(exports(server, catalog, column, &columns, &rows).await);
    note(clear(server).await);
    if column.not_editable.is_none() {
        note(edits(server, catalog, column, &rows).await);
    }
    problems
}

async fn browse(server: &mut Server, catalog: &Catalog, column: &ColumnType) -> Check {
    let id = table_id(catalog, &mut *server.connection, SOURCE).await?;
    let cursor = server
        .connection
        .open_object(&id, &ObjectDataTime::Current, BUDGET)
        .await
        .map_err(|error| format!("the table view: {}", error.message))?;
    let (columns, rows) = read(cursor)
        .await
        .map_err(|message| format!("the table view: {message}"))?;
    let header = column.table_header.as_ref().unwrap_or(&column.header);
    if columns[1].database_type != *header {
        return Err(format!(
            "the table view header shows {:?} instead of {header:?}",
            columns[1].database_type
        ));
    }
    compare("the table view", column, &rows)
}

async fn show_every_type(product: &str, mut server: Server) {
    let catalog = catalog(product);
    for sql in &catalog.setup {
        query(&mut *server.connection, sql).await.unwrap();
    }
    let mut problems = Vec::new();
    if let Some(sql) = &catalog.offered {
        let (_, rows) = query(&mut *server.connection, sql).await.unwrap();
        assert!(rows.len() > 5, "{product} names no types");
        let offered = rows.iter().map(|row| shown(&row[0]).1);
        for name in catalog.uncovered(offered) {
            problems.push(format!("{name}: the server offers a type without a sample"));
        }
    }
    let only = std::env::var("CHOSCORDB_TEST_COLUMN_TYPE").ok();
    for column in &catalog.types {
        if only.as_ref().is_some_and(|only| *only != column.declared) {
            continue;
        }
        for problem in check(&mut server, &catalog, column).await {
            problems.push(format!("{}: {problem}", column.declared));
        }
    }
    if let Err(error) = server.connection.close().await {
        problems.push(format!("the connection does not close: {}", error.message));
    }
    assert!(
        problems.is_empty(),
        "{product}: {} problems\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[tokio::test]
async fn sqlite_shows_every_column_type() {
    show_every_type("sqlite", servers::open(servers::sqlite()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL fixture"]
async fn postgres_shows_every_column_type() {
    let server = servers::open(servers::postgres("CHOSCORDB_TEST_POSTGRES")).await;
    show_every_type("postgres", server).await;
}

#[tokio::test]
#[ignore = "requires disposable CockroachDB server"]
async fn cockroachdb_shows_every_column_type() {
    let server = servers::open(servers::postgres("CHOSCORDB_TEST_COCKROACHDB")).await;
    show_every_type("cockroachdb", server).await;
}

#[tokio::test]
#[ignore = "requires disposable YugabyteDB server"]
async fn yugabytedb_shows_every_column_type() {
    let server = servers::open(servers::postgres("CHOSCORDB_TEST_YUGABYTEDB")).await;
    show_every_type("yugabytedb", server).await;
}

#[tokio::test]
#[ignore = "requires disposable MySQL fixture"]
async fn mysql_shows_every_column_type() {
    show_every_type("mysql", servers::open(servers::mysql()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable MariaDB fixture"]
async fn mariadb_shows_every_column_type() {
    show_every_type("mariadb", servers::open(servers::mariadb()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable TiDB server"]
async fn tidb_shows_every_column_type() {
    show_every_type("tidb", servers::open(servers::tidb()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn sqlserver_shows_every_column_type() {
    show_every_type("sqlserver", servers::open(servers::sqlserver()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable Oracle fixture"]
async fn oracle_shows_every_column_type() {
    show_every_type(
        "oracle",
        servers::open(servers::oracle("CHOSCORDB_TEST_ORACLE")).await,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn duckdb_shows_every_column_type() {
    show_every_type("duckdb", servers::open(servers::duckdb()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable ClickHouse server"]
async fn clickhouse_shows_every_column_type() {
    show_every_type("clickhouse", servers::open(servers::clickhouse()).await).await;
}

#[tokio::test]
#[ignore = "requires disposable MongoDB server"]
async fn mongodb_shows_every_column_type() {
    let engine = NosqlEngine::MongoDb;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_MONGODB").await;
    nosql_values::show_every_type("mongodb", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable Redis server"]
async fn redis_shows_every_column_type() {
    let engine = NosqlEngine::Redis;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_REDIS").await;
    nosql_values::show_every_type("redis", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable Valkey server"]
async fn valkey_shows_every_column_type() {
    let engine = NosqlEngine::Valkey;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_VALKEY").await;
    nosql_values::show_every_type("redis", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable Cassandra server"]
async fn cassandra_shows_every_column_type() {
    let engine = NosqlEngine::Cassandra;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_CASSANDRA").await;
    nosql_values::show_every_type("cassandra", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable ScyllaDB server"]
async fn scylladb_shows_every_column_type() {
    let engine = NosqlEngine::ScyllaDb;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_SCYLLADB").await;
    nosql_values::show_every_type("cassandra", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable InfluxDB 1 server"]
async fn influxdb_shows_every_column_type() {
    let engine = NosqlEngine::InfluxDb;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_INFLUXDB1").await;
    nosql_values::show_every_type("influxdb", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable Elasticsearch server"]
async fn elasticsearch_shows_every_column_type() {
    let engine = NosqlEngine::Elasticsearch;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_ELASTICSEARCH").await;
    nosql_values::show_every_type("elasticsearch", engine, connection).await;
}

#[tokio::test]
#[ignore = "requires disposable DynamoDB server"]
async fn dynamodb_shows_every_column_type() {
    let engine = NosqlEngine::DynamoDb;
    let connection = servers::nosql(engine, "CHOSCORDB_TEST_DYNAMODB").await;
    nosql_values::show_every_type("dynamodb", engine, connection).await;
}
