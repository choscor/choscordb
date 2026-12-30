use crate::{
    error::{closed, over_budget, schema_limit},
    object::DatasetRef,
    session::{Guard, Session},
    store::{Browse, Family, PageLimit, Server},
};
use async_trait::async_trait;
use choscordb_driver_api::{
    CancelHandle, CancelSignal, Column, DeferredReader, PageSize, QuerySummary, Result,
    ResultCursor, ResultPage, Row, ValueSpool, row_estimated_bytes,
};
use std::sync::Arc;

type Position<S> = <<S as Server>::Family as Family<<S as Server>::Store>>::Position;

pub(crate) struct ObjectCursor<S: Server> {
    session: Option<Arc<Session<S>>>,
    dataset: DatasetRef,
    columns: Vec<Column>,
    next: Option<Position<S>>,
    values: ValueSpool,
    cancel: Arc<CancelSignal>,
    page: u64,
}

impl<S: Server> ObjectCursor<S> {
    pub(crate) async fn open(
        session: Arc<Session<S>>,
        dataset: DatasetRef,
        max_schema_bytes: usize,
    ) -> Result<Self> {
        let cancel = CancelSignal::new();
        let target = dataset.clone();
        let Browse { columns, start } = session
            .call(
                Guard::cancelled_by(cancel.clone()),
                Box::new(move |store| {
                    Box::pin(async move { S::Family::browse(store, &target).await })
                }),
            )
            .await?;
        if crate::output::schema_bytes(&columns) > max_schema_bytes {
            return Err(schema_limit());
        }
        Ok(Self {
            session: Some(session),
            dataset,
            columns,
            next: Some(start),
            values: ValueSpool::new()?,
            cancel,
            page: 0,
        })
    }

    async fn read(&mut self, limit: PageLimit) -> Result<ResultPage> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| closed(S::ENGINE.traits().label))?;
        let mut page = ResultPage {
            index: self.page,
            rows: Vec::new(),
            has_more: false,
        };
        let Some(position) = self.next.clone() else {
            return Ok(page);
        };
        let (dataset, columns, mut values) = (
            self.dataset.clone(),
            self.columns.clone(),
            self.values.clone(),
        );
        let read = session
            .call(
                Guard::cancelled_by(self.cancel.clone()),
                Box::new(move |store| {
                    Box::pin(async move {
                        let mut page =
                            S::Family::page(store, &dataset, &columns, position, limit).await?;
                        for row in &mut page.rows {
                            values.defer_large(row)?;
                        }
                        Ok(page)
                    })
                }),
            )
            .await?;
        let used: usize = read
            .rows
            .iter()
            .map(|row| std::mem::size_of::<Row>() + row_estimated_bytes(row))
            .sum();
        if used > limit.bytes {
            return Err(over_budget());
        }
        page.rows = read.rows;
        page.rows.shrink_to_fit();
        page.has_more = read.next.is_some();
        self.next = read.next;
        self.page += 1;
        Ok(page)
    }
}

#[async_trait]
impl<S: Server> ResultCursor for ObjectCursor<S> {
    fn independent_cancellation_handle(&self) -> Option<Arc<dyn CancelHandle>> {
        Some(self.cancel.clone())
    }
    fn deferred_reader(&self) -> Option<Arc<dyn DeferredReader>> {
        Some(self.values.reader())
    }
    fn columns(&self) -> &[Column] {
        &self.columns
    }
    async fn fetch_page_bounded(&mut self, size: PageSize, max_bytes: usize) -> Result<ResultPage> {
        let bytes = max_bytes
            .checked_sub(std::mem::size_of::<ResultPage>())
            .ok_or_else(over_budget)?;
        self.read(PageLimit {
            rows: size.get() as usize,
            bytes,
        })
        .await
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

#[cfg(test)]
#[path = "cursor_tests.rs"]
mod tests;
