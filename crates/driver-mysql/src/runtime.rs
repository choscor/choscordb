use super::*;
use crate::catalog_rows;
use std::sync::Mutex;

static CONTROL_TRANSPORTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
static NATIVE_WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
fn cancelled() -> DriverError {
    error(ErrorKind::Cancelled, "MySQL query cancelled").with_code("1317")
}
async fn admit(cancel: &CancelSignal) -> Result<tokio::sync::SemaphorePermit<'static>> {
    tokio::select! { biased;
        _ = cancel.wait() => Err(cancelled()),
        permit = NATIVE_WORKERS.acquire() => permit.map_err(|_| error(ErrorKind::Internal, "MySQL memory admission closed")),
    }
}

struct Shared {
    flavor: Flavor,
    results: Arc<ResultSpool>,
    idle: idle::Tracker,
    native: Mutex<Option<Arc<tokio::sync::SemaphorePermit<'static>>>>,
}
pub(super) struct Start {
    pub flavor: Flavor,
    pub idle: idle::Tracker,
    pub sql: String,
    pub options: QueryOptions,
    pub max: usize,
    pub expected: Option<Vec<Column>>,
    pub cancel: Arc<CancelSignal>,
    pub independent: bool,
    pub spool: ValueSpool,
    pub transport: Arc<tokio::sync::OwnedSemaphorePermit>,
    pub tunnel: Option<Arc<ssh::Tunnel>>,
    pub proxy: Option<Arc<crate::proxy::Tunnel>>,
}
pub(super) struct Finished {
    pub conn: Conn,
    pub sql_mode: Option<String>,
}
async fn kill_until_stopped<T>(
    control: &mut Conn,
    id: u32,
    mut operation: std::pin::Pin<&mut impl std::future::Future<Output = T>>,
) -> Result<T> {
    let mut repeat = CancelRepeat::default();
    loop {
        control
            .query_drop(format!("KILL QUERY {id}"))
            .await
            .map_err(normalize)?;
        if let Some(stopped) = repeat.wait(operation.as_mut()).await {
            return Ok(stopped);
        }
    }
}
pub(super) async fn start(
    conn: Conn,
    opts: Opts,
    server: connection::Server,
    request: Start,
) -> Result<(
    Result<SpooledCursor>,
    tokio::task::JoinHandle<Option<Finished>>,
)> {
    let Start {
        flavor,
        idle,
        sql,
        options,
        max,
        expected,
        cancel,
        independent,
        spool,
        transport,
        tunnel,
        proxy,
    } = request;
    let shared = Arc::new(Shared {
        flavor,
        results: ResultSpool::new(spool, cancelled()),
        idle,
        native: Mutex::new(None),
    });
    let worker_shared = shared.clone();
    let worker_cancel = cancel.clone();
    let conn = connection::PendingConnection::new(conn);
    let task = tokio::spawn(async move {
        let _transport = transport;
        let _tunnel = tunnel;
        let _proxy = proxy;
        let mut conn = conn;
        let id = conn.connection().id();
        let timeout = options.timeout;
        let result = {
            let operation = contain_fault(async {
                let permit = Arc::new(admit(&worker_cancel).await?);
                *worker_shared
                    .native
                    .lock()
                    .map_err(|_| error(ErrorKind::Internal, "MySQL admission lock failed"))? =
                    Some(permit);
                let result = produce(
                    conn.connection(),
                    &sql,
                    options,
                    max,
                    expected,
                    &worker_shared,
                    &worker_cancel,
                )
                .await;
                if result
                    .as_ref()
                    .err()
                    .is_some_and(|error| error.vendor_code.is_some())
                    && !matches!(
                        tokio::time::timeout(Duration::from_secs(5), conn.connection().ping())
                            .await,
                        Ok(Ok(()))
                    )
                {
                    return Err(error(
                        ErrorKind::Disconnected,
                        "Could not recover the MySQL transaction state. The connection is closed.",
                    ));
                }
                worker_shared.idle.reconcile(conn.connection());
                result
            });
            tokio::pin!(operation);
            let deadline = async {
                match timeout {
                    Some(duration) => tokio::time::sleep(duration).await,
                    None => std::future::pending().await,
                }
            };
            let interrupted = tokio::select! { biased;
                _ = worker_cancel.wait() => Err(ErrorKind::Cancelled),
                _ = deadline => Err(ErrorKind::Timeout),
                result = &mut operation => Ok(result),
            };
            match interrupted {
                Ok(result) => result,
                Err(kind) => {
                    if let Ok(mut state) = worker_shared.results.lock() {
                        state.interrupt(error(kind, "MySQL query interrupted").with_code("1317"));
                    }
                    worker_cancel.request();
                    worker_shared.results.notify();
                    let cleanup = async {
                        let _control = CONTROL_TRANSPORTS.acquire().await.map_err(|_| {
                            error(ErrorKind::Internal, "MySQL control admission closed")
                        })?;
                        let opts =
                            OptsBuilder::from_opts(opts).max_allowed_packet(Some(1024 * 1024));
                        let mut control = connection::connect(opts.into(), &server).await?;
                        let drained =
                            kill_until_stopped(control.connection(), id, operation.as_mut())
                                .await?;
                        drop(control);
                        match drained {
                            Ok(()) => Ok(()),
                            Err(e) if e.vendor_code.is_some() => Ok(()),
                            Err(e) => Err(e),
                        }
                    };
                    if matches!(
                        tokio::time::timeout(Duration::from_secs(5), cleanup).await,
                        Ok(Ok(()))
                    ) {
                        Err(error(kind, "MySQL query interrupted").with_code("1317"))
                    } else {
                        Err(error(kind, "MySQL query interrupted; connection closed"))
                    }
                }
            }
        };
        if let Ok(mut native) = worker_shared.native.lock() {
            native.take();
        }
        let reusable = result
            .as_ref()
            .err()
            .is_none_or(|e| e.vendor_code.is_some());
        let clean = result.is_ok();
        let mut sql_mode = None;
        if let Ok(mut state) = worker_shared.results.lock() {
            state.finish(result.err());
            if independent {
                for set in &mut state.sets {
                    set.summary.transaction_active = None;
                    set.summary.sql_mode = None;
                }
            }
            if state.failure.is_none() {
                sql_mode = state
                    .sets
                    .last()
                    .and_then(|set| set.summary.sql_mode.clone());
            }
        }
        worker_shared.results.notify();
        let ended = !independent
            || clean
                && matches!(
                    tokio::time::timeout(
                        Duration::from_secs(5),
                        conn.connection().query_drop("ROLLBACK")
                    )
                    .await,
                    Ok(Ok(()))
                );
        if !reusable || !ended {
            drop(conn);
            None
        } else {
            Some(Finished {
                conn: conn.ready(),
                sql_mode,
            })
        }
    });
    let cursor = shared.results.open(cancel, independent).await;
    Ok((cursor, task))
}

fn sql_mode(flavor: Flavor, mode: Option<&str>) -> choscordb_sql_language::MysqlSqlMode {
    choscordb_sql_language::MysqlSqlMode {
        mariadb: flavor == Flavor::Mariadb,
        ..choscordb_sql_language::MysqlSqlMode::from_sql_mode(mode.unwrap_or(""))
    }
}
async fn produce(
    conn: &mut Conn,
    sql: &str,
    options: QueryOptions,
    max: usize,
    expected: Option<Vec<Column>>,
    shared: &Arc<Shared>,
    cancel: &Arc<CancelSignal>,
) -> Result<()> {
    if max < std::mem::size_of::<Vec<Column>>() {
        return Err(limit());
    }
    let transaction_started = transaction_active(conn).unwrap_or(false);
    let whole = conn.prep(sql).await;
    match whole {
        Ok(stmt) => {
            produce_statement(
                conn,
                sql,
                Some(stmt),
                &options,
                max,
                (expected, false, cancel, transaction_started),
                shared,
            )
            .await?;
        }
        Err(mysql_async::Error::Server(ref e)) if e.code == 1064 => {
            let mut remaining = sql;
            while !remaining.trim().is_empty() {
                if cancel.is_cancelled() {
                    return Err(
                        error(ErrorKind::Cancelled, "MySQL script interrupted").with_code("1317")
                    );
                }
                let mode: Option<String> =
                    catalog_rows::row(conn.query_first("SELECT @@SESSION.sql_mode").await)?;
                let mode = sql_mode(shared.flavor, mode.as_deref());
                let ranges = choscordb_sql_language::statement_ranges(
                    remaining,
                    choscordb_sql_language::SqlDialect::Mysql(mode),
                );
                let Some(range) = ranges.first() else {
                    break;
                };
                let statement = &remaining[range.clone()];
                let transaction_started = transaction_active(conn).unwrap_or(false);
                let stmt = match conn.prep(statement).await {
                    Ok(stmt) => Some(stmt),
                    Err(mysql_async::Error::Server(e)) if e.code == 1295 => None,
                    Err(e) => return Err(normalize(e)),
                };
                if cancel.is_cancelled() {
                    return Err(
                        error(ErrorKind::Cancelled, "MySQL script interrupted").with_code("1317")
                    );
                }
                let more = !remaining[range.end..].trim().is_empty();
                produce_statement(
                    conn,
                    statement,
                    stmt,
                    &options,
                    max,
                    (None, more, cancel, transaction_started),
                    shared,
                )
                .await?;
                remaining = &remaining[range.end..];
                if !remaining.trim().is_empty() {
                    if let Some(last) = shared.results.lock()?.sets.last_mut() {
                        last.summary.has_more_results = true;
                    }
                    shared.results.notify();
                }
            }
        }
        Err(mysql_async::Error::Server(e)) if e.code == 1295 => {
            let mode: Option<String> =
                catalog_rows::row(conn.query_first("SELECT @@SESSION.sql_mode").await)?;
            let ranges = choscordb_sql_language::statement_ranges(
                sql,
                choscordb_sql_language::SqlDialect::Mysql(sql_mode(shared.flavor, mode.as_deref())),
            );
            if ranges.len() != 1 {
                return Err(error(
                    ErrorKind::Unsupported,
                    "Compound routine definitions and ambiguous administrative scripts require an external MySQL client; CALL results are supported",
                ));
            }
            let transaction_started = transaction_active(conn).unwrap_or(false);
            produce_statement(
                conn,
                sql,
                None,
                &options,
                max,
                (expected, false, cancel, transaction_started),
                shared,
            )
            .await?;
        }
        Err(e) => return Err(normalize(e)),
    }
    Ok(())
}
fn changed_object() -> DriverError {
    error(
        ErrorKind::Query,
        "MySQL object schema changed; reopen the object",
    )
}
async fn produce_statement(
    conn: &mut Conn,
    sql: &str,
    stmt: Option<mysql_async::Statement>,
    options: &QueryOptions,
    max: usize,
    shape: (Option<Vec<Column>>, bool, &Arc<CancelSignal>, bool),
    shared: &Arc<Shared>,
) -> Result<()> {
    let (expected, more_statements, cancel, transaction_started) = shape;
    let mut json = Arc::from([]);
    if let Some(stmt) = &stmt {
        if shared.flavor == Flavor::Mariadb {
            json = json_columns(conn, &stmt.columns())
                .await
                .unwrap_or_else(|_| Arc::from([]));
        }
        let schema = columns(&stmt.columns(), max)?;
        if expected
            .as_ref()
            .is_some_and(|expected| expected != &schema)
        {
            return Err(changed_object());
        }
    }
    let started = std::time::Instant::now();
    if !options.auto_commit && !transaction_started {
        conn.query_drop("START TRANSACTION")
            .await
            .map_err(normalize)?;
        shared.idle.observe(conn, "START TRANSACTION", started);
    }
    if cancel.is_cancelled() {
        return Err(error(ErrorKind::Cancelled, "MySQL query interrupted").with_code("1317"));
    }
    let first = shared.results.lock()?.sets.len();
    if let Some(stmt) = stmt {
        let result = conn.exec_iter(&stmt, ()).await.map_err(normalize)?;
        collect(result, max, json.clone(), expected, shared).await?;
        conn.close(stmt).await.map_err(normalize)?;
    } else {
        let result = conn.query_iter(sql).await.map_err(normalize)?;
        collect(result, max, json, expected, shared).await?;
    }
    shared.idle.observe(conn, sql, started);
    let transaction_active = transaction_active(conn);
    let sql_mode: Option<String> =
        catalog_rows::row(conn.query_first("SELECT @@SESSION.sql_mode").await)?;
    let mut state = shared.results.lock()?;
    if more_statements && let Some(last) = state.sets.last_mut() {
        last.summary.has_more_results = true;
    }
    for set in &mut state.sets[first..] {
        set.finalized = true;
        set.summary.transaction_active = transaction_active;
        set.summary.sql_mode = sql_mode.clone();
    }
    drop(state);
    shared.results.notify();
    Ok(())
}
async fn json_columns(conn: &mut Conn, columns: &[mysql_async::Column]) -> Result<Arc<[bool]>> {
    let mut tables: Vec<(String, String)> = columns
        .iter()
        .filter(|column| !column.org_table_ref().is_empty())
        .map(|column| {
            (
                column.schema_str().into_owned(),
                column.org_table_str().into_owned(),
            )
        })
        .collect();
    tables.sort();
    tables.dedup();
    let mut checks = std::collections::HashSet::new();
    for (schema, table) in tables {
        let clauses: Vec<String> = catalog_rows::rows(conn
            .exec(
                "SELECT CHECK_CLAUSE FROM information_schema.CHECK_CONSTRAINTS WHERE CONSTRAINT_SCHEMA = ? AND TABLE_NAME = ? AND LEVEL = 'Column'",
                (&schema, &table),
            )
            .await)?;
        checks.extend(
            clauses
                .into_iter()
                .map(|clause| (schema.clone(), table.clone(), clause)),
        );
    }
    Ok(columns
        .iter()
        .map(|column| {
            checks.contains(&(
                column.schema_str().into_owned(),
                column.org_table_str().into_owned(),
                format!("json_valid({})", quote(&column.org_name_str())),
            ))
        })
        .collect())
}
fn wire_bytes(row: &mysql_async::Row) -> usize {
    (0..row.len())
        .map(|i| match row.as_ref(i) {
            Some(mysql_async::Value::Bytes(bytes)) => bytes.len(),
            _ => 0,
        } + std::mem::size_of::<mysql_async::Value>())
        .sum()
}
fn spool_row(
    row: mysql_async::Row,
    wire_columns: &[mysql_async::Column],
    json: &[bool],
    writer: &mut RowWriter<'_>,
) -> Result<()> {
    let row: Row = row
        .unwrap()
        .into_iter()
        .zip(wire_columns.iter())
        .enumerate()
        .map(|(i, (v, c))| value(v, c, json.get(i).copied().unwrap_or(false)))
        .collect::<Result<_>>()?;
    writer.write(row)
}
fn same_names(left: &[Column], right: &[Column]) -> bool {
    left.iter()
        .map(|column| &column.name)
        .eq(right.iter().map(|column| &column.name))
}
async fn spool_set<P: mysql_async::prelude::Protocol>(
    result: &mut mysql_async::QueryResult<'_, '_, P>,
    index: usize,
    wire_columns: &Arc<[mysql_async::Column]>,
    json: &Arc<[bool]>,
    shared: &Arc<Shared>,
) -> Result<()> {
    let mut batch_rows = 1;
    let mut ended = false;
    while !ended {
        let mut batch = Vec::with_capacity(batch_rows);
        let mut batch_bytes = 0usize;
        while batch.len() < batch_rows && batch_bytes < SPOOL_BATCH_BYTES {
            let Some(row) = result.next().await.map_err(normalize)? else {
                ended = true;
                break;
            };
            batch_bytes = batch_bytes.saturating_add(wire_bytes(&row));
            batch.push(row);
        }
        if batch.is_empty() {
            break;
        }
        let written = batch.len();
        let wire_columns = wire_columns.clone();
        let json = json.clone();
        let native = shared
            .native
            .lock()
            .map_err(|_| error(ErrorKind::Internal, "MySQL admission lock failed"))?
            .clone();
        shared
            .results
            .append(index, written as u64, move |writer| {
                let _native = native;
                for row in batch {
                    spool_row(row, &wire_columns, &json, writer)?;
                }
                Ok(())
            })
            .await?;
        batch_rows = (batch_rows * 2).min(SPOOL_BATCH_ROWS);
    }
    Ok(())
}
async fn collect<P: mysql_async::prelude::Protocol>(
    mut result: mysql_async::QueryResult<'_, '_, P>,
    max: usize,
    json: Arc<[bool]>,
    mut expected: Option<Vec<Column>>,
    shared: &Arc<Shared>,
) -> Result<()> {
    loop {
        let wire_columns = result.columns().unwrap_or_else(|| Arc::from([]));
        let schema = columns(&wire_columns, max)?;
        if expected
            .take()
            .is_some_and(|expected| !same_names(&expected, &schema))
        {
            return Err(changed_object());
        }
        let index = shared.results.begin_set(schema.clone())?;
        spool_set(&mut result, index, &wire_columns, &json, shared).await?;
        let more = result.columns().is_some();
        {
            let mut state = shared.results.lock()?;
            let set = &mut state.sets[index];
            set.done = true;
            set.summary.affected_rows = schema.is_empty().then(|| result.affected_rows());
            set.summary.has_more_results = more;
        }
        shared.results.notify();
        if !more {
            break;
        }
    }
    result.drop_result().await.map_err(normalize)?;
    Ok(())
}
