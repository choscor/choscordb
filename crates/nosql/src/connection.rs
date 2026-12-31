use crate::{
    catalog,
    cursor::ObjectCursor,
    error::{cancelled, invalid, no_transactions, schema_limit},
    object::{DatasetRef, StoreObject},
    output::Output,
    session::{Guard, Job, Session},
    store::{DatasetGroup, Family, Server, Store},
    transfer::{Transfer, perform, read, script},
};
use async_trait::async_trait;
use choscordb_driver_api::{
    BackupScript, CancelHandle, CancelSignal, CatalogWindow, Column, Connection, DatabaseList,
    DriverError, EditBatchSummary, EditQueryTarget, EditStatement, EditStream, EditTarget,
    ErrorKind, MAX_CATALOG_OBJECTS, MetadataPage, ObjectDataTime, ObjectId, QueryOptions,
    RecordChunk, Result, ResultCursor, ResultSpool, Row, SchemaObject, SessionOpener, ValueSpool,
    catalog_limit,
};
use choscordb_sql_language::{SqlDialect, statement_ranges};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RESULT_SETS: usize = 64;

pub(crate) struct StoreConnection<S: Server> {
    server: Arc<S>,
    session: Arc<Session<S>>,
    catalog: Arc<Session<S>>,
    next: Arc<CancelSignal>,
}

struct SiblingSessions<S>(Arc<S>);

#[async_trait]
impl<S: Server> SessionOpener for SiblingSessions<S> {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        Ok(Box::new(StoreConnection::open(self.0.clone()).await?))
    }
}

async fn run_all<S: Store>(
    store: &mut S,
    text: String,
    dialect: SqlDialect,
    mut output: Output,
) -> Result<()> {
    let ranges = statement_ranges(&text, dialect);
    if ranges.is_empty() {
        return Err(invalid("Enter a statement."));
    }
    if ranges.len() > MAX_RESULT_SETS {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            format!("One run accepts up to {MAX_RESULT_SETS} statements."),
        ));
    }
    let last = ranges.len() - 1;
    for (index, range) in ranges.into_iter().enumerate() {
        output.next_statement(index < last);
        store
            .run(text.get(range).unwrap_or_default(), &mut output)
            .await?;
        output.finish()?;
    }
    Ok(())
}

async fn apply<S: Store>(
    store: &mut S,
    mut stream: EditStream,
    product: &str,
) -> Result<EditBatchSummary> {
    let mut affected_rows = Vec::new();
    loop {
        let statements = stream
            .next_rows()
            .await
            .map_err(|error| error.after_saved(product, affected_rows.len()))?;
        let Some(statements) = statements else {
            return Ok(EditBatchSummary { affected_rows });
        };
        for statement in statements {
            let index = affected_rows.len();
            let rows = write(store, &statement)
                .await
                .map_err(|error| error.at_statement(index).after_saved(product, index))?;
            affected_rows.push(rows);
            stream.progress.advance();
        }
    }
}

async fn write<S: Store>(store: &mut S, statement: &EditStatement) -> Result<u64> {
    let rows = store.write(&statement.sql).await?;
    if statement
        .expected_rows
        .is_some_and(|expected| expected != rows)
    {
        return Err(DriverError::new(
            ErrorKind::Query,
            "The row changed or no longer exists. Refresh the data and edit it again.",
        ));
    }
    Ok(rows)
}

impl<S: Server> StoreConnection<S> {
    pub(crate) async fn open(server: Arc<S>) -> Result<Self> {
        let store = server.connect().await?;
        Ok(Self {
            session: Session::opened(server.clone(), store),
            catalog: Session::on_demand(server.clone()),
            next: CancelSignal::new(),
            server,
        })
    }
    fn dataset(object: &ObjectId) -> Result<(DatasetRef, DatasetGroup)> {
        StoreObject::dataset(object, S::ENGINE.traits().id, S::Family::GROUPS)
    }
    async fn inspect<T: Send + 'static>(&self, job: Job<S::Store, T>) -> Result<T> {
        self.catalog.call(Guard::within(CATALOG_TIMEOUT), job).await
    }
    async fn inspect_in_session<T: Send + 'static>(&self, job: Job<S::Store, T>) -> Result<T> {
        self.session.call(Guard::within(CATALOG_TIMEOUT), job).await
    }
    async fn transfer<T: Send + 'static>(&mut self, job: Job<S::Store, T>) -> Result<T> {
        let cancel = self.take_cancellation()?;
        self.session.call(Guard::cancelled_by(cancel), job).await
    }
    fn take_cancellation(&mut self) -> Result<Arc<CancelSignal>> {
        let cancel = std::mem::replace(&mut self.next, CancelSignal::new());
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        Ok(cancel)
    }
}

#[async_trait]
impl<S: Server> Connection for StoreConnection<S> {
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(SiblingSessions(self.server.clone())))
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.session.ensure_open().await?;
        Ok(Some(false))
    }
    async fn ping(&mut self) -> Result<()> {
        self.inspect_in_session(Box::new(|store| store.ping()))
            .await
    }
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        self.next.clone()
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        options: QueryOptions,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        if max_schema_bytes < std::mem::size_of::<Vec<Column>>() {
            return Err(schema_limit());
        }
        if !options.auto_commit {
            return Err(no_transactions(S::ENGINE.traits().label));
        }
        let cancel = self.take_cancellation()?;
        let results = ResultSpool::new(ValueSpool::new()?, cancelled());
        let output = Output::new(results.clone(), max_schema_bytes);
        let text = sql.to_owned();
        let guard = Guard {
            cancel: cancel.clone(),
            deadline: options.timeout.map(|timeout| Instant::now() + timeout),
            results: Some(results.clone()),
        };
        self.session
            .start(
                guard,
                Box::new(move |store| Box::pin(run_all(store, text, S::ENGINE.into(), output))),
            )
            .await?;
        Ok(Box::new(results.open(cancel, false).await?))
    }
    async fn open_object(
        &mut self,
        object: &ObjectId,
        time: &ObjectDataTime,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        time.require_current()?;
        let (dataset, _) = Self::dataset(object)?;
        let cursor = ObjectCursor::open(self.catalog.clone(), dataset, max_schema_bytes).await?;
        Ok(Box::new(cursor))
    }
    async fn inspect_edit_target(&mut self, object: &ObjectId) -> Result<EditTarget> {
        let (dataset, group) = Self::dataset(object)?;
        if group.view {
            return Ok(EditTarget {
                qualified_name: dataset.qualified(),
                reason: "A view cannot be edited.".into(),
                ..Default::default()
            });
        }
        self.inspect(Box::new(move |store| {
            Box::pin(async move { S::Family::edit_target(store, &dataset).await })
        }))
        .await
    }
    async fn inspect_edit_query(
        &mut self,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        let sql = sql.to_owned();
        self.inspect_in_session(Box::new(move |store| {
            Box::pin(async move { S::Family::edit_query(store, &sql, result_columns).await })
        }))
        .await
    }
    async fn apply_edit_stream(&mut self, stream: EditStream) -> Result<EditBatchSummary> {
        self.session
            .call(
                Guard::cancelled_by(CancelSignal::new()),
                Box::new(move |store| Box::pin(apply(store, stream, S::ENGINE.traits().label))),
            )
            .await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        let page = self
            .load_metadata_page(parent, 0, MAX_CATALOG_OBJECTS as u32)
            .await?;
        if page.next_offset.is_some() {
            return Err(catalog_limit());
        }
        Ok(page.objects)
    }
    async fn load_metadata_page(
        &mut self,
        parent: Option<ObjectId>,
        offset: u64,
        limit: u32,
    ) -> Result<MetadataPage> {
        let window = CatalogWindow::new(offset, limit)?;
        self.inspect(Box::new(move |store| {
            Box::pin(catalog::load_page::<S>(store, parent, window))
        }))
        .await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        let (dataset, _) = Self::dataset(object)?;
        self.inspect(Box::new(move |store| {
            Box::pin(async move { S::Family::definition(store, &dataset).await })
        }))
        .await
    }
    async fn explain_plan_rows(&mut self, statement: &str) -> Result<Option<Vec<Row>>> {
        let statement = statement.to_owned();
        self.inspect_in_session(Box::new(move |store| {
            Box::pin(async move { store.plan(&statement).await })
        }))
        .await
    }
    async fn list_databases(&mut self) -> Result<DatabaseList> {
        self.inspect_in_session(Box::new(|store| store.databases()))
            .await
    }
    async fn backup_script(&mut self) -> Result<BackupScript> {
        self.transfer(Box::new(|store| {
            Box::pin(async move { script(store.contents(None).await?) })
        }))
        .await
    }
    async fn copy_script(&mut self, objects: &[ObjectId]) -> Result<BackupScript> {
        let mut chosen = Vec::with_capacity(objects.len());
        for object in objects {
            let (dataset, group) = Self::dataset(object)?;
            if group.view {
                return Err(invalid(format!("{} has no data of its own.", dataset.name)));
            }
            chosen.push(dataset);
        }
        self.transfer(Box::new(move |store| {
            Box::pin(async move { script(store.contents(Some(&chosen)).await?) })
        }))
        .await
    }
    async fn read_records(&mut self, source: &str, after: Option<String>) -> Result<RecordChunk> {
        let source = source.to_owned();
        self.transfer(Box::new(move |store| {
            Box::pin(async move { read(store, &source, after).await })
        }))
        .await
    }
    async fn backup_step(&mut self, step: &str) -> Result<Option<String>> {
        let step = step.to_owned();
        self.transfer(Box::new(move |store| {
            Box::pin(async move { perform(store, &step).await })
        }))
        .await
    }
    async fn keep_restored(&mut self) -> Result<()> {
        self.transfer(Box::new(|store| {
            Box::pin(async move { store.keep().await })
        }))
        .await
    }
    async fn commit(&mut self) -> Result<()> {
        Err(no_transactions(S::ENGINE.traits().label))
    }
    async fn rollback(&mut self) -> Result<()> {
        Err(no_transactions(S::ENGINE.traits().label))
    }
    async fn close(&mut self) -> Result<()> {
        let session = self.session.close().await;
        self.catalog.close().await?;
        session
    }
}

impl<S: Server> Drop for StoreConnection<S> {
    fn drop(&mut self) {
        self.session.request_stop();
        self.catalog.request_stop();
    }
}
