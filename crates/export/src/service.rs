use crate::{ExportFormat, format};
use async_trait::async_trait;
use choscordb_driver_api::*;
use std::{io::Write, path::PathBuf, sync::Arc};
use tokio::sync::{Notify, mpsc, oneshot};
#[derive(Clone, Default)]
pub struct Cancellation {
    inner: Arc<CancelState>,
}
#[derive(Default)]
struct CancelState {
    cancelled: EditCancel,
    notify: Notify,
}
impl Cancellation {
    pub fn cancel(&self) {
        self.inner.cancelled.cancel();
        self.inner.notify.notify_waiters();
    }
    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.is_cancelled()
    }
    pub fn edit_cancel(&self) -> EditCancel {
        self.inner.cancelled.clone()
    }
    pub async fn cancelled(&self) {
        loop {
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}
fn cancelled() -> DriverError {
    DriverError::new(ErrorKind::Cancelled, "Export cancelled")
}
fn io_error(error: &std::io::Error) -> DriverError {
    DriverError::new(
        ErrorKind::Io,
        format!("Could not write the export file: {}", disk_failure(error)),
    )
}
fn writer_stopped() -> DriverError {
    DriverError::new(ErrorKind::Internal, "The export writer stopped")
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub rows: u64,
    pub bytes: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub page_bytes: usize,
    pub value_bytes: usize,
    pub encoded_row_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            page_bytes: 64 * 1024 * 1024,
            value_bytes: 64 * 1024 * 1024,
            encoded_row_bytes: 128 * 1024 * 1024,
        }
    }
}
#[async_trait]
pub trait ExportSource: Send {
    fn columns(&self) -> &[Column];
    async fn next_page(&mut self) -> Result<Option<ResultPage>>;
    async fn resolve(&mut self, _handle: Handle, _max_bytes: usize) -> Result<Value> {
        Err(DriverError::new(
            ErrorKind::Unsupported,
            "Whole value resolution unavailable",
        ))
    }
    async fn read_value_chunk(
        &mut self,
        _handle: Handle,
        _offset: u64,
        _max_bytes: usize,
    ) -> Result<ValueChunk> {
        Err(DriverError::new(
            ErrorKind::Unsupported,
            "Chunked value reads unavailable",
        ))
    }
}
#[async_trait]
pub trait ExportSink: Send {
    async fn write(&mut self, bytes: &[u8]) -> Result<()>;
    async fn finish(&mut self) -> Result<()>;
    async fn abort(&mut self);
}
enum FileCommand {
    Write(Vec<u8>, oneshot::Sender<Result<()>>),
    Finish(oneshot::Sender<Result<()>>),
    Abort(oneshot::Sender<()>),
}
const FILE_CHUNK_BYTES: usize = 64 * 1024;
pub struct FileSink {
    commands: mpsc::Sender<FileCommand>,
    buffer: Vec<u8>,
}
impl FileSink {
    async fn flush(&mut self) -> Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let chunk = std::mem::replace(&mut self.buffer, Vec::with_capacity(FILE_CHUNK_BYTES));
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(FileCommand::Write(chunk, tx))
            .await
            .map_err(|_| writer_stopped())?;
        rx.await.map_err(|_| writer_stopped())?
    }
    pub async fn create(destination: PathBuf) -> Result<Self> {
        let (tx, mut rx) = mpsc::channel(2);
        let (ready_tx, ready_rx) = oneshot::channel();
        std::thread::Builder::new()
            .name("choscordb-export".into())
            .spawn(move || {
                let parent = destination
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                let temporary = match tempfile::Builder::new()
                    .prefix(".choscordb-export-")
                    .tempfile_in(parent)
                {
                    Ok(f) => f,
                    Err(error) => {
                        send_reply(ready_tx, Err(io_error(&error)));
                        return;
                    }
                };
                if ready_tx.send(Ok(())).is_err() {
                    return;
                }
                write_commands(temporary, &destination, &mut rx);
            })
            .map_err(|error| io_error(&error))?;
        ready_rx.await.map_err(|_| writer_stopped())??;
        Ok(Self {
            commands: tx,
            buffer: Vec::with_capacity(FILE_CHUNK_BYTES),
        })
    }
}
fn write_commands(
    mut temporary: tempfile::NamedTempFile,
    destination: &std::path::Path,
    commands: &mut mpsc::Receiver<FileCommand>,
) {
    while let Some(command) = commands.blocking_recv() {
        match command {
            FileCommand::Write(bytes, reply) => {
                send_reply(
                    reply,
                    temporary
                        .write_all(&bytes)
                        .map_err(|error| io_error(&error)),
                );
            }
            FileCommand::Finish(reply) => {
                let result = temporary
                    .as_file()
                    .sync_all()
                    .map_err(|error| io_error(&error))
                    .and_then(|()| {
                        temporary
                            .persist(destination)
                            .map(|_| ())
                            .map_err(|error| io_error(&error.error))
                    });
                send_reply(reply, result);
                return;
            }
            FileCommand::Abort(reply) => {
                drop(temporary);
                send_reply(reply, ());
                return;
            }
        }
    }
}
#[async_trait]
impl ExportSink for FileSink {
    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            let (chunk, later) =
                rest.split_at(rest.len().min(FILE_CHUNK_BYTES - self.buffer.len()));
            self.buffer.extend_from_slice(chunk);
            rest = later;
            if self.buffer.len() == FILE_CHUNK_BYTES {
                self.flush().await?;
            }
        }
        Ok(())
    }
    async fn finish(&mut self) -> Result<()> {
        self.flush().await?;
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(FileCommand::Finish(tx))
            .await
            .map_err(|_| writer_stopped())?;
        rx.await.map_err(|_| writer_stopped())?
    }
    async fn abort(&mut self) {
        let (tx, rx) = oneshot::channel();
        if self.commands.send(FileCommand::Abort(tx)).await.is_ok() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "abort reports nothing; a gone writer thread already dropped the temporary file"
            )]
            let _ = rx.await;
        }
    }
}
pub async fn export(
    source: &mut dyn ExportSource,
    sink: &mut dyn ExportSink,
    format: ExportFormat,
    cancellation: Cancellation,
    limits: Limits,
    progress: Option<mpsc::Sender<Progress>>,
) -> Result<Progress> {
    if matches!(format, ExportFormat::Xlsx) {
        let mut workbook = crate::xlsx::XlsxSink::new(sink);
        return finish(
            source,
            &mut workbook,
            format,
            cancellation,
            limits,
            progress,
        )
        .await;
    }
    finish(source, sink, format, cancellation, limits, progress).await
}
async fn finish(
    source: &mut dyn ExportSource,
    sink: &mut dyn ExportSink,
    format: ExportFormat,
    cancellation: Cancellation,
    limits: Limits,
    progress: Option<mpsc::Sender<Progress>>,
) -> Result<Progress> {
    let work = stream(source, sink, &format, &cancellation, limits, progress);
    let result =
        tokio::select! {biased; _=cancellation.cancelled()=>Err(cancelled()), result=work=>result};
    match result {
        Ok(p) => {
            if cancellation.is_cancelled() {
                sink.abort().await;
                return Err(cancelled());
            }
            match sink.finish().await {
                Ok(()) => Ok(p),
                Err(e) => {
                    sink.abort().await;
                    Err(e)
                }
            }
        }
        Err(e) => {
            sink.abort().await;
            Err(e)
        }
    }
}
async fn stream(
    source: &mut dyn ExportSource,
    sink: &mut dyn ExportSink,
    format: &ExportFormat,
    cancel: &Cancellation,
    limits: Limits,
    progress: Option<mpsc::Sender<Progress>>,
) -> Result<Progress> {
    crate::budget::schema(format, source.columns(), limits)?;
    let columns = source.columns().to_vec();
    let mut state = Progress::default();
    let header = format::header(format, &columns)?;
    sink.write(header.as_bytes()).await?;
    state.bytes += header.len() as u64;
    while let Some(page) = source.next_page().await? {
        if page.estimated_bytes() > limits.page_bytes {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Export page exceeds memory budget",
            ));
        }
        for row in &page.rows {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            if matches!(format, ExportFormat::Xlsx) && state.rows + 2 > crate::XLSX_MAX_ROWS {
                return Err(crate::xlsx::too_many_rows());
            }
            let bytes = crate::chunked::row(
                source,
                sink,
                format,
                &columns,
                row,
                state.rows == 0,
                crate::chunked::Config {
                    limits,
                    cancel,
                    progress: state,
                    sender: progress.as_ref(),
                },
            )
            .await?;
            state.rows += 1;
            state.bytes += bytes;
        }
        if let Some(sender) = &progress {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "progress is lossy; a full or closed channel skips one update"
            )]
            let _ = sender.try_send(state);
        }
    }
    let footer = format::footer(format);
    sink.write(footer.as_bytes()).await?;
    state.bytes += footer.len() as u64;
    if let Some(sender) = &progress {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "progress is lossy; the caller gets the final state as the return value"
        )]
        let _ = sender.try_send(state);
    }
    Ok(state)
}
