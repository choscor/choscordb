use crate::catalog::{of_table, required};
use crate::error::{closed, over_budget, stale};
use crate::execute::header;
use crate::object::{qualified, relation};
use crate::session::{Client, Guard, Session};
use crate::value::RowShape;
use async_trait::async_trait;
use choscordb_driver_api::{
    CancelHandle, CancelSignal, Column, DeferredReader, ObjectId, PageSize, QuerySummary, Result,
    ResultCursor, ResultPage, Row, ValueSpool, row_estimated_bytes,
};
use std::sync::Arc;

const MAX_UNSORTED_ROWS: u64 = 1_000_000;

struct Source {
    sql: String,
    columns: Vec<Column>,
}

async fn describe(
    client: &mut Client,
    object: ObjectId,
    max_schema_bytes: usize,
) -> Result<Source> {
    let (table, _) = relation(&object)?;
    let row = client
        .first(format!(
            "SELECT sorting_key, engine LIKE '%MergeTree', toString(ifNull(total_rows, 0)) FROM system.tables WHERE {}",
            of_table(&table)
        ))
        .await?
        .ok_or_else(|| stale("table or view"))?;
    let mut values = row.into_iter();
    let sorting = required(values.next())?;
    let parts = crate::catalog::yes(values.next());
    let rows: u64 = required(values.next())?.parse().unwrap_or(u64::MAX);
    let name = qualified(&table);
    let mut order: Vec<&str> = Vec::new();
    if !sorting.is_empty() {
        order.push(&sorting);
    }
    if parts && (!sorting.is_empty() || rows <= MAX_UNSORTED_ROWS) {
        order.extend(["_part", "_part_offset"]);
    }
    let mut sql = format!("SELECT * FROM {name}");
    if !order.is_empty() {
        sql.push_str(&format!(" ORDER BY {}", order.join(", ")));
    }
    let mut reply = client.send(format!("SELECT * FROM {name} LIMIT 0")).await?;
    let (columns, _) = header(&mut reply, max_schema_bytes).await?;
    reply.finish().await?;
    client.settled();
    Ok(Source { sql, columns })
}

struct PageRequest {
    sql: String,
    columns: Vec<Column>,
    values: ValueSpool,
    index: u64,
    size: PageSize,
    max_bytes: usize,
}

async fn read_page(client: &mut Client, mut request: PageRequest) -> Result<ResultPage> {
    let mut reply = client.send(request.sql).await?;
    let (columns, shape) = header(&mut reply, usize::MAX).await?;
    if columns != request.columns {
        return Err(stale("table definition"));
    }
    let mut page = ResultPage {
        index: request.index,
        rows: Vec::new(),
        has_more: false,
    };
    let mut used = std::mem::size_of::<ResultPage>();
    while let Some(line) = reply.line().await? {
        if page.rows.len() == request.size.get() as usize {
            page.has_more = true;
            break;
        }
        let mut row = RowShape::row(&shape, &line)?;
        request.values.defer_large(&mut row)?;
        used += std::mem::size_of::<Row>() + row_estimated_bytes(&row);
        if used > request.max_bytes {
            if page.rows.is_empty() {
                return Err(over_budget());
            }
            page.has_more = true;
            client.abandon();
            page.rows.shrink_to_fit();
            return Ok(page);
        }
        page.rows.push(row);
    }
    page.rows.shrink_to_fit();
    reply.finish().await?;
    client.settled();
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
            Box::new(move |client| Box::pin(describe(client, object, max_schema_bytes))),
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
        let session = self.session.clone().ok_or_else(closed)?;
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
                "{} LIMIT {} OFFSET {}",
                self.source.sql,
                u64::from(size.get()) + 1,
                self.position
            ),
            columns: self.source.columns.clone(),
            values: self.values.clone(),
            index: self.page,
            size,
            max_bytes,
        };
        let page = session
            .call(
                Guard::cancelled_by(self.cancel.clone()),
                Box::new(move |client| Box::pin(read_page(client, request))),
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
