use crate::http::{ROWS_FORMAT, Reply};
use crate::session::Client;
use crate::value::{RowShape, column, columns};
use choscordb_driver_api::{
    Column, DriverError, ErrorKind, Result, ResultSpool, SPOOL_BATCH_BYTES, SPOOL_BATCH_ROWS,
};
use choscordb_sql_language::{SqlDialect, leading_word, statement_ranges};
use std::sync::Arc;

const MAX_RESULT_SETS: usize = 64;

pub(crate) struct Request {
    pub(crate) sql: String,
    pub(crate) max_schema_bytes: usize,
    pub(crate) results: Arc<ResultSpool>,
}

pub(crate) async fn header(
    reply: &mut Reply,
    max_schema_bytes: usize,
) -> Result<(Vec<Column>, RowShape)> {
    match reply.format.as_deref() {
        None => Ok((Vec::new(), RowShape::Line)),
        Some(ROWS_FORMAT) => {
            let names = reply.line().await?.unwrap_or_default();
            let types = reply.line().await?.unwrap_or_default();
            let columns = columns(&names, &types, max_schema_bytes)?;
            let shape = RowShape::of(&columns);
            Ok((columns, shape))
        }
        Some(format) => Ok((
            vec![column(format.to_owned(), "String".into())],
            RowShape::Line,
        )),
    }
}

async fn rows(results: &ResultSpool, set: usize, reply: &mut Reply, shape: RowShape) -> Result<()> {
    let mut batch_rows = 1;
    loop {
        let mut batch = Vec::with_capacity(batch_rows);
        let mut bytes = 0usize;
        while batch.len() < batch_rows && bytes < SPOOL_BATCH_BYTES {
            let Some(line) = reply.line().await? else {
                break;
            };
            bytes += line.len();
            batch.push(line);
        }
        if batch.is_empty() {
            return Ok(());
        }
        let shape = shape.clone();
        results
            .append(set, batch.len() as u64, move |writer| {
                batch
                    .iter()
                    .try_for_each(|line| writer.write(shape.row(line)?))
            })
            .await?;
        batch_rows = (batch_rows * 2).min(SPOOL_BATCH_ROWS);
    }
}

async fn statement(client: &mut Client, sql: &str, request: &Request, more: bool) -> Result<()> {
    let mut reply = client.send(sql).await?;
    let (columns, shape) = header(&mut reply, request.max_schema_bytes).await?;
    let has_rows = !columns.is_empty();
    let set = request.results.begin_set(columns)?;
    if has_rows {
        rows(&request.results, set, &mut reply, shape).await?;
    }
    reply.finish().await?;
    client.settled();
    let inserts = leading_word(sql, SqlDialect::ClickHouse).as_deref() == Some("INSERT");
    {
        let mut state = request.results.lock()?;
        let set = state.sets.get_mut(set).ok_or_else(|| {
            DriverError::new(ErrorKind::Internal, "The ClickHouse result set is missing")
        })?;
        set.done = true;
        set.finalized = true;
        set.summary.affected_rows = reply.written_rows.filter(|_| inserts);
        set.summary.has_more_results = more;
        set.summary.transaction_active = Some(false);
    }
    request.results.notify();
    Ok(())
}

pub(crate) async fn produce(client: &mut Client, request: Request) -> Result<()> {
    let ranges = statement_ranges(&request.sql, SqlDialect::ClickHouse);
    if ranges.is_empty() {
        return Err(crate::error::invalid("Enter a ClickHouse statement"));
    }
    if ranges.len() > MAX_RESULT_SETS {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            format!("One run accepts up to {MAX_RESULT_SETS} statements"),
        ));
    }
    let last = ranges.len() - 1;
    for (index, range) in ranges.into_iter().enumerate() {
        let sql = request
            .sql
            .get(range)
            .unwrap_or_default()
            .trim_end()
            .trim_end_matches(';');
        statement(client, sql, &request, index < last).await?;
    }
    Ok(())
}
