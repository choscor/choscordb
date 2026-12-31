use super::migration_session::{SavedSession, check_no_transaction};
use super::*;
use crate::migration::plan::{
    Product, RowQuery, SourceColumn, SourceForeignKey, SourceTable, parents_first, select_rows,
};
use crate::migration::{MigrationRequest, SourceMessage};
use crate::operation::{Stops, connection_closing, session_lost};
use crate::table_export::TableExportObject;
use tokio::sync::mpsc::Sender;

pub(super) const CANCELLED: &str = "The copy was cancelled.";
const PAGE_ROWS: u32 = 500;
const PAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_VALUE_BYTES: u64 = 64 * 1024 * 1024;

pub(super) type SourceSender = Sender<Result<SourceMessage>>;

pub(super) fn with_place(error: DriverError, place: &str) -> DriverError {
    DriverError {
        message: format!("{place}: {}", error.message),
        ..error
    }
}

pub(super) fn read_transaction(driver: GridEditDriver) -> Option<&'static str> {
    match driver {
        GridEditDriver::Postgres => {
            Some("BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        }
        GridEditDriver::Mysql => Some("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY"),
        GridEditDriver::Sqlite => Some("BEGIN"),
        GridEditDriver::Duckdb => Some("BEGIN TRANSACTION"),
        GridEditDriver::Oracle => Some("SET TRANSACTION READ ONLY"),
        GridEditDriver::SqlServer | GridEditDriver::ClickHouse => None,
    }
}

fn foreign_keys(edges: Vec<ObjectGraphEdge>, object: &ObjectId) -> Vec<SourceForeignKey> {
    edges
        .into_iter()
        .filter(|edge| edge.source_id == *object)
        .map(|edge| SourceForeignKey {
            columns: edge.source_columns,
            target: edge.target_id.0,
            target_columns: edge.target_columns,
        })
        .collect()
}

async fn describe(
    connection: &mut dyn Connection,
    table: &TableExportObject,
    stops: &Stops,
) -> Result<SourceTable> {
    let object = ObjectId(table.object_id.clone());
    let (schema, name) =
        crate::object_action::object_display_identity(&table.object_id, &table.qualified_name);
    let label = match &schema {
        Some(schema) => format!("{schema}.{name}"),
        None => name.clone(),
    };
    let handle = connection.cancellation_handle();
    let children = connection.load_metadata(Some(object.clone()));
    let children = stops
        .interruptible(handle, children)
        .await
        .map_err(|error| with_place(error, &label))?;
    let handle = connection.cancellation_handle();
    let graph = connection.load_object_graph(&object);
    let graph = stops
        .interruptible(handle, graph)
        .await
        .map_err(|error| with_place(error, &label))?;
    if graph.availability != MetadataAvailability::Available {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            format!("{label}: {}", graph.reason),
        ));
    }
    let known = graph.tables.iter().find(|known| known.id == object);
    let is_key = |name: &str| {
        known.is_some_and(|known| {
            let mut columns = known.columns.iter();
            columns.any(|column| column.primary_key && column.name == name)
        })
    };
    let columns = children
        .iter()
        .filter_map(SchemaObject::column_metadata)
        .map(|column| SourceColumn {
            name: column.name.clone(),
            database_type: column.database_type.clone(),
            nullable: column.nullable != Some(false),
            key: is_key(&column.name),
        })
        .collect();
    let foreign_keys = foreign_keys(graph.edges, &object);
    Ok(SourceTable {
        object: object.0,
        label,
        name,
        qualified_name: table.qualified_name.clone(),
        columns,
        foreign_keys,
    })
}

pub(super) async fn send_message(
    stops: &Stops,
    sender: &SourceSender,
    message: SourceMessage,
) -> Result<()> {
    tokio::select! {
        biased;
        () = stops.closed() => Err(connection_closing()),
        () = stops.cancellation.cancelled() => {
            Err(DriverError::new(ErrorKind::Cancelled, CANCELLED))
        }
        sent = sender.send(Ok(message)) => sent.map_err(|_| {
            DriverError::new(ErrorKind::Cancelled, "The target connection stopped the copy.")
        }),
    }
}

pub(super) struct Reader<'a> {
    pub(super) connection: &'a mut dyn Connection,
    pub(super) stops: &'a Stops,
    pub(super) sender: &'a SourceSender,
}

impl Reader<'_> {
    pub(super) async fn send(&mut self, message: SourceMessage) -> Result<()> {
        send_message(self.stops, self.sender, message).await
    }

    pub(super) async fn rows(&mut self, query: &RowQuery) -> Result<u64> {
        let handle = self.connection.cancellation_handle();
        let cursor = self.connection.execute(&query.sql, QueryOptions::default());
        let mut cursor = self.stops.interruptible(handle.clone(), cursor).await?;
        let read = self.pages(cursor.as_mut(), &handle, query).await;
        match read {
            Ok(count) => {
                self.stops.until_closed(cursor.close()).await?;
                Ok(count)
            }
            Err(error) => match self.stops.stop(&*handle, cursor.close()).await {
                Err(lost) if session_lost(&lost) => Err(lost),
                _ => Err(error),
            },
        }
    }

    async fn pages(
        &mut self,
        cursor: &mut dyn ResultCursor,
        handle: &Arc<dyn CancelHandle>,
        query: &RowQuery,
    ) -> Result<u64> {
        let size = PageSize::new(PAGE_ROWS)?;
        let mut count = 0;
        loop {
            let page = cursor.fetch_page_bounded(size, PAGE_BYTES);
            let page = self.stops.interruptible(handle.clone(), page).await?;
            let has_more = page.has_more;
            count += page.rows.len() as u64;
            let mut rows = resolved(page.rows, cursor.deferred_reader()).await?;
            query.restore_empty(&mut rows);
            if !rows.is_empty() {
                self.send(SourceMessage::Rows(rows)).await?;
            }
            if !has_more {
                self.send(SourceMessage::TableEnd(count)).await?;
                return Ok(count);
            }
        }
    }

    async fn tables(&mut self, request: &MigrationRequest, product: Product) -> Result<()> {
        if let Some(begin) = read_transaction(product.driver) {
            super::sql_file::execute(self.connection, begin, self.stops).await?;
        }
        let mut tables = Vec::with_capacity(request.tables.len());
        for table in &request.tables {
            self.stops.check(CANCELLED)?;
            tables.push(describe(self.connection, table, self.stops).await?);
        }
        let tables = parents_first(tables);
        self.send(SourceMessage::Tables(tables.clone())).await?;
        for table in &tables {
            let query = select_rows(product.driver, table)?;
            self.rows(&query)
                .await
                .map_err(|error| with_place(error, &table.label))?;
        }
        self.send(SourceMessage::End).await
    }
}

async fn resolved(mut rows: Vec<Row>, reader: Option<Arc<dyn DeferredReader>>) -> Result<Vec<Row>> {
    let deferred = |value: &Value| {
        matches!(
            value,
            Value::Deferred { .. } | Value::DeferredFallback { .. }
        )
    };
    if !rows.iter().flatten().any(deferred) {
        return Ok(rows);
    }
    let reader = reader.ok_or_else(|| {
        DriverError::new(
            ErrorKind::StaleHandle,
            "A large value is no longer available.",
        )
    })?;
    tokio::task::spawn_blocking(move || {
        for value in rows.iter_mut().flatten() {
            if let Value::Deferred {
                handle,
                byte_length,
                ..
            }
            | Value::DeferredFallback {
                handle,
                byte_length,
                ..
            } = value
            {
                *value = whole_value(&*reader, *handle, *byte_length)?;
            }
        }
        Ok(rows)
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Internal, "Could not read a large value."))?
}

fn whole_value(reader: &dyn DeferredReader, handle: Handle, length: u64) -> Result<Value> {
    if length > MAX_VALUE_BYTES {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "A value is larger than 64 MiB. ChoscorDB cannot copy it.",
        ));
    }
    let mut bytes = Vec::new();
    let kind = loop {
        let chunk = reader.read_chunk(handle, bytes.len() as u64, MAX_VALUE_CHUNK_BYTES)?;
        if chunk.bytes.is_empty() && (bytes.len() as u64) < length {
            return Err(DriverError::new(
                ErrorKind::Io,
                "A large value ended before its full length.",
            ));
        }
        bytes.extend_from_slice(&chunk.bytes);
        if bytes.len() as u64 >= length {
            break chunk.kind;
        }
    };
    match kind {
        DeferredKind::Binary => Ok(Value::Binary(bytes)),
        DeferredKind::Text => String::from_utf8(bytes)
            .map(Value::Text)
            .map_err(|_| DriverError::new(ErrorKind::Io, "A large text value is not valid UTF-8.")),
    }
}

async fn read(
    connection: &mut dyn Connection,
    product: Product,
    request: &MigrationRequest,
    stops: &Stops,
    sender: &SourceSender,
) -> (Result<()>, bool) {
    let checked = async {
        stops.check(CANCELLED)?;
        check_no_transaction(connection, ("source connection", "copy tables"), stops).await
    };
    if let Err(error) = checked.await {
        let lost = session_lost(&error);
        return (Err(error), lost);
    }
    let saved = match SavedSession::prepare(connection, product, stops).await {
        Ok(saved) => saved,
        Err(error) => return (Err(error), true),
    };
    let mut reader = Reader {
        connection: &mut *connection,
        stops,
        sender,
    };
    let outcome = reader.tables(request, product).await;
    let ended = if read_transaction(product.driver).is_some() {
        stops.until_closed(connection.rollback()).await
    } else {
        Ok(())
    };
    let restored = stops.until_closed(saved.restore(connection)).await;
    let lost = outcome.as_ref().is_err_and(session_lost) || ended.is_err() || restored.is_err();
    (outcome, lost)
}

pub(super) async fn report(outcome: Result<()>, stops: &Stops, sender: &SourceSender) {
    if let Err(error) = outcome {
        let closed = async { sender.send(Err(error)).await.is_err() };
        tokio::select! {
            biased;
            () = stops.closed() => {}
            _ = closed => {}
        }
    }
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    product: Product,
    request: &MigrationRequest,
    stops: &Stops,
    sender: SourceSender,
) -> bool {
    let (outcome, lost) = read(connection, product, request, stops, &sender).await;
    report(outcome, stops, &sender).await;
    lost
}
