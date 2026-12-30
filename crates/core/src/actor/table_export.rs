use super::*;
use crate::operation::{Stops, connection_closing, session_lost};
use crate::{ExportId, TableExportSource, TableExportTarget};
use choscordb_export::{ExportSink, ExportSource, FileSink, Limits};

struct CursorSource {
    cursor: Box<dyn ResultCursor>,
    reader: Option<Arc<dyn DeferredReader>>,
    page_size: PageSize,
    page_bytes: usize,
    done: bool,
}

#[async_trait::async_trait]
impl ExportSource for CursorSource {
    fn columns(&self) -> &[Column] {
        self.cursor.columns()
    }
    async fn next_page(&mut self) -> Result<Option<ResultPage>> {
        if self.done {
            return Ok(None);
        }
        let page = self
            .cursor
            .fetch_page_bounded(self.page_size, self.page_bytes)
            .await?;
        self.done = !page.has_more;
        Ok(Some(page))
    }
    async fn read_value_chunk(
        &mut self,
        handle: Handle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<ValueChunk> {
        self.reader
            .as_ref()
            .ok_or_else(|| {
                DriverError::new(ErrorKind::StaleHandle, "Original value is unavailable")
            })?
            .read_chunk(handle, offset, max_bytes)
    }
}

struct Segment<'a>(&'a mut FileSink);

#[async_trait::async_trait]
impl ExportSink for Segment<'_> {
    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.0.write(bytes).await
    }
    async fn finish(&mut self) -> Result<()> {
        Ok(())
    }
    async fn abort(&mut self) {}
}

const CANCELLED: &str = "Export cancelled";

async fn open_rows(
    connection: &mut dyn Connection,
    target: &TableExportTarget,
    source: &TableExportSource,
    page_bytes: usize,
) -> Result<Box<dyn ResultCursor>> {
    match source {
        TableExportSource::Statement(sql) => connection.execute(sql, QueryOptions::default()).await,
        TableExportSource::Object => {
            let time = ObjectDataTime::default();
            connection
                .open_object(&target.object, &time, page_bytes)
                .await
        }
    }
}

async fn export_table(
    connection: &mut dyn Connection,
    sink: &mut FileSink,
    target: &TableExportTarget,
    stops: &Stops,
) -> Result<u64> {
    let cancel = connection.cancellation_handle();
    if let Some(drop) = &target.drop {
        sink.write(format!("{drop}\n").as_bytes()).await?;
    }
    if target.structure {
        let ddl = connection.object_ddl(&target.object);
        let ddl = stops.interruptible(cancel.clone(), ddl).await?;
        let ddl = ddl.trim_end();
        let end = if ddl.ends_with(';') { "" } else { ";" };
        sink.write(format!("{ddl}{end}\n").as_bytes()).await?;
    }
    let Some(data) = &target.data else {
        return Ok(0);
    };
    stops.check(CANCELLED)?;
    let limits = Limits::default();
    let cursor = open_rows(connection, target, &data.source, limits.page_bytes);
    let cursor = stops.interruptible(cancel.clone(), cursor).await?;
    let cancel = cursor.independent_cancellation_handle().unwrap_or(cancel);
    let mut source = CursorSource {
        reader: cursor.deferred_reader(),
        cursor,
        page_size: PageSize::default(),
        page_bytes: limits.page_bytes,
        done: false,
    };
    let mut segment = Segment(sink);
    let report = tokio::select! {
        biased;
        report = choscordb_export::export(
            &mut source,
            &mut segment,
            data.format.clone(),
            stops.cancellation.clone(),
            limits,
            None,
        ) => report,
        () = stops.closed() => Err(connection_closing()),
    };
    match report {
        Ok(report) => {
            stops.until_closed(source.cursor.close()).await?;
            Ok(report.rows)
        }
        Err(error) => match stops.stop(&*cancel, source.cursor.close()).await {
            Err(lost) if session_lost(&lost) => Err(lost),
            _ => Err(error),
        },
    }
}

async fn export_target(
    connection: &mut dyn Connection,
    open: &mut Option<FileSink>,
    target: &TableExportTarget,
    last_in_file: bool,
    stops: &Stops,
) -> Result<u64> {
    stops.check(CANCELLED)?;
    let sink = match open {
        Some(sink) => sink,
        None => open.insert(FileSink::create(target.destination.clone()).await?),
    };
    let count = export_table(connection, sink, target, stops).await?;
    if last_in_file && let Some(mut sink) = open.take() {
        sink.finish().await?;
    }
    Ok(count)
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    export: ExportId,
    targets: Vec<TableExportTarget>,
    stops: &Stops,
    events: &EventSink,
) -> bool {
    let total = targets.len() as u64;
    let mut rows = 0;
    let mut open: Option<FileSink> = None;
    for (index, target) in targets.iter().enumerate() {
        let last_in_file = targets
            .get(index + 1)
            .is_none_or(|next| next.destination != target.destination);
        let result = export_target(connection, &mut open, target, last_in_file, stops).await;
        match result {
            Ok(count) => {
                rows += count;
                send(
                    events,
                    Event::TableExportProgress {
                        export,
                        completed: index as u64 + 1,
                        total,
                        rows,
                    },
                )
                .await;
            }
            Err(error) => {
                let lost = session_lost(&error);
                if let Some(mut sink) = open.take() {
                    sink.abort().await;
                }
                send(
                    events,
                    Event::TableExportFailed {
                        export,
                        table: target.label.clone(),
                        error,
                    },
                )
                .await;
                return lost;
            }
        }
    }
    send(
        events,
        Event::TableExportFinished {
            export,
            tables: total,
            rows,
        },
    )
    .await;
    false
}
