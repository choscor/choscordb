use crate::catalog::required;
use crate::error::{cancelled, stale};
use crate::object::{qualified, quote, relation};
use crate::session::{Db, Guard, Session};
use crate::value::{Kind, cell, columns, kind};
use async_trait::async_trait;
use choscordb_driver_api::{
    CancelHandle, CancelSignal, Column, DeferredReader, DriverError, ErrorKind, ObjectId, PageSize,
    QuerySummary, Result, ResultCursor, ResultPage, Row, Value, ValueSpool, row_estimated_bytes,
};
use mssql_tds::connection::tds_client::{ResultSet, StatementResult};
use std::sync::Arc;

struct Source {
    sql: String,
    columns: Vec<Column>,
    kinds: Arc<[Kind]>,
}

async fn describe(db: &mut Db, object: ObjectId, max_schema_bytes: usize) -> Result<Source> {
    let table = relation(&object)?;
    let name = qualified(&table);
    crate::catalog::relation_exists(db, &table).await?;
    let order = db
        .rows(
            "SELECT c.name, ic.is_descending_key FROM sys.index_columns ic JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE ic.object_id = OBJECT_ID(@P1) AND ic.key_ordinal > 0 AND ic.index_id = (SELECT TOP (1) i.index_id FROM sys.indexes i WHERE i.object_id = OBJECT_ID(@P1) AND i.is_unique = 1 AND i.has_filter = 0 AND i.is_disabled = 0 AND i.type IN (1, 2) ORDER BY i.type, i.is_primary_key DESC, i.index_id) ORDER BY ic.key_ordinal",
            &[&name],
        )
        .await?
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let column = quote(&required(values.next())?);
            let descending = crate::catalog::yes(values.next());
            Ok(column + if descending { " DESC" } else { "" })
        })
        .collect::<Result<Vec<_>>>()?;
    let result = db.batch(format!("SELECT TOP (0) * FROM {name}")).await?;
    if result != StatementResult::Rows {
        return Err(stale("table or view"));
    }
    let metadata = db.client.get_metadata();
    let schema = columns(metadata, max_schema_bytes)?;
    let kinds = metadata.iter().map(kind).collect();
    db.finish_batch(result).await?;
    let order = if order.is_empty() {
        "(SELECT NULL)".to_owned()
    } else {
        order.join(", ")
    };
    Ok(Source {
        sql: format!("SELECT * FROM {name} ORDER BY {order}"),
        columns: schema,
        kinds,
    })
}

struct PageRequest {
    sql: String,
    columns: Vec<Column>,
    kinds: Arc<[Kind]>,
    values: ValueSpool,
    index: u64,
    size: PageSize,
    max_bytes: usize,
}

fn over_budget() -> DriverError {
    DriverError::new(ErrorKind::ResourceLimit, "Result exceeds the memory budget")
}

async fn read_page(db: &mut Db, mut request: PageRequest) -> Result<ResultPage> {
    let result = db.batch(request.sql).await?;
    if result != StatementResult::Rows
        || columns(db.client.get_metadata(), usize::MAX)? != request.columns
    {
        return Err(stale("table definition"));
    }
    let mut page = ResultPage {
        index: request.index,
        rows: Vec::new(),
        has_more: false,
    };
    let mut used = std::mem::size_of::<ResultPage>();
    while let Some(row) = db.next_row().await? {
        if page.rows.len() == request.size.get() as usize {
            page.has_more = true;
            break;
        }
        let kinds = request.kinds.clone();
        let mut row: Row = row
            .into_iter()
            .zip(kinds.iter())
            .map(|(value, kind)| cell(*kind, value))
            .collect::<Vec<Value>>();
        request.values.defer_large(&mut row)?;
        used += std::mem::size_of::<Row>() + row_estimated_bytes(&row);
        if used > request.max_bytes {
            if page.rows.is_empty() {
                return Err(over_budget());
            }
            page.has_more = true;
            break;
        }
        page.rows.push(row);
    }
    page.rows.shrink_to_fit();
    db.client
        .close_query()
        .await
        .map_err(crate::error::from_tds)?;
    Ok(page)
}

pub(crate) async fn open(
    session: Arc<Session>,
    object: ObjectId,
    max_schema_bytes: usize,
) -> Result<ObjectCursor> {
    let source = session
        .call(
            Guard::none(),
            Box::new(move |db| Box::pin(describe(db, object, max_schema_bytes))),
        )
        .await?;
    Ok(ObjectCursor {
        session: Some(session),
        source,
        values: ValueSpool::new()?,
        cancel: CancelSignal::new(),
        position: 0,
        page: 0,
        done: false,
    })
}

pub(crate) struct ObjectCursor {
    session: Option<Arc<Session>>,
    source: Source,
    values: ValueSpool,
    cancel: Arc<CancelSignal>,
    position: u64,
    page: u64,
    done: bool,
}

#[async_trait]
impl ResultCursor for ObjectCursor {
    fn independent_cancellation_handle(&self) -> Option<Arc<dyn CancelHandle>> {
        Some(self.cancel.clone())
    }
    fn deferred_reader(&self) -> Option<Arc<dyn DeferredReader>> {
        Some(self.values.reader())
    }
    fn columns(&self) -> &[Column] {
        &self.source.columns
    }
    async fn fetch_page_bounded(&mut self, size: PageSize, max_bytes: usize) -> Result<ResultPage> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| DriverError::new(ErrorKind::Disconnected, "The result is closed"))?;
        if self.cancel.is_cancelled() {
            return Err(cancelled());
        }
        if max_bytes < std::mem::size_of::<ResultPage>() {
            return Err(over_budget());
        }
        if self.done {
            return Ok(ResultPage {
                index: self.page,
                rows: Vec::new(),
                has_more: false,
            });
        }
        let request = PageRequest {
            sql: format!(
                "{} OFFSET {} ROWS FETCH NEXT {} ROWS ONLY",
                self.source.sql,
                self.position,
                u64::from(size.get()) + 1
            ),
            columns: self.source.columns.clone(),
            kinds: self.source.kinds.clone(),
            values: self.values.clone(),
            index: self.page,
            size,
            max_bytes,
        };
        let page = session
            .call(
                Guard {
                    cancel: self.cancel.clone(),
                    ..Guard::none()
                },
                Box::new(move |db| Box::pin(read_page(db, request))),
            )
            .await?;
        self.position += page.rows.len() as u64;
        self.page += 1;
        self.done = !page.has_more;
        Ok(page)
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary::default()
    }
    async fn close(&mut self) -> Result<()> {
        self.cancel.request();
        self.session = None;
        Ok(())
    }
}
