use crate::catalog::relation_exists;
use crate::error::{from_engine, over_budget, stale};
use crate::execute::{Stream, checked_columns};
use crate::object::{qualified, relation};
use crate::session::{Db, Session, single};
use async_trait::async_trait;
use choscordb_driver_api::{
    CallGuard, CancelHandle, CancelSignal, Column, DeferredReader, DriverError, ErrorKind,
    ObjectId, PageSize, QuerySummary, Result, ResultCursor, ResultPage, ValueSpool,
};
use std::sync::Arc;

struct Source {
    sql: String,
    columns: Vec<Column>,
    transaction_active: bool,
}

fn describe(db: &Db, object: &ObjectId, max_schema_bytes: usize) -> Result<Source> {
    let table = relation(object)?;
    relation_exists(db, &table)?;
    let sql = format!("SELECT * FROM {}", qualified(&table));
    let statement = single(&db.quiet_link()?, &sql)?;
    let columns = checked_columns(&statement.columns(), max_schema_bytes)?;
    Ok(Source {
        sql,
        columns,
        transaction_active: db.in_transaction(),
    })
}

struct PageRequest {
    sql: String,
    columns: Vec<Column>,
    values: ValueSpool,
    index: u64,
    size: PageSize,
    max_bytes: usize,
}

fn read_page(db: &Db, mut request: PageRequest) -> Result<ResultPage> {
    let statement = single(&db.quiet_link()?, &request.sql)?;
    if checked_columns(&statement.columns(), usize::MAX)? != request.columns {
        return Err(stale("table definition"));
    }
    Stream::new(statement.execute(true).map_err(from_engine)?).page(
        &mut request.values,
        request.index,
        request.size,
        request.max_bytes,
    )
}

pub(crate) async fn open(
    session: Arc<Session>,
    object: ObjectId,
    max_schema_bytes: usize,
) -> Result<ObjectCursor> {
    let source = session
        .call(CallGuard::NONE, move |db| {
            describe(db, &object, max_schema_bytes)
        })
        .await?;
    Ok(ObjectCursor {
        session: Some(session),
        source,
        values: ValueSpool::new()?,
        cancel: CancelSignal::new(),
        position: 0,
        index: 0,
        done: false,
    })
}

pub(crate) struct ObjectCursor {
    session: Option<Arc<Session>>,
    source: Source,
    values: ValueSpool,
    cancel: Arc<CancelSignal>,
    position: u64,
    index: u64,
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
        if max_bytes < size_of::<ResultPage>() {
            return Err(over_budget());
        }
        if self.done {
            return Ok(ResultPage {
                index: self.index,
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
            index: self.index,
            size,
            max_bytes,
        };
        let (page, transaction_active) = session
            .call(
                CallGuard {
                    cancel: Some(&self.cancel),
                    deadline: None,
                },
                move |db| Ok((read_page(db, request)?, db.in_transaction())),
            )
            .await?;
        self.source.transaction_active = transaction_active;
        self.position += page.rows.len() as u64;
        self.index += 1;
        self.done = !page.has_more;
        Ok(page)
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary {
            transaction_active: Some(self.source.transaction_active),
            ..Default::default()
        }
    }
    async fn close(&mut self) -> Result<()> {
        self.cancel.request();
        self.session = None;
        Ok(())
    }
}
