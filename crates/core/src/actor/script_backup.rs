use super::insert_batch::Batch;
use super::migration_session::{cell_text, check_no_transaction, first_row};
use super::migration_source::{Reader, read_transaction, with_place};
use super::*;
use crate::backup::ScriptProduct;
use crate::backup_archive::{ArchiveHead, ArchiveWriter, Archived, ArchivedObject};
use crate::migration::SourceMessage;
use crate::migration::literal::{RowLiterals, WrittenColumn, add_literal};
use crate::migration::plan::{Product, same_column, select_backup_rows};
use crate::operation::Stops;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc::Receiver;

const WAITING_PAGES: usize = 4;
const SNAPSHOT_STATE: &str = "SELECT CONVERT(int, d.snapshot_isolation_state), (SELECT CONVERT(int, s.transaction_isolation_level) FROM sys.dm_exec_sessions s WHERE s.session_id = @@SPID) FROM sys.databases d WHERE d.database_id = DB_ID()";
const ISOLATION_LEVELS: [(&str, &str); 5] = [
    ("1", "READ UNCOMMITTED"),
    ("2", "READ COMMITTED"),
    ("3", "REPEATABLE READ"),
    ("4", "SERIALIZABLE"),
    ("5", "SNAPSHOT"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptBackup {
    pub file: PathBuf,
    pub leave_out: bool,
    pub same_moment: bool,
}

fn refused(message: impl Into<String>) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

pub(super) fn written(message: String) -> DriverError {
    DriverError::new(ErrorKind::Io, message)
}

fn check_left_out(script: &BackupScript, allowed: bool) -> Result<()> {
    if allowed || script.left_out.is_empty() {
        return Ok(());
    }
    Err(refused(format!(
        "ChoscorDB cannot back up these parts of {}: {}. To back up the rest, turn on \"Leave out the parts that ChoscorDB cannot back up\".",
        script.scope,
        script.left_out.join("; ")
    )))
}

pub(super) fn head(product: &str, script: &BackupScript) -> ArchiveHead {
    let mut head = ArchiveHead::new(product, script.scope.clone(), script.names_scope);
    head.objects = script
        .objects
        .iter()
        .map(|object| ArchivedObject {
            label: object.label.clone(),
            taken: object.taken.clone(),
            create: object.create.clone(),
            drop: object.drop.clone(),
            has_rows: object.rows.is_some(),
            count: object.rows.as_ref().and_then(|rows| rows.count.clone()),
            after_rows: object.after_rows,
            belongs_to_table: object.belongs_to_table,
        })
        .collect();
    head
}

struct ArchivedTable {
    label: String,
    columns: Vec<(WrittenColumn, Option<(String, String)>)>,
    insert: String,
    batch: BackupInsert,
}

impl ArchivedTable {
    fn new(driver: GridEditDriver, label: &str, rows: &BackupRows) -> Self {
        let columns = rows.columns.iter();
        Self {
            label: label.to_owned(),
            columns: columns
                .map(|column| (same_column(driver, column), column.write.clone()))
                .collect(),
            insert: rows.insert.clone(),
            batch: rows.batch,
        }
    }

    fn add(&self, batch: &mut Batch, row: &Row, driver: GridEditDriver) -> Archived<()> {
        let mut literals = RowLiterals {
            earlier_blobs: batch.blobs,
            ..Default::default()
        };
        if row.len() != self.columns.len() {
            return Err(format!("{} sent an incomplete row.", self.label));
        }
        for (value, (column, around)) in row.iter().zip(&self.columns) {
            add_literal(&mut literals, value, column, driver)
                .map_err(|reason| format!("{}.{}: {reason}", self.label, column.name))?;
            let written = literals.values.last_mut().filter(|_| *value != Value::Null);
            if let Some((text, (before, after))) = written.zip(around.as_ref()) {
                *text = format!("{before}{text}{after}");
            }
        }
        batch.add(literals, &self.insert, driver);
        Ok(())
    }

    fn statement(&self, batch: &Batch, driver: GridEditDriver) -> String {
        let sql = batch.statement(driver);
        match self.batch {
            BackupInsert::Direct => sql,
            BackupInsert::OwnBatch { before, after } => {
                format!("{before}{}{after}", sql.replace('\'', "''"))
            }
        }
    }
}

struct FileWriter {
    archive: ArchiveWriter,
    messages: Receiver<Result<SourceMessage>>,
    driver: GridEditDriver,
}

impl FileWriter {
    fn flush(&mut self, table: &ArchivedTable, batch: &mut Batch) -> Archived<()> {
        let batch = std::mem::take(batch);
        if batch.rows == 0 {
            return Ok(());
        }
        let sql = table.statement(&batch, self.driver);
        self.archive.rows(sql, batch.rows as u64)
    }

    fn table(&mut self, table: &ArchivedTable) -> Archived<bool> {
        let mut batch = Batch::default();
        loop {
            match self.messages.blocking_recv() {
                Some(Ok(SourceMessage::Rows(rows))) => {
                    for row in rows {
                        table.add(&mut batch, &row, self.driver)?;
                        if batch.full(self.driver) {
                            self.flush(table, &mut batch)?;
                        }
                    }
                }
                Some(Ok(SourceMessage::TableEnd(count))) => {
                    self.flush(table, &mut batch)?;
                    self.archive.end_table(count)?;
                    return Ok(true);
                }
                _ => return Ok(false),
            }
        }
    }

    fn write(mut self, tables: &[ArchivedTable]) -> Archived<bool> {
        for table in tables {
            if !self.table(table)? {
                return Ok(false);
            }
        }
        if !matches!(self.messages.blocking_recv(), Some(Ok(SourceMessage::End))) {
            return Ok(false);
        }
        self.archive.finish().map(|()| true)
    }
}

struct Source<'a> {
    connection: &'a mut dyn Connection,
    product: Product,
    script: &'a BackupScript,
    stops: &'a Stops,
    isolation: Option<&'static str>,
}

impl Source<'_> {
    fn tables(&self) -> impl Iterator<Item = (&str, &BackupRows)> {
        let objects = self.script.objects.iter();
        objects.filter_map(|object| Some((object.label.as_str(), object.rows.as_ref()?)))
    }

    async fn execute(&mut self, sql: &str) -> Result<()> {
        super::sql_file::execute(self.connection, sql, self.stops).await
    }

    async fn begin(&mut self, same_moment: bool) -> Result<bool> {
        if let Some(begin) = read_transaction(self.product.driver) {
            self.execute(begin).await?;
            return Ok(true);
        }
        if self.product.driver != GridEditDriver::SqlServer || !same_moment {
            return Ok(false);
        }
        let row = first_row(self.connection, SNAPSHOT_STATE, self.stops).await?;
        let snapshot = cell_text(row.first())? == "1";
        if snapshot {
            let current = cell_text(row.get(1))?;
            let mut levels = ISOLATION_LEVELS.iter();
            self.isolation = levels
                .find(|(code, _)| *code == current)
                .map(|(_, level)| *level);
            self.execute("SET TRANSACTION ISOLATION LEVEL SNAPSHOT")
                .await?;
        }
        self.execute("BEGIN TRANSACTION").await?;
        if !snapshot {
            let locks: Vec<String> = self
                .tables()
                .map(|(_, rows)| {
                    format!(
                        "SELECT TOP (1) 1 FROM {} WITH (TABLOCK, HOLDLOCK)",
                        rows.source
                    )
                })
                .collect();
            for lock in locks {
                self.execute(&lock).await?;
            }
        }
        Ok(true)
    }

    async fn end(&mut self, began: bool) -> Result<()> {
        if began {
            self.stops.until_closed(self.connection.rollback()).await?;
        }
        if let Some(level) = self.isolation.take() {
            let sql = format!("SET TRANSACTION ISOLATION LEVEL {level}");
            self.stops
                .until_closed(execute_ddl(self.connection, &sql))
                .await?;
        }
        Ok(())
    }

    async fn read(&mut self, sender: &super::migration_source::SourceSender) -> Result<Vec<u64>> {
        let queries = self
            .tables()
            .map(|(label, rows)| {
                Ok((
                    label.to_owned(),
                    select_backup_rows(self.product.driver, rows)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut reader = Reader {
            connection: &mut *self.connection,
            stops: self.stops,
            sender,
        };
        let mut counts = Vec::with_capacity(queries.len());
        for (label, query) in queries {
            let count = reader.rows(&query).await;
            counts.push(count.map_err(|error| with_place(error, &label))?);
        }
        reader.send(SourceMessage::End).await?;
        Ok(counts)
    }
}

pub(super) struct Saved {
    pub(super) tables: Vec<(String, u64)>,
    pub(super) left_out: Vec<String>,
}

async fn write_file(source: &mut Source<'_>, file: &Path) -> Result<Vec<u64>> {
    let driver = source.product.driver;
    let (sender, messages) = mpsc::channel(WAITING_PAGES);
    let head = head(source.product.id, source.script);
    let tables: Vec<ArchivedTable> = source
        .tables()
        .map(|(label, rows)| ArchivedTable::new(driver, label, rows))
        .collect();
    let file = file.to_owned();
    let writer = tokio::task::spawn_blocking(move || {
        let writer = FileWriter {
            archive: ArchiveWriter::create(&file, &head)?,
            messages,
            driver,
        };
        writer.write(&tables)
    });
    let read = source.read(&sender).await;
    drop(sender);
    let whole = writer
        .await
        .map_err(|_| DriverError::new(ErrorKind::Internal, "The backup file writer stopped."))?
        .map_err(written)?;
    let counts = read?;
    if whole {
        Ok(counts)
    } else {
        Err(written("The backup file is incomplete.".to_owned()))
    }
}

pub(super) async fn write(
    connection: &mut dyn Connection,
    product: ScriptProduct,
    backup: &ScriptBackup,
    stops: &Stops,
) -> Result<Saved> {
    check_no_transaction(connection, ("connection", "back it up"), stops).await?;
    let handle = connection.cancellation_handle();
    let script = stops
        .interruptible(handle, connection.backup_script())
        .await?;
    check_left_out(&script, backup.leave_out)?;
    let Some(driver) = product.sql else {
        return store_backup::write_file(connection, product.id, script, &backup.file, stops).await;
    };
    let product = Product {
        id: product.id,
        driver,
    };
    let mut source = Source {
        connection,
        product,
        script: &script,
        stops,
        isolation: None,
    };
    let began = source.begin(backup.same_moment).await;
    let outcome = match &began {
        Ok(_) => write_file(&mut source, &backup.file).await,
        Err(error) => Err(error.clone()),
    };
    let open = began.unwrap_or(product.driver == GridEditDriver::SqlServer);
    let ended = source.end(open).await;
    let counts = outcome?;
    ended?;
    let labels = source.tables().map(|(label, _)| label.to_owned());
    Ok(Saved {
        tables: labels.zip(counts).collect(),
        left_out: script.left_out,
    })
}
