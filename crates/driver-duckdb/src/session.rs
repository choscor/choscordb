use crate::error::{cancelled, closed, from_engine, stopped, timed_out};
use crate::execute::Stream;
use crate::ffi::{Answer, Database, Link, Outcome, Parameter, Prepared};
use crate::value::cell_text;
use choscordb_driver_api::{
    CallGuard, DriverError, ErrorKind, IdleTransactionState, Interrupt, Result, interruptible,
};
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError, Weak,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};

pub(crate) type StreamSlot = Arc<Mutex<Option<Stream>>>;
pub(crate) type Texts = Vec<Option<String>>;

const WAITING: u8 = 0;
const RUNNING: u8 = 1;
const DONE: u8 = 2;
const INTERRUPT_REPEAT: Duration = Duration::from_millis(5);
const TRANSACTION_ERROR: &str = "TransactionContext";

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Db {
    link: Arc<Link>,
    live: Option<StreamSlot>,
    idle: IdleTransactionState,
}

pub(crate) struct Session {
    db: Mutex<Option<Db>>,
    link: Weak<Link>,
}

pub(crate) fn single(link: &Arc<Link>, sql: &str) -> Result<Prepared> {
    let script = link.script(sql).map_err(from_engine)?;
    if script.len() != 1 {
        return Err(DriverError::new(
            ErrorKind::Internal,
            "A DuckDB catalog query must be one statement",
        ));
    }
    script.prepare(0).map_err(from_engine)
}

pub(crate) fn bind_text(statement: &mut Prepared, values: &[&str]) -> Result<()> {
    for (position, value) in (1..).zip(values) {
        statement
            .bind(position, &Parameter::Text(value))
            .map_err(from_engine)?;
    }
    Ok(())
}

pub(crate) fn texts(link: &Arc<Link>, sql: &str, values: &[&str]) -> Result<Vec<Texts>> {
    let mut statement = single(link, sql)?;
    bind_text(&mut statement, values)?;
    let mut answer = statement.execute(true).map_err(from_engine)?;
    let mut rows = Vec::new();
    while let Some(chunk) = answer.next_chunk().map_err(from_engine)? {
        for row in 0..chunk.rows() {
            rows.push(
                chunk
                    .columns()
                    .map(|(vector, column_type)| cell_text(vector.cell(&column_type.native, row)))
                    .collect::<Result<Texts>>()?,
            );
        }
    }
    Ok(rows)
}

impl Db {
    pub(crate) fn link(&self) -> &Arc<Link> {
        &self.link
    }

    pub(crate) fn run(&mut self, sql: &str) -> Result<()> {
        self.stop_stream();
        single(&self.link, sql)?
            .execute(false)
            .map(drop)
            .map_err(from_engine)
    }

    pub(crate) fn quiet_link(&self) -> Result<Arc<Link>> {
        match &self.live {
            Some(_) => Link::open(self.link.database()).map_err(from_engine),
            None => Ok(self.link.clone()),
        }
    }

    pub(crate) fn rows(&self, sql: &str, values: &[&str]) -> Result<Vec<Texts>> {
        texts(&self.quiet_link()?, sql, values)
    }

    pub(crate) fn first(&self, sql: &str, values: &[&str]) -> Result<Option<Texts>> {
        Ok(self.rows(sql, values)?.into_iter().next())
    }

    pub(crate) fn stop_stream(&mut self) {
        if let Some(slot) = self.live.take() {
            lock(&slot).take();
        }
    }

    pub(crate) fn start_stream(&mut self, stream: Stream) -> StreamSlot {
        self.stop_stream();
        let slot = Arc::new(Mutex::new(Some(stream)));
        self.live = Some(slot.clone());
        slot
    }

    pub(crate) fn finish_stream(&mut self, slot: &StreamSlot) {
        lock(slot).take();
        if self
            .live
            .as_ref()
            .is_some_and(|live| Arc::ptr_eq(live, slot))
        {
            self.live = None;
        }
    }

    pub(crate) fn in_transaction(&self) -> bool {
        self.idle.active
    }

    pub(crate) fn idle(&self) -> IdleTransactionState {
        self.idle
    }

    pub(crate) fn begin(&mut self, manual: bool) -> Result<()> {
        self.run("BEGIN TRANSACTION")?;
        self.opened(manual);
        Ok(())
    }

    pub(crate) fn opened(&mut self, manual: bool) {
        self.idle = IdleTransactionState {
            active: true,
            manual,
            write_pending: false,
            started_at: Some(Instant::now()),
        };
    }

    pub(crate) fn wrote(&mut self) {
        self.idle.write_pending |= self.idle.active;
    }

    fn aborted(&mut self) -> Result<bool> {
        match self.run("SELECT 1") {
            Ok(()) => Ok(false),
            Err(error) if error.vendor_code.as_deref() == Some(TRANSACTION_ERROR) => Ok(true),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn end(&mut self, commit: bool) -> Result<()> {
        self.stop_stream();
        if !self.idle.active {
            return Ok(());
        }
        let lost = commit && self.aborted()?;
        let ended = self.run(if commit && !lost {
            "COMMIT"
        } else {
            "ROLLBACK"
        });
        if ended.is_err() {
            match self.run("ROLLBACK") {
                Err(error) if error.vendor_code.as_deref() != Some(TRANSACTION_ERROR) => {
                    return Err(error);
                }
                _ => {}
            }
        }
        self.idle = IdleTransactionState::default();
        if lost {
            return Err(DriverError::new(
                ErrorKind::Query,
                "DuckDB cancelled this transaction after an earlier error. ChoscorDB rolled it back, and none of its changes were saved.",
            )
            .with_code(TRANSACTION_ERROR));
        }
        ended
    }

    pub(crate) fn execute(&mut self, statement: Prepared, streaming: bool) -> Result<Answer> {
        self.stop_stream();
        statement.execute(streaming).map_err(from_engine)
    }

    pub(crate) fn changed(&mut self, statement: Prepared) -> Result<u64> {
        match self.execute(statement, false)?.outcome() {
            Outcome::ChangedRows(rows) => Ok(rows),
            Outcome::Nothing | Outcome::Rows => Err(DriverError::new(
                ErrorKind::Internal,
                "DuckDB did not report the number of changed rows",
            )),
        }
    }
}

impl Session {
    pub(crate) fn open(database: &Arc<Database>) -> Result<Arc<Self>> {
        let link = Link::open(database).map_err(from_engine)?;
        Ok(Arc::new(Self {
            link: Arc::downgrade(&link),
            db: Mutex::new(Some(Db {
                link,
                live: None,
                idle: IdleTransactionState::default(),
            })),
        }))
    }

    pub(crate) fn now<T>(&self, job: impl FnOnce(&mut Db) -> Result<T>) -> Result<T> {
        job(lock(&self.db).as_mut().ok_or_else(closed)?)
    }

    pub(crate) async fn call<T: Send + 'static>(
        self: &Arc<Self>,
        guard: CallGuard<'_>,
        job: impl FnOnce(&mut Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (worker, link) = (self.clone(), self.link.clone());
        let phase = Arc::new(AtomicU8::new(WAITING));
        let watched = phase.clone();
        let (outcome, interrupt) = interruptible(
            guard,
            stopped,
            move || {
                let mut db = lock(&worker.db);
                let Some(db) = db.as_mut() else {
                    return Err(closed());
                };
                if phase
                    .compare_exchange(WAITING, RUNNING, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    return Err(cancelled());
                }
                let result = job(db);
                phase.store(DONE, Ordering::Release);
                result
            },
            move || {
                if watched
                    .compare_exchange(WAITING, DONE, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    return Ok(());
                }
                while watched.load(Ordering::Acquire) == RUNNING {
                    let Some(link) = link.upgrade() else {
                        return Ok(());
                    };
                    link.interrupt();
                    std::thread::sleep(INTERRUPT_REPEAT);
                }
                Ok(())
            },
        )
        .await?;
        match outcome {
            Err(error)
                if error.kind == ErrorKind::Cancelled && interrupt == Some(Interrupt::Timeout) =>
            {
                Err(timed_out())
            }
            outcome => outcome,
        }
    }

    pub(crate) async fn close(self: &Arc<Self>) -> Result<()> {
        if let Some(link) = self.link.upgrade() {
            link.interrupt();
        }
        let session = self.clone();
        tokio::task::spawn_blocking(move || session.release())
            .await
            .map_err(|_| stopped())?
    }

    pub(crate) fn release(&self) -> Result<()> {
        let Some(mut db) = lock(&self.db).take() else {
            return Ok(());
        };
        db.end(false)
    }
}
