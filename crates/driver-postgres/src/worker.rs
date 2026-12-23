use super::*;
use crate::row_field::field;
use futures_util::TryStreamExt;
use std::sync::atomic::Ordering;
use tokio_postgres::{Portal, Transaction};
struct Active {
    deadline: Option<std::time::Instant>,
    id: u32,
    portal: Portal,
    spool: Option<ValueSpool>,
    index: u64,
    summary: QuerySummary,
    completed: bool,
    returns_no_rows: bool,
    lookahead: std::collections::VecDeque<Row>,
    decoded: Decoded,
    text_overrides: Arc<Vec<Option<String>>>,
    failure: Option<DriverError>,
}
#[derive(Default)]
struct Decoded {
    rows: usize,
    bytes: usize,
}
const READ_AHEAD_ROWS: usize = 10_000;
const READ_AHEAD_BYTES: usize = 16 * 1024 * 1024;
const DECODE_CHUNK_ROWS: usize = 256;
const OVERRIDE_CACHE_ENTRIES: usize = 256;
type ResultShape = Vec<(u32, i16, u32)>;
#[derive(Default)]
pub(super) struct OverrideCache {
    entries: std::collections::HashMap<ResultShape, Arc<Vec<Option<String>>>>,
    frozen: bool,
}
impl OverrideCache {
    pub(super) fn invalidate(&mut self) {
        self.entries.clear();
        self.frozen = true;
    }
    pub(super) fn begin_transaction(&mut self) {
        self.frozen = false;
    }
}
pub(super) async fn text_overrides<C: tokio_postgres::GenericClient + Sync>(
    client: &C,
    statement: &tokio_postgres::Statement,
    max: usize,
    cache: &mut OverrideCache,
) -> Result<Arc<Vec<Option<String>>>> {
    let shape: ResultShape = statement
        .columns()
        .iter()
        .map(|column| {
            (
                column.table_oid().unwrap_or(0),
                column.column_id().unwrap_or(0),
                column.type_().oid(),
            )
        })
        .collect();
    if let Some(cached) = cache.entries.get(&shape) {
        return Ok(cached.clone());
    }
    let overrides = Arc::new(lookup_overrides(client, statement, max).await?);
    if !cache.frozen {
        if cache.entries.len() >= OVERRIDE_CACHE_ENTRIES {
            cache.entries.clear();
        }
        cache.entries.insert(shape, overrides.clone());
    }
    Ok(overrides)
}
async fn lookup_overrides<C: tokio_postgres::GenericClient + Sync>(
    client: &C,
    statement: &tokio_postgres::Statement,
    max: usize,
) -> Result<Vec<Option<String>>> {
    let mut origins: Vec<(u32, i16)> = statement
        .columns()
        .iter()
        .filter_map(|column| column.table_oid().zip(column.column_id()))
        .collect();
    origins.sort_unstable();
    origins.dedup();
    if origins.is_empty() {
        return Ok(vec![None; statement.columns().len()]);
    }
    let ids = origins
        .iter()
        .map(|(relation, attribute)| format!("({relation},{attribute})"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT a.attrelid, a.attnum, pg_catalog.format_type(a.atttypid, NULL) \
         FROM pg_catalog.pg_attribute a \
         JOIN pg_catalog.pg_type t ON t.oid = a.atttypid \
         WHERE t.typtype = 'd' AND (a.attrelid, a.attnum) IN ({ids})"
    );
    if sql
        .len()
        .checked_add(origins.len().checked_mul(512).ok_or_else(resource)?)
        .is_none_or(|needed| needed > max)
    {
        return Err(resource());
    }
    let stream = client
        .query_typed_raw(
            &sql,
            std::iter::empty::<(
                &(dyn tokio_postgres::types::ToSql + Sync),
                tokio_postgres::types::Type,
            )>(),
        )
        .await
        .map_err(normalize)?;
    futures_util::pin_mut!(stream);
    let mut by_origin = std::collections::HashMap::with_capacity(origins.len());
    while let Some(row) = stream.try_next().await.map_err(normalize)? {
        let name: &str = field(&row, 2)?;
        if name.len() > 320 {
            return Err(resource());
        }
        by_origin.insert((field(&row, 0)?, field(&row, 1)?), name.to_owned());
    }
    Ok(statement
        .columns()
        .iter()
        .map(|column| {
            column
                .table_oid()
                .zip(column.column_id())
                .and_then(|origin| by_origin.get(&origin).cloned())
        })
        .collect())
}
fn stale() -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        "PostgreSQL result is no longer active",
    )
}
fn resource() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "PostgreSQL result exceeds memory budget",
    )
}
fn requires_implicit_transaction(sql: &str) -> bool {
    let bytes = sql.as_bytes();
    let mut offset = 0;
    let mut words = Vec::with_capacity(2);
    while offset < bytes.len() && words.len() < 2 {
        if bytes[offset].is_ascii_whitespace() {
            offset += 1;
        } else if bytes[offset..].starts_with(b"--") {
            offset += 2;
            while offset < bytes.len() && bytes[offset] != b'\n' {
                offset += 1;
            }
        } else if bytes[offset..].starts_with(b"/*") {
            offset += 2;
            let mut depth = 1usize;
            while offset < bytes.len() && depth > 0 {
                if bytes[offset..].starts_with(b"/*") {
                    depth += 1;
                    offset += 2;
                } else if bytes[offset..].starts_with(b"*/") {
                    depth -= 1;
                    offset += 2;
                } else {
                    offset += 1;
                }
            }
            if depth != 0 {
                return false;
            }
        } else if bytes[offset].is_ascii_alphabetic() {
            let start = offset;
            while offset < bytes.len()
                && (bytes[offset].is_ascii_alphanumeric() || bytes[offset] == b'_')
            {
                offset += 1;
            }
            words.push(sql[start..offset].to_ascii_uppercase());
        } else {
            break;
        }
    }
    match words.as_slice() {
        [first, ..]
            if matches!(
                first.as_str(),
                "VACUUM" | "CHECKPOINT" | "REINDEX" | "CLUSTER"
            ) =>
        {
            true
        }
        [first, second]
            if matches!(
                (first.as_str(), second.as_str()),
                ("CREATE", "DATABASE" | "TABLESPACE")
                    | ("DROP", "DATABASE" | "TABLESPACE")
                    | ("CREATE", "INDEX")
                    | ("DROP", "INDEX")
                    | ("ALTER", "SYSTEM")
                    | ("DISCARD", "ALL")
                    | ("REFRESH", "MATERIALIZED")
            ) =>
        {
            true
        }
        _ => false,
    }
}
pub(super) async fn begin_generation(cancel: &CancelSignal) -> Result<u32> {
    let mut state = cancel.state.lock().await;
    state.current = state.current.checked_add(1).ok_or_else(resource)?;
    cancel
        .next
        .store(state.current.saturating_add(1), Ordering::Release);
    state.running = false;
    if state.cancelled == Some(state.current) {
        return Err(DriverError::new(ErrorKind::Cancelled, "Query cancelled"));
    }
    u32::try_from(state.current).map_err(|_| resource())
}
pub(super) async fn start_running(cancel: &CancelSignal) -> Result<()> {
    let mut state = cancel.state.lock().await;
    state.running = state.cancelled != Some(state.current);
    if !state.running {
        cancel.stopped.notify_waiters();
        return Err(DriverError::new(ErrorKind::Cancelled, "Query cancelled"));
    }
    Ok(())
}
pub(super) async fn stop_running(cancel: &CancelSignal) {
    cancel.state.lock().await.running = false;
    cancel.stopped.notify_waiters();
}
fn clear_notices(notices: &Mutex<Vec<String>>) {
    if let Ok(mut notices) = notices.lock() {
        notices.clear();
    }
}
fn collect_notices(summary: &mut QuerySummary, notices: &Mutex<Vec<String>>) {
    if let Ok(mut notices) = notices.lock() {
        for notice in notices.drain(..) {
            if summary.warnings.len() < 16 {
                summary.warnings.push(notice);
            }
        }
    }
}
async fn was_cancelled(cancel: &CancelSignal, id: u32) -> bool {
    cancel.state.lock().await.cancelled == Some(u64::from(id))
}
pub(super) fn statement_timeout(options: &QueryOptions) -> String {
    let timeout = options
        .timeout
        .map_or(0, |n| n.as_millis().clamp(1, i32::MAX as u128));
    format!("SET LOCAL statement_timeout = {timeout}")
}
pub(super) struct Begun {
    id: u32,
    deadline: Option<std::time::Instant>,
    prepared: std::result::Result<tokio_postgres::Statement, tokio_postgres::Error>,
}
fn deadline(options: &QueryOptions) -> Option<std::time::Instant> {
    options
        .timeout
        .and_then(|duration| std::time::Instant::now().checked_add(duration))
}
async fn begin_statement(cancel: &CancelSignal, notices: &Mutex<Vec<String>>) -> Result<u32> {
    clear_notices(notices);
    let id = begin_generation(cancel).await?;
    start_running(cancel).await?;
    Ok(id)
}
#[allow(
    clippy::too_many_arguments,
    reason = "The worker owns each borrowed connection state."
)]
async fn start(
    tx: &Transaction<'_>,
    sql: String,
    begun: Option<Begun>,
    options: &QueryOptions,
    max: usize,
    cancel: &CancelSignal,
    notices: &Mutex<Vec<String>>,
    overrides: &mut OverrideCache,
) -> Result<(Active, Started)> {
    let (id, deadline, prepared) = match begun {
        Some(Begun {
            id,
            deadline,
            prepared,
        }) => (id, deadline, Some(prepared)),
        None => (
            begin_statement(cancel, notices).await?,
            deadline(options),
            None,
        ),
    };
    let result = async {
        let statement = match prepared {
            Some(prepared) => prepared,
            None => {
                let (set, prepared) = futures_util::future::join(
                    tx.batch_execute(&statement_timeout(options)),
                    tx.prepare(&sql),
                )
                .await;
                set.map_err(normalize)?;
                prepared
            }
        }
        .map_err(normalize)?;
        if statement.columns().is_empty() {
            overrides.invalidate();
        }
        if !statement.params().is_empty() {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "Query parameters are not bound",
            ));
        }
        let needed = statement
            .columns()
            .iter()
            .try_fold(std::mem::size_of::<Vec<Column>>(), |n, c| {
                n.checked_add(std::mem::size_of::<Column>())?
                    .checked_add(c.name().len())?
                    .checked_add(c.type_().name().len())?
                    .checked_add(if c.type_().oid() == 1184 { 3 } else { 0 })
            })
            .ok_or_else(resource)?;
        if needed > max {
            return Err(resource());
        }
        let mut columns: Vec<Column> = statement
            .columns()
            .iter()
            .map(|c| {
                let typmod = c.type_modifier();
                let (precision, scale) = match c.type_().oid() {
                    1700 if typmod >= 4 => {
                        let packed = typmod - 4;
                        (
                            Some(((packed >> 16) & 0xffff) as u32),
                            Some(((packed & 0x7ff) ^ 1024) - 1024),
                        )
                    }
                    1042 | 1043 if typmod >= 4 => (Some((typmod - 4) as u32), None),
                    1083 | 1114 | 1184 | 1266 if typmod >= 0 => (Some(typmod as u32), None),
                    _ => (None, None),
                };
                Column {
                    name: c.name().into(),
                    database_type: super::type_name::type_name(c.type_(), typmod),
                    precision,
                    scale,
                    timezone: (c.type_().oid() == 1184).then(|| "UTC".into()),
                    nullable: None,
                }
            })
            .collect();
        let text_overrides = text_overrides(tx, &statement, max, overrides).await?;
        for (column, override_type) in columns.iter_mut().zip(text_overrides.iter()) {
            if let Some(declared_type) = override_type {
                column.database_type = declared_type.clone();
            }
        }
        let schema_bytes = columns
            .iter()
            .try_fold(std::mem::size_of::<Vec<Column>>(), |n, column| {
                n.checked_add(std::mem::size_of::<Column>())?
                    .checked_add(column.name.capacity())?
                    .checked_add(column.database_type.capacity())?
                    .checked_add(column.timezone.as_ref().map_or(0, String::capacity))
            })
            .ok_or_else(resource)?;
        if schema_bytes > max {
            return Err(resource());
        }
        let result_formats: Vec<i16> = statement
            .columns()
            .iter()
            .map(|column| super::type_name::result_format(column.type_()))
            .collect();
        let spool = tokio::task::spawn_blocking(ValueSpool::new)
            .await
            .map_err(|_| DriverError::new(ErrorKind::Internal, "Spool worker failed"))??;
        let reader = spool.reader();
        let (portal, first) = tx
            .bind_and_query_portal_with_result_formats(&statement, &[], &result_formats, 1)
            .await
            .map_err(normalize)?;
        let mut active = Active {
            deadline,
            id,
            portal,
            spool: Some(spool),
            index: 0,
            summary: QuerySummary::default(),
            completed: false,
            returns_no_rows: columns.is_empty(),
            lookahead: Default::default(),
            decoded: Decoded::default(),
            text_overrides,
            failure: None,
        };
        execute(
            tx,
            &mut active,
            Some(first),
            1,
            max.saturating_sub(std::mem::size_of::<ResultPage>()),
            cancel,
        )
        .await?;
        collect_notices(&mut active.summary, notices);
        let summary = active.summary.clone();
        Ok((
            active,
            Started {
                id,
                columns,
                reader,
                summary,
            },
        ))
    }
    .await;
    stop_running(cancel).await;
    timed_out(result, deadline, cancel).await
}
async fn start_implicit(
    client: &tokio_postgres::Client,
    sql: String,
    options: &QueryOptions,
    max: usize,
    cancel: &CancelSignal,
    notices: &Mutex<Vec<String>>,
) -> Result<(Started, (u32, u64, QuerySummary))> {
    clear_notices(notices);
    let id = begin_generation(cancel).await?;
    let deadline = options
        .timeout
        .and_then(|duration| std::time::Instant::now().checked_add(duration));
    start_running(cancel).await?;
    let timeout = options.timeout.map_or(0, |duration| {
        duration.as_millis().clamp(1, i32::MAX as u128)
    });
    let result = async {
        client
            .execute(
                "SELECT set_config('statement_timeout', $1, false)",
                &[&timeout.to_string()],
            )
            .await
            .map_err(normalize)?;
        let statement = client.prepare(&sql).await.map_err(normalize)?;
        if !statement.params().is_empty() {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "Query parameters are not bound",
            ));
        }
        if !statement.columns().is_empty() {
            return Err(DriverError::new(
                ErrorKind::Internal,
                "Implicit PostgreSQL command unexpectedly returns columns",
            ));
        }
        if max < std::mem::size_of::<Vec<Column>>() {
            return Err(resource());
        }
        let spool = tokio::task::spawn_blocking(ValueSpool::new)
            .await
            .map_err(|_| DriverError::new(ErrorKind::Internal, "Spool worker failed"))??;
        let reader = spool.reader();
        let affected = client.execute(&statement, &[]).await.map_err(normalize)?;
        let mut summary = QuerySummary {
            transaction_active: Some(false),
            affected_rows: Some(affected),
            ..Default::default()
        };
        collect_notices(&mut summary, notices);
        Ok((
            Started {
                id,
                columns: Vec::new(),
                reader,
                summary: summary.clone(),
            },
            (id, 0, summary),
        ))
    }
    .await;
    let reset = client
        .execute("SELECT set_config('statement_timeout', '0', false)", &[])
        .await
        .map(|_| ())
        .map_err(normalize);
    stop_running(cancel).await;
    let result = match result {
        Err(error)
            if error.kind == ErrorKind::Cancelled
                && deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) =>
        {
            let state = cancel.state.lock().await;
            if state.cancelled == Some(state.current) {
                Err(error)
            } else {
                Err(DriverError::new(ErrorKind::Timeout, "Query timed out").with_code("57014"))
            }
        }
        other => other,
    };
    match (result, reset) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}
struct Raw<'a>(Option<&'a [u8]>);
impl<'a> tokio_postgres::types::FromSql<'a> for Raw<'a> {
    fn from_sql(
        _: &tokio_postgres::types::Type,
        raw: &'a [u8],
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self(Some(raw)))
    }
    fn from_sql_null(
        _: &tokio_postgres::types::Type,
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self(None))
    }
    fn accepts(_: &tokio_postgres::types::Type) -> bool {
        true
    }
}
pub(super) fn decode(
    row: tokio_postgres::Row,
    spool: &mut ValueSpool,
    max: usize,
    text_overrides: &[Option<String>],
) -> Result<Row> {
    let base = row
        .len()
        .checked_mul(std::mem::size_of::<Value>())
        .and_then(|n| n.checked_add(std::mem::size_of::<Row>()))
        .ok_or_else(resource)?;
    if base > max {
        return Err(resource());
    }
    let mut remaining = max - base;
    let mut values = Vec::with_capacity(row.len());
    for (index, column) in row.columns().iter().enumerate() {
        let raw: Raw<'_> = row.try_get(index).map_err(normalize)?;
        let oid = column.type_().oid();
        let native = choscordb_postgres_values::supports_binary_oid(oid);
        let declared = || {
            text_overrides[index]
                .clone()
                .unwrap_or_else(|| super::type_name::type_name(column.type_(), -1))
        };
        let unreadable = || Value::Unavailable {
            database_type: declared(),
            reason: "Invalid server text encoding".into(),
        };
        let value = match raw.0 {
            None => Value::Null,
            Some(bytes) if bytes.len() > remaining.min(64 * 1024) => {
                let (payload, text) = match oid {
                    _ if !native => (bytes, true),
                    17 => (bytes, false),
                    25 | 1042 | 1043 | 19 | 18 | 114 | 142 => (bytes, true),
                    3802 if bytes.first() == Some(&1) => (&bytes[1..], true),
                    _ => return Err(resource()),
                };
                if text && std::str::from_utf8(payload).is_err() {
                    if native {
                        return Err(DriverError::new(
                            ErrorKind::Query,
                            "Invalid PostgreSQL UTF-8 value",
                        ));
                    }
                    unreadable()
                } else {
                    let mut stored = spool.store(payload, text)?;
                    if let Value::Deferred { database_type, .. } = &mut stored {
                        *database_type = declared();
                    }
                    stored
                }
            }
            Some(bytes) if !native => match std::str::from_utf8(bytes) {
                Ok(text) => Value::Text(text.into()),
                Err(_) => unreadable(),
            },
            bytes => choscordb_postgres_values::decode_bounded(oid, bytes, remaining)?,
        };
        let payload = value.estimated_bytes() - std::mem::size_of::<Value>();
        remaining = remaining.checked_sub(payload).ok_or_else(resource)?;
        values.push(value);
    }
    Ok(values)
}
fn row_bytes(row: &Row) -> usize {
    std::mem::size_of::<Row>() + choscordb_driver_api::row_estimated_bytes(row)
}
async fn execute(
    tx: &Transaction<'_>,
    active: &mut Active,
    sent: Option<tokio_postgres::RowStream>,
    max_rows: usize,
    max: usize,
    cancel: &CancelSignal,
) -> Result<()> {
    if active.completed {
        return Ok(());
    }
    if let Some(failure) = active.failure.take() {
        return Err(failure);
    }
    if active
        .deadline
        .is_some_and(|deadline| std::time::Instant::now() >= deadline)
    {
        return Err(DriverError::new(ErrorKind::Timeout, "Query timed out"));
    }
    let limit = i32::try_from(max_rows).map_err(|_| resource())?;
    start_running(cancel).await?;
    let result = async {
        let stream = match sent {
            Some(stream) => stream,
            None => tx
                .query_portal_raw(&active.portal, limit)
                .await
                .map_err(normalize)?,
        };
        futures_util::pin_mut!(stream);
        let mut received = 0usize;
        let mut chunk = Vec::with_capacity(DECODE_CHUNK_ROWS.min(max_rows));
        loop {
            let row = stream.try_next().await.map_err(normalize)?;
            let end = row.is_none();
            if let Some(row) = row {
                received += 1;
                if received > max_rows {
                    return Err(DriverError::new(
                        ErrorKind::Internal,
                        "Portal exceeded row limit",
                    ));
                }
                chunk.push(row);
            }
            if !chunk.is_empty() && (end || chunk.len() == DECODE_CHUNK_ROWS) {
                decode_chunk(active, std::mem::take(&mut chunk), max).await?;
            }
            if end {
                break;
            }
        }
        if let Some(affected) = stream.rows_affected() {
            active.completed = true;
            active.summary.affected_rows = active.returns_no_rows.then_some(affected);
        }
        Ok(())
    }
    .await;
    stop_running(cancel).await;
    timed_out(result, active.deadline, cancel).await
}
async fn decode_chunk(
    active: &mut Active,
    chunk: Vec<tokio_postgres::Row>,
    max: usize,
) -> Result<()> {
    let mut spool = active.spool.take().ok_or_else(stale)?;
    let text_overrides = active.text_overrides.clone();
    let (returned, decoded) = tokio::task::spawn_blocking(move || {
        let decoded = chunk
            .into_iter()
            .map(|row| decode(row, &mut spool, max, &text_overrides))
            .collect::<Result<Vec<_>>>();
        (spool, decoded)
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Internal, "PostgreSQL value worker failed"))?;
    active.spool = Some(returned);
    for row in decoded? {
        active.decoded.rows += 1;
        active.decoded.bytes = active.decoded.bytes.saturating_add(row_bytes(&row));
        active.lookahead.push_back(row);
    }
    Ok(())
}
async fn fetch(
    tx: &Transaction<'_>,
    active: &mut Active,
    size: PageSize,
    max: usize,
    cancel: &CancelSignal,
    notices: &Mutex<Vec<String>>,
) -> Result<Fetched> {
    let overhead = std::mem::size_of::<ResultPage>();
    if max <= overhead {
        return Err(resource());
    }
    let row_max = max - overhead;
    let size = size.get() as usize;
    let mut rows = Vec::with_capacity(size);
    let mut used = overhead;
    loop {
        let mut budget_full = false;
        while rows.len() < size {
            let Some(row) = active.lookahead.pop_front() else {
                break;
            };
            let bytes = row_bytes(&row);
            if bytes > row_max {
                return Err(resource());
            }
            if used.saturating_add(bytes) > max {
                active.lookahead.push_front(row);
                budget_full = true;
                break;
            }
            rows.push(row);
            used += bytes;
        }
        if budget_full || active.completed || !active.lookahead.is_empty() {
            break;
        }
        let wanted = size + 1 - rows.len();
        let average = (active.decoded.bytes / active.decoded.rows.max(1)).max(1);
        let fit = (max - used) / average + 1;
        execute(tx, active, None, wanted.min(fit), row_max, cancel).await?;
    }
    collect_notices(&mut active.summary, notices);
    rows.shrink_to_fit();
    let page = ResultPage {
        index: active.index,
        rows,
        has_more: !active.lookahead.is_empty() || !active.completed,
    };
    active.index += 1;
    if page.estimated_bytes() > max {
        return Err(resource());
    }
    Ok(Fetched {
        page,
        summary: active.summary.clone(),
    })
}
async fn read_ahead(tx: &Transaction<'_>, active: &mut Active, cancel: &CancelSignal) -> bool {
    while !active.completed
        && active.failure.is_none()
        && active.lookahead.len() < READ_AHEAD_ROWS
        && active.lookahead.iter().map(row_bytes).sum::<usize>() < READ_AHEAD_BYTES
    {
        if let Err(error) = execute(
            tx,
            active,
            None,
            DECODE_CHUNK_ROWS,
            READ_AHEAD_BYTES,
            cancel,
        )
        .await
        {
            active.failure = Some(error);
        }
    }
    active.completed
}
async fn receive(
    rx: &mut mpsc::Receiver<Command>,
    tx: &Transaction<'_>,
    active: &mut Option<Active>,
    cancel: &CancelSignal,
    pump: &tokio::task::JoinHandle<()>,
) -> Option<Command> {
    loop {
        let command = rx.recv().await?;
        let open = active.as_mut().filter(|active| {
            cancel.exclusive_portal && !active.completed && command.reads_the_catalog()
        });
        let Some(open) = open else {
            return Some(command);
        };
        let read = async { Ok(read_ahead(tx, open, cancel).await) };
        let error = match cancel.closing.auxiliary(pump, read).await {
            Ok(true) => return Some(command),
            Ok(false) => open.failure.clone().unwrap_or_else(|| {
                DriverError::new(
                    ErrorKind::Unsupported,
                    "CockroachDB cannot read table details while a large result is open. Read the result to its end or add a LIMIT.",
                )
            }),
            Err(error) => error,
        };
        command.refuse(error);
    }
}
async fn timed_out<T>(
    result: Result<T>,
    deadline: Option<std::time::Instant>,
    cancel: &CancelSignal,
) -> Result<T> {
    match result {
        Err(error)
            if error.kind == ErrorKind::Cancelled
                && deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) =>
        {
            let state = cancel.state.lock().await;
            if state.cancelled == Some(state.current) {
                Err(error)
            } else {
                Err(DriverError::new(ErrorKind::Timeout, "Query timed out").with_code("57014"))
            }
        }
        other => other,
    }
}
fn dispose(active: Option<Active>) {
    if let Some(Active {
        portal,
        spool,
        lookahead,
        text_overrides,
        ..
    }) = active
    {
        drop(portal);
        tokio::task::spawn_blocking(move || drop((spool, lookahead, text_overrides)));
    }
}
#[derive(Debug)]
struct EditParam(Value);
impl tokio_postgres::types::ToSql for EditParam {
    fn to_sql(
        &self,
        _: &tokio_postgres::types::Type,
        out: &mut tokio_postgres::types::private::BytesMut,
    ) -> std::result::Result<tokio_postgres::types::IsNull, Box<dyn std::error::Error + Sync + Send>>
    {
        use tokio_postgres::types::IsNull;
        let value = match &self.0 {
            Value::Null => return Ok(IsNull::Yes),
            Value::Bool(v) => v.to_string(),
            Value::Integer(v) => v.to_string(),
            Value::Real(v) => v.to_string(),
            Value::Decimal(v)
            | Value::Text(v)
            | Value::Date(v)
            | Value::Time(v)
            | Value::Timestamp(v)
            | Value::Uuid(v)
            | Value::Json(v) => v.clone(),
            Value::Binary(bytes) => {
                out.extend_from_slice(b"\\x");
                for byte in bytes {
                    out.extend_from_slice(format!("{byte:02x}").as_bytes());
                }
                return Ok(IsNull::No);
            }
            Value::Deferred { .. } => {
                return Err("Deferred values are not editable".into());
            }
            Value::FallbackText { .. }
            | Value::DeferredFallback { .. }
            | Value::Unavailable { .. } => {
                return Err("Fallback and unavailable values are read-only".into());
            }
        };
        out.extend_from_slice(value.as_bytes());
        Ok(IsNull::No)
    }
    fn accepts(_: &tokio_postgres::types::Type) -> bool {
        true
    }
    fn encode_format(&self, _: &tokio_postgres::types::Type) -> tokio_postgres::types::Format {
        tokio_postgres::types::Format::Text
    }
    tokio_postgres::types::to_sql_checked!();
}
async fn apply_edit_stream(
    client: &mut tokio_postgres::Client,
    mut stream: EditStream,
) -> Result<EditBatchSummary> {
    let tx = client.transaction().await.map_err(normalize)?;
    let mut affected_rows = Vec::new();
    while let Some(statements) = stream.next_rows().await? {
        for edit in statements {
            let index = affected_rows.len();
            let params: Vec<EditParam> = edit.params.into_iter().map(EditParam).collect();
            let bound: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
                params.iter().map(|p| p as _).collect();
            let count = tx
                .execute(&edit.sql, &bound)
                .await
                .map_err(|error| normalize(error).at_statement(index))?;
            if edit.expected_rows.is_some_and(|expected| expected != count) {
                return Err(DriverError::new(
                    ErrorKind::Query,
                    "Edit conflict: the original row has changed",
                )
                .at_statement(index));
            }
            affected_rows.push(count);
            stream.progress.advance();
        }
    }
    tx.commit().await.map_err(normalize)?;
    Ok(EditBatchSummary { affected_rows })
}
pub(super) async fn run(
    mut client: tokio_postgres::Client,
    mut rx: mpsc::Receiver<Command>,
    cancel: Arc<CancelSignal>,
    notices: Arc<Mutex<Vec<String>>>,
    pump: tokio::task::JoinHandle<()>,
) {
    let mut pending = None;
    let mut completed: Option<(u32, u64, QuerySummary)> = None;
    let mut overrides = OverrideCache::default();
    'connection: loop {
        let next = match pending.take() {
            None => rx.recv().await,
            next => next,
        };
        let Some(command) = next else {
            break;
        };
        let (sql, options, max, mut reply, mut begin_reply, characteristics) = match command {
            Command::Execute(sql, options, max, reply) => (
                sql,
                options,
                max,
                Some(reply),
                None,
                TransactionCharacteristics::default(),
            ),
            Command::BeginTransaction(characteristics, reply) => (
                String::new(),
                QueryOptions {
                    auto_commit: false,
                    ..Default::default()
                },
                0,
                None,
                Some(reply),
                characteristics,
            ),
            command => {
                match command {
                    Command::ObjectOpen(object, max, reply) => {
                        let result = cancel
                            .closing
                            .auxiliary(&pump, object_data::prepare(&client, &object, max, false))
                            .await;
                        send_reply(reply, result);
                    }
                    Command::ObjectRead(request, reply) => {
                        let result = cancel
                            .closing
                            .auxiliary(
                                &pump,
                                object_data::read(&client, request, false, &mut overrides),
                            )
                            .await;
                        send_reply(reply, result);
                    }
                    Command::Metadata(parent, reply) => {
                        clear_notices(&notices);
                        let result = cancel
                            .closing
                            .auxiliary(&pump, metadata::load_metadata(&client, parent))
                            .await;
                        clear_notices(&notices);
                        send_reply(reply, result);
                    }
                    Command::Graph(object, reply) => {
                        clear_notices(&notices);
                        let result = cancel
                            .closing
                            .auxiliary(&pump, graph::load_object_graph(&client, &object))
                            .await;
                        clear_notices(&notices);
                        send_reply(reply, result);
                    }
                    Command::Ddl(object, reply) => {
                        clear_notices(&notices);
                        let result = cancel
                            .closing
                            .auxiliary(&pump, metadata::object_ddl(&client, &object))
                            .await;
                        clear_notices(&notices);
                        send_reply(reply, result);
                    }
                    Command::Databases(reply) => {
                        clear_notices(&notices);
                        let result = cancel
                            .closing
                            .auxiliary(&pump, metadata::list_databases(&client))
                            .await;
                        clear_notices(&notices);
                        send_reply(reply, result);
                    }
                    Command::Edit(stream, reply) => {
                        let result = cancel
                            .closing
                            .auxiliary(&pump, apply_edit_stream(&mut client, stream))
                            .await;
                        send_reply(reply, result);
                    }
                    Command::EditTarget(object, reply) => {
                        let result = cancel
                            .closing
                            .auxiliary(&pump, metadata::edit_target(&client, &object))
                            .await;
                        send_reply(reply, result);
                    }
                    Command::EditQuery(sql, columns, reply) => {
                        let result = cancel
                            .closing
                            .auxiliary(&pump, metadata::edit_query(&client, &sql, columns))
                            .await;
                        send_reply(reply, result);
                    }
                    Command::ResultCells(object, sql, columns, reply) => {
                        let result = cancel
                            .closing
                            .auxiliary(
                                &pump,
                                metadata::result_cells(&client, object.as_ref(), &sql, columns),
                            )
                            .await;
                        send_reply(reply, result);
                    }
                    Command::TransactionState(reply) => {
                        send_reply(reply, Ok(Some(false)));
                    }
                    Command::IdleTransactionState(reply) => {
                        send_reply(reply, Ok(Some(IdleTransactionState::default())));
                    }
                    Command::Transaction(_, reply) | Command::Finish(_, reply) => {
                        send_reply(reply, Ok(()));
                    }
                    Command::Fetch(id, _, max, reply) => {
                        let result = match completed.as_mut().filter(|(query, _, _)| *query == id) {
                            Some((_, index, summary))
                                if max >= std::mem::size_of::<ResultPage>() =>
                            {
                                let page = ResultPage {
                                    index: *index,
                                    rows: Vec::new(),
                                    has_more: false,
                                };
                                *index += 1;
                                Ok(Fetched {
                                    page,
                                    summary: summary.clone(),
                                })
                            }
                            _ => Err(stale()),
                        };
                        send_reply(reply, result);
                    }
                    Command::Close(reply) => {
                        send_reply(reply, Ok(()));
                        break;
                    }
                    Command::ChainTransaction(commit, reply) => {
                        let sql = if commit {
                            "COMMIT AND CHAIN"
                        } else {
                            "ROLLBACK AND CHAIN"
                        };
                        let result = cancel
                            .closing
                            .auxiliary(&pump, async {
                                client.batch_execute(sql).await.map_err(normalize)
                            })
                            .await;
                        send_reply(reply, result);
                    }
                    Command::Execute(..) | Command::BeginTransaction(..) => unreachable!(),
                }
                continue;
            }
        };
        completed = None;
        if options.auto_commit && requires_implicit_transaction(&sql) {
            overrides.invalidate();
            overrides.begin_transaction();
            let reply = reply.take().expect("query reply");
            match cancel
                .closing
                .auxiliary(
                    &pump,
                    start_implicit(&client, sql, &options, max, &cancel, &notices),
                )
                .await
            {
                Ok((started, finished)) => {
                    completed = Some(finished);
                    send_reply(reply, Ok(started));
                }
                Err(error) => {
                    send_reply(reply, Err(error));
                }
            }
            continue;
        }
        overrides.begin_transaction();
        let first_statement = begin_reply.is_none().then(|| statement_timeout(&options));
        let generation = if first_statement.is_some() {
            match begin_statement(&cancel, &notices).await {
                Ok(id) => Some((id, deadline(&options))),
                Err(error) => {
                    if let Some(reply) = reply.take() {
                        send_reply(reply, Err(error));
                    }
                    continue;
                }
            }
        } else {
            None
        };
        let begun = match cancel
            .closing
            .auxiliary(&pump, async {
                let mut builder = client.build_transaction();
                if let Some(isolation) = characteristics.isolation {
                    builder = builder.isolation_level(match isolation {
                        TransactionIsolation::ReadUncommitted => {
                            tokio_postgres::IsolationLevel::ReadUncommitted
                        }
                        TransactionIsolation::ReadCommitted => {
                            tokio_postgres::IsolationLevel::ReadCommitted
                        }
                        TransactionIsolation::RepeatableRead => {
                            tokio_postgres::IsolationLevel::RepeatableRead
                        }
                        TransactionIsolation::Serializable => {
                            tokio_postgres::IsolationLevel::Serializable
                        }
                    });
                }
                if let Some(read_only) = characteristics.read_only {
                    builder = builder.read_only(read_only);
                }
                if let Some(deferrable) = characteristics.deferrable {
                    builder = builder.deferrable(deferrable);
                }
                match &first_statement {
                    Some(setup) => builder
                        .start_and_prepare(setup, &sql)
                        .await
                        .map(|(tx, prepared)| (tx, Some(prepared))),
                    None => builder.start().await.map(|tx| (tx, None)),
                }
                .map_err(normalize)
            })
            .await
        {
            Ok(begun) => begun,
            Err(error) => {
                if generation.is_some() {
                    stop_running(&cancel).await;
                }
                if let Some(reply) = begin_reply.take() {
                    send_reply(reply, Err(error));
                } else if let Some(reply) = reply.take() {
                    send_reply(reply, Err(error));
                }
                continue;
            }
        };
        let (transaction, prepared) = begun;
        let mut begun = generation
            .zip(prepared)
            .map(|((id, deadline), prepared)| Begun {
                id,
                deadline,
                prepared,
            });
        let mut auto = options.auto_commit;
        let mut idle = IdleTransactionState {
            active: true,
            manual: !auto,
            write_pending: false,
            started_at: Some(std::time::Instant::now()),
        };
        let initial_write = idle_transaction::is_write(&sql);
        let mut active = if let Some(reply) = begin_reply.take() {
            send_reply(reply, Ok(()));
            None
        } else {
            let reply = reply.take().expect("query reply");
            match cancel
                .closing
                .auxiliary(
                    &pump,
                    start(
                        &transaction,
                        sql,
                        begun.take(),
                        &options,
                        max,
                        &cancel,
                        &notices,
                        &mut overrides,
                    ),
                )
                .await
            {
                Ok((active, started)) => {
                    idle.write_pending |= initial_write;
                    if auto && active.completed && active.lookahead.is_empty() {
                        let finished = (active.id, 0, active.summary.clone());
                        dispose(Some(active));
                        match cancel
                            .closing
                            .auxiliary(&pump, async {
                                transaction.commit().await.map_err(normalize)
                            })
                            .await
                        {
                            Ok(()) => {
                                completed = Some(finished);
                                send_reply(reply, Ok(started));
                            }
                            Err(error) => {
                                send_reply(reply, Err(error));
                            }
                        }
                        continue;
                    }
                    send_reply(reply, Ok(started));
                    Some(active)
                }
                Err(error) => {
                    send_reply(reply, Err(error));
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "begin already failed and that error went to the requester; the rollback only cleans up"
                    )]
                    let _ = cancel
                        .closing
                        .auxiliary(&pump, async {
                            transaction.rollback().await.map_err(normalize)
                        })
                        .await;
                    continue;
                }
            }
        };
        loop {
            let Some(command) = receive(&mut rx, &transaction, &mut active, &cancel, &pump).await
            else {
                dispose(active.take());
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "the requester closed the channel; no caller is left to report the rollback to"
                )]
                let _ = cancel
                    .closing
                    .auxiliary(&pump, async {
                        transaction.rollback().await.map_err(normalize)
                    })
                    .await;
                break 'connection;
            };
            match command {
                Command::Execute(sql, options, max, reply) => {
                    let cancelled = if let Some(active) = active.as_ref() {
                        was_cancelled(&cancel, active.id).await
                    } else {
                        false
                    };
                    dispose(active.take());
                    if auto {
                        let result = if cancelled {
                            cancel
                                .closing
                                .auxiliary(&pump, async {
                                    transaction.rollback().await.map_err(normalize)
                                })
                                .await
                        } else {
                            cancel
                                .closing
                                .auxiliary(&pump, async {
                                    transaction.commit().await.map_err(normalize)
                                })
                                .await
                        };
                        if let Err(error) = result {
                            send_reply(reply, Err(error));
                        } else {
                            pending = Some(Command::Execute(sql, options, max, reply));
                        }
                        break;
                    }
                    let write = idle_transaction::is_write(&sql);
                    match cancel
                        .closing
                        .auxiliary(
                            &pump,
                            start(
                                &transaction,
                                sql,
                                None,
                                &options,
                                max,
                                &cancel,
                                &notices,
                                &mut overrides,
                            ),
                        )
                        .await
                    {
                        Ok((next, started)) => {
                            idle.write_pending |= write;
                            active = Some(next);
                            send_reply(reply, Ok(started));
                        }
                        Err(error) => {
                            send_reply(reply, Err(error));
                        }
                    }
                }
                Command::Fetch(id, size, max, reply) => {
                    if active.as_ref().is_none_or(|active| active.id != id) {
                        send_reply(reply, Err(stale()));
                        continue;
                    }
                    let result = match active.as_mut().filter(|a| a.id == id) {
                        Some(active) => {
                            cancel
                                .closing
                                .auxiliary(
                                    &pump,
                                    fetch(&transaction, active, size, max, &cancel, &notices),
                                )
                                .await
                        }
                        None => Err(stale()),
                    };
                    let end = auto && result.as_ref().is_ok_and(|f| !f.page.has_more);
                    let failed = auto && result.is_err();
                    if end || failed {
                        dispose(active.take());
                        let finish = if failed {
                            cancel
                                .closing
                                .auxiliary(&pump, async {
                                    transaction.rollback().await.map_err(normalize)
                                })
                                .await
                        } else {
                            cancel
                                .closing
                                .auxiliary(&pump, async {
                                    transaction.commit().await.map_err(normalize)
                                })
                                .await
                        };
                        send_reply(
                            reply,
                            match finish {
                                Ok(()) => result,
                                Err(error) => Err(error),
                            },
                        );
                        break;
                    }
                    send_reply(reply, result);
                }
                Command::Finish(id, reply) => {
                    if active.as_ref().is_some_and(|a| a.id == id) {
                        let cancelled = was_cancelled(&cancel, id).await;
                        dispose(active.take());
                        if auto {
                            let result = if cancelled {
                                cancel
                                    .closing
                                    .auxiliary(&pump, async {
                                        transaction.rollback().await.map_err(normalize)
                                    })
                                    .await
                            } else {
                                cancel
                                    .closing
                                    .auxiliary(&pump, async {
                                        transaction.commit().await.map_err(normalize)
                                    })
                                    .await
                            };
                            send_reply(reply, result);
                            break;
                        }
                    }
                    send_reply(reply, Ok(()));
                }
                Command::ObjectOpen(object, max, reply) => {
                    let result = cancel
                        .closing
                        .auxiliary(
                            &pump,
                            object_data::prepare(&transaction, &object, max, true),
                        )
                        .await;
                    send_reply(reply, result);
                }
                Command::ObjectRead(request, reply) => {
                    let result = cancel
                        .closing
                        .auxiliary(
                            &pump,
                            object_data::read(&transaction, request, true, &mut overrides),
                        )
                        .await;
                    send_reply(reply, result);
                }
                Command::Metadata(parent, reply) => {
                    clear_notices(&notices);
                    let result = cancel
                        .closing
                        .auxiliary(&pump, metadata::load_metadata(&transaction, parent))
                        .await;
                    clear_notices(&notices);
                    send_reply(reply, result);
                }
                Command::Graph(object, reply) => {
                    clear_notices(&notices);
                    let result = cancel
                        .closing
                        .auxiliary(&pump, graph::load_object_graph(&transaction, &object))
                        .await;
                    clear_notices(&notices);
                    send_reply(reply, result);
                }
                Command::Ddl(object, reply) => {
                    clear_notices(&notices);
                    let result = cancel
                        .closing
                        .auxiliary(&pump, metadata::object_ddl(&transaction, &object))
                        .await;
                    clear_notices(&notices);
                    send_reply(reply, result);
                }
                Command::Databases(reply) => {
                    clear_notices(&notices);
                    let result = cancel
                        .closing
                        .auxiliary(&pump, metadata::list_databases(&transaction))
                        .await;
                    clear_notices(&notices);
                    send_reply(reply, result);
                }
                Command::Edit(_, reply) => {
                    send_reply(
                        reply,
                        Err(DriverError::new(
                            ErrorKind::InvalidInput,
                            choscordb_driver_api::EDITS_NEED_NO_TRANSACTION,
                        )),
                    );
                }
                Command::EditTarget(object, reply) => {
                    let result = cancel
                        .closing
                        .auxiliary(&pump, metadata::edit_target(&transaction, &object))
                        .await;
                    send_reply(reply, result);
                }
                Command::EditQuery(sql, columns, reply) => {
                    let result = cancel
                        .closing
                        .auxiliary(&pump, metadata::edit_query(&transaction, &sql, columns))
                        .await;
                    send_reply(reply, result);
                }
                Command::ResultCells(object, sql, columns, reply) => {
                    let result = cancel
                        .closing
                        .auxiliary(
                            &pump,
                            metadata::result_cells(&transaction, object.as_ref(), &sql, columns),
                        )
                        .await;
                    send_reply(reply, result);
                }
                Command::TransactionState(reply) => {
                    send_reply(reply, Ok(Some(true)));
                }
                Command::IdleTransactionState(reply) => {
                    send_reply(reply, Ok(Some(idle)));
                }
                Command::BeginTransaction(_, reply) => {
                    dispose(active.take());
                    let result = cancel
                        .closing
                        .auxiliary(&pump, async {
                            transaction.batch_execute("BEGIN").await.map_err(normalize)
                        })
                        .await;
                    if result.is_ok() {
                        auto = false;
                        idle.manual = true;
                    }
                    send_reply(reply, result);
                }
                Command::ChainTransaction(commit, reply) => {
                    dispose(active.take());
                    let sql = if commit {
                        "COMMIT AND CHAIN"
                    } else {
                        "ROLLBACK AND CHAIN"
                    };
                    let result = cancel
                        .closing
                        .auxiliary(&pump, async {
                            transaction.batch_execute(sql).await.map_err(normalize)
                        })
                        .await;
                    if result.is_ok() {
                        auto = false;
                        idle = IdleTransactionState {
                            active: true,
                            manual: true,
                            write_pending: false,
                            started_at: Some(std::time::Instant::now()),
                        };
                    }
                    send_reply(reply, result);
                }
                Command::Transaction(commit, reply) => {
                    dispose(active.take());
                    let result = if commit {
                        cancel
                            .closing
                            .auxiliary(&pump, async {
                                transaction.commit().await.map_err(normalize)
                            })
                            .await
                    } else {
                        cancel
                            .closing
                            .auxiliary(&pump, async {
                                transaction.rollback().await.map_err(normalize)
                            })
                            .await
                    };
                    send_reply(reply, result);
                    break;
                }
                Command::Close(reply) => {
                    dispose(active.take());
                    drop(transaction);
                    send_reply(reply, Ok(()));
                    break 'connection;
                }
            }
        }
    }
    drop(client);
    pump.abort();
}

#[cfg(test)]
mod tests {
    use super::requires_implicit_transaction;

    #[test]
    fn classifies_commands_forbidden_in_explicit_transactions() {
        for sql in [
            "VACUUM",
            " -- maintenance\n VACUUM (ANALYZE) public.items",
            "CREATE /* outside */ DATABASE scratch",
            "DROP DATABASE scratch",
            "CREATE TABLESPACE fast LOCATION '/tmp/fast'",
            "DROP TABLESPACE fast",
            "ALTER SYSTEM SET work_mem = '4MB'",
            "REINDEX DATABASE app",
            "REINDEX SYSTEM app",
            "REINDEX SCHEMA public",
            "CREATE INDEX CONCURRENTLY by_id ON items(id)",
            "DROP INDEX CONCURRENTLY by_id",
            "REINDEX INDEX CONCURRENTLY by_id",
            "CLUSTER",
            "REFRESH MATERIALIZED VIEW CONCURRENTLY report",
            "DISCARD ALL",
            "CHECKPOINT",
        ] {
            assert!(requires_implicit_transaction(sql), "{sql}");
        }
    }

    #[test]
    fn keeps_result_and_manual_safe_statements_on_the_portal_path() {
        for sql in [
            "SELECT 'VACUUM'",
            "/* VACUUM */ SELECT 1",
            "CREATE TABLE items(id integer)",
            "DROP TABLE items",
            "ALTER TABLE items ADD COLUMN name text",
            "WITH rows AS (SELECT 1) SELECT * FROM rows",
        ] {
            assert!(!requires_implicit_transaction(sql), "{sql}");
        }
    }
}
