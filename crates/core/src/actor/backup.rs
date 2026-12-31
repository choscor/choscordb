use super::*;
use crate::backup::ScriptProduct;
use crate::backup_machine::{BackupEvent, BackupJob, BackupPhase, step};
use crate::operation::{Stops, session_lost};
use crate::profiles::ProfileBackup;
use crate::{
    BACKUP_OUTPUT_TRUNCATED, BackupDirection, BackupFamily, BackupPlan, BackupRequest,
    BackupTarget, ExportId, MAX_BACKUP_LINE_BYTES, MAX_BACKUP_OUTPUT_LINES, ToolCommand,
    ToolLocations, backup_next_step, backup_output_line, kept_copy, plan_backup,
};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncReadExt};

pub(super) struct Output<'a> {
    events: &'a EventSink,
    run: ExportId,
    lines: usize,
}

impl Output<'_> {
    pub(super) async fn line(&mut self, line: String) {
        let line = match self.lines {
            count if count < MAX_BACKUP_OUTPUT_LINES => line,
            MAX_BACKUP_OUTPUT_LINES => BACKUP_OUTPUT_TRUNCATED.to_owned(),
            _ => return,
        };
        self.lines += 1;
        send(
            self.events,
            Event::BackupOutput {
                run: self.run,
                line,
            },
        )
        .await
    }
}

#[derive(Default)]
struct Lines {
    partial: Vec<u8>,
}

impl Lines {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for part in chunk.split_inclusive(|byte| *byte == b'\n') {
            let room = (MAX_BACKUP_LINE_BYTES + 2).saturating_sub(self.partial.len());
            self.partial
                .extend_from_slice(&part[..part.len().min(room)]);
            if part.ends_with(b"\n") {
                lines.push(backup_output_line(&self.partial));
                self.partial.clear();
            }
        }
        lines
    }
    fn finish(&mut self) -> Option<String> {
        (!self.partial.is_empty()).then(|| backup_output_line(&std::mem::take(&mut self.partial)))
    }
}

struct Stream<R> {
    reader: Option<R>,
    lines: Lines,
    buffer: Box<[u8; 8192]>,
}

impl<R: AsyncRead + Unpin> Stream<R> {
    fn new(reader: Option<R>) -> Self {
        Self {
            reader,
            lines: Lines::default(),
            buffer: Box::new([0; 8192]),
        }
    }
    async fn read(&mut self) -> std::io::Result<Vec<String>> {
        let Some(reader) = self.reader.as_mut() else {
            return Ok(Vec::new());
        };
        let read = reader.read(&mut self.buffer[..]).await?;
        if read == 0 {
            self.reader = None;
            return Ok(self.lines.finish().into_iter().collect());
        }
        Ok(self.lines.push(&self.buffer[..read]))
    }
}

fn stopped(kind: ErrorKind, direction: BackupDirection) -> DriverError {
    DriverError::new(
        kind,
        match direction {
            BackupDirection::Backup => "The backup was cancelled.",
            BackupDirection::Restore => "The restore was cancelled.",
        },
    )
}

fn tool_error(name: &str, state: &str, error: std::io::Error) -> DriverError {
    DriverError::new(
        ErrorKind::Io,
        format!(
            "{name} {state}: {}",
            choscordb_driver_api::disk_failure(&error)
        ),
    )
}

fn tool_folders(target: &BackupTarget) -> Vec<PathBuf> {
    let path = std::env::var_os("PATH");
    target.family().map_or_else(Vec::new, |family| {
        ToolLocations::for_system().folders(family, path.as_deref())
    })
}

fn start_tool(command: &ToolCommand) -> Result<tokio::process::Child> {
    let stdin = match &command.stdin {
        Some(path) => Stdio::from(std::fs::File::open(path).map_err(|error| {
            DriverError::new(
                ErrorKind::Io,
                format!(
                    "{} cannot be read: {}",
                    path.display(),
                    choscordb_driver_api::disk_failure(&error)
                ),
            )
        })?),
        None => Stdio::null(),
    };
    let mut process = tokio::process::Command::new(&command.program);
    process
        .args(&command.args)
        .envs(
            command
                .env
                .iter()
                .map(|(key, value)| (*key, value.as_str())),
        )
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match &command.password {
        Some(secret) => process.env(command.password_env, secret.expose()),
        None => process.env_remove(command.password_env),
    };
    choscordb_driver_api::spawn_without_window(&mut process)
        .map_err(|error| tool_error(&command.name(), "cannot start", error))
}

async fn kill_tool(
    child: &mut tokio::process::Child,
    name: &str,
    kind: ErrorKind,
    direction: BackupDirection,
) -> DriverError {
    match child.kill().await {
        Ok(()) => stopped(kind, direction),
        Err(error) => tool_error(name, "cannot stop", error),
    }
}

async fn run_tool(
    command: ToolCommand,
    direction: BackupDirection,
    output: &mut Output<'_>,
    stops: &Stops,
) -> Result<()> {
    let name = command.name();
    output.line(command.preview()).await;
    let mut child = start_tool(&command)?;
    let mut stdout = Stream::new(child.stdout.take());
    let mut stderr = Stream::new(child.stderr.take());
    let mut errors = 0_u64;
    let mut cause: Option<String> = None;
    let closed = stops.closed();
    tokio::pin!(closed);
    let read_error = |error| tool_error(&name, "output", error);
    let status = loop {
        let lines = tokio::select! {
            biased;
            _ = stops.cancellation.cancelled() => {
                return Err(kill_tool(&mut child, &name, ErrorKind::Cancelled, direction).await);
            }
            _ = &mut closed => {
                return Err(kill_tool(&mut child, &name, ErrorKind::Disconnected, direction).await);
            }
            lines = stdout.read(), if stdout.reader.is_some() => lines.map_err(read_error)?,
            lines = stderr.read(), if stderr.reader.is_some() => lines.map_err(read_error)?,
            status = child.wait(), if stdout.reader.is_none() && stderr.reader.is_none() => {
                break status.map_err(|error| tool_error(&name, "did not report its result", error))?;
            }
        };
        for line in lines {
            errors += u64::from(command.reports_error(&line));
            cause = match (cause, command.failure_detail(&line)) {
                (Some(cause), Some(detail)) => Some(format!("{cause} ({detail})")),
                (None, _) => command.failure_cause(&line).map(str::to_owned),
                (cause, None) => cause,
            };
            output.line(line).await;
        }
    };
    tool_outcome(&name, status.code(), errors, cause.as_deref())
}

fn tool_outcome(name: &str, code: Option<i32>, errors: u64, cause: Option<&str>) -> Result<()> {
    let message = match code {
        Some(0) if errors == 0 => return Ok(()),
        Some(0) => {
            format!("{name} continued after errors ({errors}). The output shows each error.")
        }
        Some(code) => match cause {
            Some(cause) => format!(
                "{name} stopped with exit code {code}: {}.",
                cause.trim_end_matches('.')
            ),
            None => format!("{name} stopped with exit code {code}. The output shows the cause."),
        },
        None => format!("{name} stopped before it completed."),
    };
    Err(DriverError::new(ErrorKind::Query, message))
}

type Source<'a> = (&'a BackupTarget, Option<&'a ProfileBackup>);

struct Work<'a, 'b> {
    connection: &'a mut dyn Connection,
    target: &'a BackupTarget,
    family: BackupFamily,
    output: &'a mut Output<'b>,
    stops: &'a Stops,
    restored: Option<BackupEvent>,
    left_out: Vec<String>,
}

fn io_error(error: std::io::Error) -> DriverError {
    DriverError::new(ErrorKind::Io, choscordb_driver_api::disk_failure(&error))
}

fn publish(family: BackupFamily, staged: &Path, file: &Path) -> Result<()> {
    crate::backup::check_written_backup(family, staged)
        .map_err(|message| DriverError::new(ErrorKind::Query, message))?;
    std::fs::OpenOptions::new()
        .append(true)
        .open(staged)
        .and_then(|written| written.sync_all())
        .map_err(io_error)?;
    if !family.is_file() {
        std::fs::rename(staged, file).map_err(io_error)
    } else {
        tempfile::TempPath::try_from_path(staged)
            .and_then(|path| path.persist_noclobber(file).map_err(|error| error.error))
            .map_err(io_error)
    }
}

impl Work<'_, '_> {
    async fn run_plan(&mut self, request: &BackupRequest) -> Result<()> {
        let direction = request.direction;
        match plan_backup(self.target, request, &tool_folders(self.target))? {
            BackupPlan::SqliteVacuum { sql } => {
                self.output.line(sql.clone()).await;
                super::sql_file::execute(self.connection, &sql, self.stops)
                    .await
                    .map_err(|error| stopped_error(error, direction))
            }
            BackupPlan::DriverCopy { file } => {
                let line = format!("Copying the database to {}", file.display());
                self.output.line(line).await;
                let handle = self.connection.cancellation_handle();
                let copy = self.connection.copy_database(&file);
                let result = self.stops.interruptible(handle, copy).await;
                result.map_err(|error| stopped_error(error, direction))
            }
            BackupPlan::DriverRestore { file } => {
                let line = format!("Restoring the database from {}", file.display());
                self.output.line(line).await;
                let handle = self.connection.cancellation_handle();
                let restore = self.connection.restore_database(&file);
                let result = self.stops.interruptible(handle, restore).await;
                result.map_err(|error| stopped_error(error, direction))
            }
            BackupPlan::Tool(command) => {
                run_tool(command, direction, self.output, self.stops).await
            }
            BackupPlan::Script(backup) => self
                .write_script(&backup)
                .await
                .map_err(|error| stopped_error(error, direction)),
            BackupPlan::ScriptRestore(restore) => self.restore_script(&restore).await,
        }
    }

    fn product(&self) -> Result<ScriptProduct> {
        self.family.script_product().ok_or_else(|| {
            DriverError::new(
                ErrorKind::Internal,
                "This database has no backup of this kind.",
            )
        })
    }

    async fn write_script(&mut self, backup: &ScriptBackup) -> Result<()> {
        let product = self.product()?;
        self.output
            .line("Reading the structure of the database".to_owned())
            .await;
        let saved = script_backup::write(self.connection, product, backup, self.stops).await?;
        for (table, rows) in saved.tables {
            self.output
                .line(format!("{table}: {}", counted(rows as usize, "row")))
                .await;
        }
        for part in &saved.left_out {
            self.output.line(format!("Left out: {part}")).await;
        }
        self.left_out = saved.left_out;
        Ok(())
    }

    async fn restore_script(&mut self, request: &ScriptRestore) -> Result<()> {
        let line = format!("Checking {}", request.file.display());
        self.output.line(line).await;
        let product = self.product()?;
        let restored = script_restore::run(script_restore::Restore {
            connection: &mut *self.connection,
            product,
            origin: script_restore::Origin::File(request),
            stops: self.stops,
            report: self.output,
        })
        .await;
        self.restored = Some(restored.event);
        restored.outcome
    }

    async fn write(&mut self, saved: &mut BackupRequest) -> Result<tempfile::TempDir> {
        let folder = saved.file.parent().unwrap_or(Path::new("."));
        let staging = tempfile::Builder::new()
            .prefix(".choscordb-backup-")
            .tempdir_in(folder)
            .map_err(|error| {
                DriverError::new(
                    ErrorKind::Io,
                    format!(
                        "Could not write to {}: {}",
                        folder.display(),
                        choscordb_driver_api::disk_failure(&error)
                    ),
                )
            })?;
        saved.stage_in(staging.path());
        self.run_plan(saved).await?;
        Ok(staging)
    }

    async fn publish(
        &mut self,
        saved: &BackupRequest,
        staging: Option<tempfile::TempDir>,
    ) -> Result<()> {
        self.stops.check("The backup was cancelled.")?;
        let family = self.family;
        let (staged, file) = (saved.output().to_path_buf(), saved.file.clone());
        tokio::task::spawn_blocking(move || {
            let published = publish(family, &staged, &file);
            drop(staging);
            published
        })
        .await
        .map_err(|_| DriverError::new(ErrorKind::Internal, "The backup file writer stopped"))??;
        let line = format!("Saved the backup as {}", saved.file.display());
        self.output.line(line).await;
        Ok(())
    }

    async fn perform(&mut self, request: &BackupRequest) -> Result<Option<PathBuf>> {
        let copy = request.copy_before_restore(self.family);
        let kept = copy.as_ref().map(|copy| copy.file.clone());
        let mut saved = copy.unwrap_or_else(|| request.clone());
        let mut staging = None;
        let job = request.job(self.family);
        let mut phase = next_phase(job, BackupPhase::Ready, BackupEvent::Start)?;
        while !phase.ended() {
            let outcome = match phase {
                BackupPhase::Writing => {
                    let written = self.write(&mut saved).await;
                    written.map(|folder| staging = Some(folder))
                }
                BackupPhase::Publishing => self.publish(&saved, staging.take()).await,
                _ => self.run_plan(request).await,
            };
            let event = match &outcome {
                Ok(()) => BackupEvent::Done,
                Err(error) => self.restored.unwrap_or_else(|| event_of(error)),
            };
            let next = next_phase(job, phase, event)?;
            if let Err(error) = outcome {
                let note = next.failure_note(request.direction);
                let unused = phase == BackupPhase::Restoring && next == BackupPhase::Unchanged;
                let kept = kept.filter(|copy| !unused || !removed(copy));
                return Err(with_note(
                    error,
                    &explained(phase, note, request, kept.as_deref()),
                ));
            }
            phase = next;
        }
        Ok(kept)
    }
}

fn removed(copy: &Path) -> bool {
    std::fs::remove_file(copy).is_ok() || !copy.exists()
}

fn next_phase(job: BackupJob, phase: BackupPhase, event: BackupEvent) -> Result<BackupPhase> {
    step(job, phase, event).ok_or_else(|| {
        DriverError::new(
            ErrorKind::Internal,
            format!("The backup cannot do {event:?} in {phase:?}"),
        )
    })
}

fn event_of(error: &DriverError) -> BackupEvent {
    match error.kind {
        _ if session_lost(error) => BackupEvent::Lost,
        ErrorKind::Cancelled => BackupEvent::Stopped,
        _ => BackupEvent::Refused,
    }
}

fn explained(
    phase: BackupPhase,
    note: &str,
    request: &BackupRequest,
    kept: Option<&Path>,
) -> String {
    match (request.direction, phase, kept) {
        (BackupDirection::Restore, BackupPhase::Writing | BackupPhase::Publishing, _) => {
            format!(
                "The backup before the restore did not complete, so the restore did not start. {note}"
            )
        }
        (BackupDirection::Restore, _, Some(file)) => {
            format!("{note} {}", kept_copy(file))
        }
        _ => note.to_owned(),
    }
}

fn with_note(error: DriverError, note: &str) -> DriverError {
    DriverError {
        message: choscordb_driver_api::message_with_note(&error.message, note),
        ..error
    }
}

fn stopped_error(error: DriverError, direction: BackupDirection) -> DriverError {
    match error.kind {
        ErrorKind::Cancelled => stopped(ErrorKind::Cancelled, direction),
        _ => error,
    }
}

async fn run_request(
    connection: &mut dyn Connection,
    (session, profile): Source<'_>,
    request: BackupRequest,
    output: &mut Output<'_>,
    stops: &Stops,
) -> Result<(Option<PathBuf>, Vec<String>)> {
    let resolved;
    let target = match profile {
        Some(profile) => {
            if profile.read_only && request.direction == BackupDirection::Restore {
                return Err(DriverError::new(
                    ErrorKind::Unsupported,
                    "This connection is read-only. A restore can change data.",
                ));
            }
            resolved = profile.target()?;
            &resolved
        }
        None => session,
    };
    let Some(family) = target.family() else {
        return plan_backup(target, &request, &[]).map(|_| (None, Vec::new()));
    };
    plan_backup(target, &request, &tool_folders(target)).map_err(|error| {
        match request.direction {
            BackupDirection::Backup => with_note(
                error,
                BackupPhase::Unchanged.failure_note(request.direction),
            ),
            BackupDirection::Restore => error,
        }
    })?;
    let mut work = Work {
        connection,
        target,
        family,
        output,
        stops,
        restored: None,
        left_out: Vec::new(),
    };
    let kept = work.perform(&request).await?;
    Ok((kept, work.left_out))
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    source: Source<'_>,
    run: ExportId,
    request: BackupRequest,
    stops: &Stops,
    events: &EventSink,
) -> bool {
    let mut output = Output {
        events,
        run,
        lines: 0,
    };
    let saved = (request.direction == BackupDirection::Backup).then(|| request.file.clone());
    let outcome = run_request(connection, source, request, &mut output, stops).await;
    let lost = outcome.as_ref().is_err_and(session_lost);
    send(
        events,
        match outcome {
            Ok((kept, left_out)) => Event::BackupFinished {
                run,
                saved,
                kept,
                left_out,
            },
            Err(error) => {
                let error = match backup_next_step(&error.message) {
                    Some(step) => with_note(error, step),
                    None => error,
                };
                Event::BackupFailed { run, error }
            }
        },
    )
    .await;
    lost
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_export::Cancellation;

    async fn run_script(
        script: &str,
        password: Option<&str>,
        cancellation: &Cancellation,
    ) -> (Result<()>, Vec<String>) {
        let (sender, mut receiver) =
            crate::event_channel::event_channel(MAX_BACKUP_OUTPUT_LINES * 2);
        let (_closed, shutdown) = watch::channel(false);
        let events = EventSink::new(sender, shutdown.clone());
        let run = ExportId {
            slot: 1,
            generation: 1,
        };
        let mut output = Output {
            events: &events,
            run,
            lines: 0,
        };
        let command = ToolCommand {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            env: vec![("BACKUP_MODE", "plain".into())],
            password_env: "BACKUP_SECRET",
            password: password.map(Secret::new),
            stdin: None,
            error_prefix: Some("ERROR "),
        };
        let outcome = run_tool(
            command,
            BackupDirection::Backup,
            &mut output,
            &Stops {
                cancellation: cancellation.clone(),
                shutdown,
                grace: Duration::from_secs(2),
            },
        )
        .await;
        drop(events);
        let mut lines = Vec::new();
        while let Some(Event::BackupOutput { line, .. }) = receiver.recv().await {
            lines.push(line);
        }
        (outcome, lines)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_streams_its_output_and_fails_loudly() {
        let script = r#"echo "mode $BACKUP_MODE secret $BACKUP_SECRET"; echo warning >&2; exit 3"#;
        let (outcome, lines) = run_script(script, Some("s3cret"), &Cancellation::default()).await;
        assert_eq!(
            outcome.unwrap_err().message,
            "sh stopped with exit code 3. The output shows the cause."
        );
        assert!(
            lines[0].starts_with("$ BACKUP_SECRET=<hidden> /bin/sh -c "),
            "{lines:?}"
        );
        assert!(!lines[0].contains("s3cret"), "{lines:?}");
        let mut rest = lines[1..].to_vec();
        rest.sort();
        assert_eq!(rest, ["mode plain secret s3cret", "warning"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_tool_names_its_cause() {
        let script = "echo 'sh: error: aborting' >&2; echo 'sh: detail: server version: 17' >&2; echo 'sh: error: later' >&2; exit 1";
        let (outcome, _) = run_script(script, None, &Cancellation::default()).await;
        assert_eq!(
            outcome.unwrap_err().message,
            "sh stopped with exit code 1: aborting (server version: 17)."
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_that_continues_after_errors_does_not_succeed() {
        let script = "echo 'ERROR 1146 (42S02) at line 1: no table' >&2; exit 0";
        let (outcome, _) = run_script(script, None, &Cancellation::default()).await;
        assert_eq!(
            outcome.unwrap_err().message,
            "sh continued after errors (1). The output shows each error."
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cancel_stops_a_running_tool() {
        let cancellation = Cancellation::default();
        let stopper = cancellation.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stopper.cancel();
        });
        let started = std::time::Instant::now();
        let (outcome, lines) =
            run_script("echo started; sleep 30; echo late", None, &cancellation).await;
        assert!(started.elapsed() < Duration::from_secs(10));
        let error = outcome.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert_eq!(error.message, "The backup was cancelled.");
        assert_eq!(lines[1..], ["started"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn output_stops_after_the_line_limit() {
        let script = format!("seq 1 {}", MAX_BACKUP_OUTPUT_LINES + 50);
        let (outcome, lines) = run_script(&script, None, &Cancellation::default()).await;
        outcome.unwrap();
        assert_eq!(lines.len(), MAX_BACKUP_OUTPUT_LINES + 1);
        assert_eq!(
            lines.last().map(String::as_str),
            Some(BACKUP_OUTPUT_TRUNCATED)
        );
    }

    #[test]
    fn lines_join_chunks_and_cap_long_lines() {
        let mut lines = Lines::default();
        assert!(lines.push(b"pg_dump: reading").is_empty());
        assert_eq!(
            lines.push(b" schemas\r\nnext\nlast"),
            ["pg_dump: reading schemas", "next"]
        );
        assert_eq!(lines.finish().as_deref(), Some("last"));
        assert_eq!(lines.finish(), None);
        let long = vec![b'x'; MAX_BACKUP_LINE_BYTES * 3];
        assert!(lines.push(&long).is_empty());
        let shown = lines.push(b"\n");
        assert_eq!(shown[0].len(), MAX_BACKUP_LINE_BYTES);
    }
}
