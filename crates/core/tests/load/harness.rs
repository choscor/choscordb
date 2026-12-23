use cap::Cap;
use choscordb_core::*;
use choscordb_driver_api::*;
use choscordb_driver_postgres::PostgresDriver;
use choscordb_driver_sqlite::SqliteDriver;
use peak_alloc::PeakAlloc;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::{Duration, Instant},
};

#[global_allocator]
static HEAP: Cap<PeakAlloc> = Cap::new(PeakAlloc, usize::MAX);

static SERIAL: Mutex<()> = Mutex::new(());

pub const MIB: usize = 1024 * 1024;
const STUCK: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Light,
    Full,
    Release,
}

impl Level {
    pub fn current() -> Self {
        match std::env::var("CHOSCORDB_LOAD_LEVEL").as_deref() {
            Err(_) | Ok("light") => Self::Light,
            Ok("full") => Self::Full,
            Ok("release") => Self::Release,
            Ok(other) => panic!("unknown load level {other:?}"),
        }
    }
    pub fn pick(self, light: usize, full: usize, release: usize) -> usize {
        match self {
            Self::Light => light,
            Self::Full => full,
            Self::Release => release,
        }
    }
}

pub struct Measure {
    name: &'static str,
    live: usize,
    allocated: usize,
    started: Instant,
    _serial: MutexGuard<'static, ()>,
}

#[derive(Clone, Copy, Debug)]
pub struct Usage {
    pub peak: usize,
    pub allocated: usize,
}

impl Measure {
    pub fn start(name: &'static str) -> Self {
        let serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        PeakAlloc.reset_peak_usage();
        Self {
            name,
            live: live_heap(),
            allocated: HEAP.total_allocated(),
            started: Instant::now(),
            _serial: serial,
        }
    }
    pub fn usage(&self) -> Usage {
        Usage {
            peak: PeakAlloc.peak_usage().saturating_sub(self.live),
            allocated: HEAP.total_allocated() - self.allocated,
        }
    }
    pub fn finish(self, work: usize) -> Usage {
        let usage = self.usage();
        let report = serde_json::json!({
            "scenario": self.name,
            "work": work,
            "peak_heap_bytes": usage.peak,
            "allocated_bytes": usage.allocated,
            "elapsed_ms": self.started.elapsed().as_millis() as u64,
        });
        println!("{report}");
        if let Some(path) = std::env::var_os("CHOSCORDB_LOAD_REPORT") {
            std::fs::write(path, report.to_string()).unwrap();
        }
        usage
    }
}

pub fn live_heap() -> usize {
    PeakAlloc.current_usage()
}

#[track_caller]
pub fn assert_peak(usage: Usage, budget: usize) {
    assert!(
        usage.peak <= budget,
        "peak heap {} bytes is above the budget of {budget} bytes",
        usage.peak
    );
}

#[track_caller]
pub fn assert_allocated_per_unit(usage: Usage, work: usize, budget: usize) {
    let each = usage.allocated / work;
    assert!(
        each <= budget,
        "{each} allocated bytes for each unit of work are above the budget of {budget}"
    );
}

pub struct Load {
    pub engine: Engine,
    signal: Arc<EventSignal>,
    results: tempfile::TempDir,
    connections: Vec<ConnectionId>,
    watchdog: Option<(mpsc::Sender<()>, std::thread::JoinHandle<()>)>,
}

impl Load {
    pub fn new() -> Self {
        let results = tempfile::tempdir().unwrap();
        let engine = Engine::new(
            EngineConfig {
                result_store_directory: Some(results.path().to_owned()),
                ..EngineConfig::default()
            },
            vec![Arc::new(SqliteDriver), Arc::new(PostgresDriver)],
        )
        .unwrap();
        let signal = engine.event_signal();
        let (stop, stopped) = mpsc::channel::<()>();
        let expired = signal.clone();
        let thread = std::thread::spawn(move || {
            loop {
                match stopped.recv_timeout(STUCK) {
                    Ok(()) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => return expired.close(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Self {
            engine,
            signal,
            results,
            connections: Vec::new(),
            watchdog: Some((stop, thread)),
        }
    }
    pub fn next<T>(&mut self, accept: impl FnMut(Event) -> Option<T>) -> T {
        let value = self.wait_for(accept);
        if let Some((progress, _)) = &self.watchdog {
            progress
                .send(())
                .expect("the load scenario made no progress");
        }
        value
    }
    fn wait_for<T>(&mut self, mut accept: impl FnMut(Event) -> Option<T>) -> T {
        loop {
            self.signal.acknowledge();
            while let Some(event) = self.engine.try_event() {
                match &event {
                    Event::ConnectionFailed { error, .. }
                    | Event::ResultViewFailed { error, .. }
                    | Event::ExportFailed { error, .. }
                    | Event::TableImportFailed { error, .. }
                    | Event::SqlFileFailed { error, .. }
                    | Event::MetadataFailed { error, .. }
                    | Event::OperationFailed { error, .. } => {
                        panic!("unexpected failure: {error:?}")
                    }
                    Event::QueryFailed { error, .. }
                        if !matches!(
                            error.kind,
                            ErrorKind::Cancelled | ErrorKind::Disconnected
                        ) =>
                    {
                        panic!("unexpected query failure: {error:?}")
                    }
                    _ => {}
                }
                if let Some(value) = accept(event) {
                    return value;
                }
            }
            assert!(self.signal.wait(), "the load scenario made no progress");
        }
    }
    pub fn sqlite(&mut self, path: &Path) -> ConnectionId {
        self.connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: path.to_owned(),
                read_only: false,
            },
        )
    }
    pub fn connect(&mut self, driver: &str, options: ConnectionOptions) -> ConnectionId {
        let id = self.engine.connect(driver, options).unwrap();
        self.next(|event| {
            matches!(event, Event::Connected { connection, .. } if connection == id).then_some(())
        });
        self.connections.push(id);
        id
    }
    pub fn disconnect(&mut self, id: ConnectionId) {
        self.connections.retain(|open| *open != id);
        self.engine.disconnect(id).unwrap();
        self.next(|event| {
            matches!(event, Event::Disconnected { connection } if connection == id).then_some(())
        });
    }
    pub fn execute(&mut self, connection: ConnectionId, sql: String) -> QueryId {
        let options = QueryOptions {
            page_size: PageSize::new(1_000).unwrap(),
            ..QueryOptions::default()
        };
        self.engine.execute(connection, sql, options).unwrap()
    }
    pub fn page(&mut self, query: QueryId) -> (usize, bool) {
        self.engine.fetch_page(query).unwrap();
        self.next(|event| match event {
            Event::Page {
                query: id, page, ..
            } if id == query => Some((page.rows.len(), page.has_more)),
            _ => None,
        })
    }
    pub fn stored_page(&mut self, query: QueryId, index: u64) -> (u64, usize) {
        self.engine.fetch_page_at(query, index).unwrap();
        self.next(|event| match event {
            Event::StoredPage {
                query: id,
                first_row,
                page,
                ..
            } if id == query => Some((first_row, page.rows.len())),
            _ => None,
        })
    }
    pub fn browse(&mut self, query: QueryId) -> usize {
        let mut rows = 0;
        loop {
            let (count, more) = self.page(query);
            rows += count;
            if !more {
                return rows;
            }
        }
    }
    pub fn close(mut self) {
        for connection in std::mem::take(&mut self.connections) {
            self.disconnect(connection);
        }
        assert_eq!(
            std::fs::read_dir(self.results.path()).unwrap().count(),
            0,
            "a result file stayed on disk"
        );
        assert_eq!(self.engine.memory_usage().used_bytes, 0);
        drop(self.engine);
        if let Some((stop, thread)) = self.watchdog.take() {
            drop(stop);
            thread.join().unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
pub fn process_usage() -> ProcessUsage {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let field = |name: &str| -> usize {
        let line = status.lines().find(|line| line.starts_with(name)).unwrap();
        line.split_whitespace().nth(1).unwrap().parse().unwrap()
    };
    ProcessUsage {
        resident: field("VmRSS:") * 1024,
        files: std::fs::read_dir("/proc/self/fd").unwrap().count(),
        threads: field("Threads:"),
    }
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug)]
pub struct ProcessUsage {
    pub resident: usize,
    pub files: usize,
    pub threads: usize,
}

pub fn wide_rows(rows: usize) -> String {
    format!(
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<{rows}) \
         SELECT x AS id, printf('customer %060d', x) AS name, x * 1.25 AS amount, \
         CASE x % 3 WHEN 0 THEN NULL ELSE x % 97 END AS region, \
         printf('2026-%02d-%02d', x % 12 + 1, x % 28 + 1) AS day FROM n"
    )
}

pub fn scratch() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("load.sqlite");
    (directory, path)
}
