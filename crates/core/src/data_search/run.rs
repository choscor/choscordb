use super::{
    DataSearchRequest, SEARCH_ROWS_PER_TABLE, counted,
    ledger::{Entry, Ledger, row_limit_reason},
    plan::{ROW_LIMIT, TablePlan, add_catalog_row, display_name, in_search_order, text},
};
use crate::{
    Event, ExportId,
    actor::EventSink,
    operation::{Stops, session_lost},
};
use choscordb_driver_api::*;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::time::Instant;

const UPDATE_INTERVAL: Duration = Duration::from_millis(100);
const CANCELLED: &str = "Search cancelled";

pub(crate) struct Search {
    pub id: ExportId,
    pub dialect: Option<&'static dyn SearchDialect>,
    pub opener: Option<Arc<dyn SessionOpener>>,
    pub request: DataSearchRequest,
    pub ledger: Arc<Mutex<Ledger<SearchTable>>>,
    pub stops: Stops,
    pub events: EventSink,
}

struct Runner {
    search: Search,
    session: Option<Box<dyn Connection>>,
    sent_at: Instant,
}

struct Window {
    filter: Option<String>,
    percent: u64,
}

fn unsupported(message: &str) -> DriverError {
    DriverError::new(ErrorKind::Unsupported, message)
}

fn is_lost(error: &DriverError) -> bool {
    session_lost(error) || error.kind == ErrorKind::Connection
}

pub(crate) async fn run(search: Search) {
    let ledger = search.ledger.clone();
    let events = search.events.clone();
    let id = search.id;
    let runner = Runner {
        search,
        session: None,
        sent_at: Instant::now(),
    };
    let stopped = tokio::spawn(runner.run()).await;
    if stopped.is_err_and(|error| error.is_panic()) {
        let mut ledger = ledger.lock().unwrap_or_else(PoisonError::into_inner);
        ledger.stop(&DriverError::new(
            ErrorKind::Internal,
            "An internal fault stopped the search.",
        ));
    }
    announce(&events, id).await;
}

async fn announce(events: &EventSink, search: ExportId) {
    let update = Box::default();
    events.send(Event::DataSearch { search, update }).await;
}

impl Runner {
    async fn run(mut self) {
        self.work().await;
        if let Some(mut session) = self.session.take() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the search ended; close only frees its session"
            )]
            let _ = tokio::time::timeout(self.search.stops.grace, session.close()).await;
        }
    }
    fn ledger(&self) -> MutexGuard<'_, Ledger<SearchTable>> {
        self.search
            .ledger
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
    async fn work(&mut self) -> Option<()> {
        self.ledger().start()?;
        match self.list().await {
            Ok((tables, views)) => self.ledger().listed(tables, views)?,
            Err(error) => return self.ledger().stop(&error),
        }
        loop {
            if let Err(error) = self.search.stops.check(CANCELLED) {
                return self.ledger().stop(&error);
            }
            let entry = self.ledger().next()?;
            let searched = self.table(entry.table).await;
            if let Err(error) = self.search.stops.check(CANCELLED) {
                return self.ledger().stop(&error);
            }
            match searched {
                Ok(None) => self.ledger().searched()?,
                Ok(Some(reason)) => self.ledger().unfinished(reason)?,
                Err(error) if is_lost(&error) => {
                    self.ledger().lost(&error)?;
                    self.reopen().await?;
                }
                Err(error) => self.ledger().unfinished(error.message)?,
            }
        }
    }
    async fn reopen(&mut self) -> Option<()> {
        if let Some(mut lost) = self.session.take() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the session is already lost; close only frees it"
            )]
            let _ = tokio::time::timeout(self.search.stops.grace, lost.close()).await;
        }
        match self.open().await {
            Ok(()) => self.ledger().reopened(),
            Err(error) => self.ledger().stop(&error),
        }
    }
    async fn open(&mut self) -> Result<()> {
        let opener = self.search.opener.clone().ok_or_else(|| {
            unsupported("This database has only one session, so a search cannot run beside it.")
        })?;
        let session = self
            .search
            .stops
            .abandonable(CANCELLED, opener.open())
            .await?;
        let read_only = session.read_only_session_sql();
        self.session = Some(session);
        let settings = self.dialect()?.session_sql();
        for sql in settings.iter().copied().chain(read_only) {
            self.query(sql, None).await?;
        }
        Ok(())
    }
    fn dialect(&self) -> Result<&'static dyn SearchDialect> {
        self.search
            .dialect
            .ok_or_else(|| unsupported("This database does not support a search of all tables."))
    }
    async fn list(&mut self) -> Result<(Vec<Entry<SearchTable>>, usize)> {
        let dialect = self.dialect()?;
        let sql = dialect.tables_sql(&self.search.request.scope)?;
        self.open().await?;
        let mut tables = Vec::new();
        for row in self.query(&sql, None).await? {
            add_catalog_row(&mut tables, &row)?;
        }
        let request = &self.search.request;
        let views = request.include_views || request.scope.table.is_some();
        let listed = tables.len();
        tables.retain(|table| views || !table.view);
        let left_out = listed - tables.len();
        let entries = in_search_order(tables).into_iter().map(|table| Entry {
            name: display_name(&table),
            object: dialect.object_id(&table),
            table,
        });
        Ok((entries.collect(), left_out))
    }
    async fn table(&mut self, table: SearchTable) -> Result<Option<String>> {
        let limit = self.search.request.time_limit();
        let deadline = limit.map(|limit| Instant::now() + limit);
        let plan = TablePlan::new(self.dialect()?, table, &self.search.request)?;
        if !plan.binary.is_empty() {
            self.ledger().note(format!(
                "Binary data is not searched: {}.",
                plan.binary.join(", ")
            ));
        }
        if !plan.has_columns() {
            return Ok(None);
        }
        let searched = match &plan.windows {
            SearchWindows::Whole => self.whole(&plan, deadline).await,
            SearchWindows::Pages(pages) => self.pages(&plan, *pages, deadline).await,
            SearchWindows::Key(key) => self.keys(&plan, key, deadline).await,
        };
        match (searched, limit) {
            (Ok(limited), _) => Ok(limited.then(row_limit_reason)),
            (Err(error), Some(limit)) if error.kind == ErrorKind::Timeout => Ok(Some(format!(
                "Not finished in the time limit of {}.",
                counted(limit.as_secs() as usize, "second")
            ))),
            (Err(error), _) => Err(error),
        }
    }
    async fn whole(&mut self, plan: &TablePlan, deadline: Option<Instant>) -> Result<bool> {
        let window = Window {
            filter: None,
            percent: 100,
        };
        let rows = self.window(plan, &window, 0, deadline).await?;
        Ok(rows > SEARCH_ROWS_PER_TABLE)
    }
    async fn pages(
        &mut self,
        plan: &TablePlan,
        pages: u64,
        deadline: Option<Instant>,
    ) -> Result<bool> {
        let mut start = Some(0);
        let mut rows = 0;
        while let Some(from) = start {
            let (filter, next) = plan.page_window(from, pages);
            let window = Window {
                filter: Some(filter),
                percent: next.map_or(100, |next| next * 100 / pages),
            };
            rows += self.window(plan, &window, rows, deadline).await?;
            if rows > SEARCH_ROWS_PER_TABLE {
                return Ok(true);
            }
            start = next;
        }
        Ok(false)
    }
    async fn keys(
        &mut self,
        plan: &TablePlan,
        key: &str,
        deadline: Option<Instant>,
    ) -> Result<bool> {
        let mut after: Option<String> = None;
        let mut rows = 0;
        loop {
            let bound = plan.key_bound(key, after.as_deref())?;
            let bound = self.query(&bound, deadline).await?;
            let upto = match bound.first().and_then(|row| row.first()) {
                Some(value) => text(value)?,
                None => None,
            };
            let Some(upto) = upto else {
                return Ok(false);
            };
            let window = Window {
                filter: Some(plan.key_window(key, after.as_deref(), &upto)?),
                percent: 0,
            };
            rows += self.window(plan, &window, rows, deadline).await?;
            if rows > SEARCH_ROWS_PER_TABLE {
                return Ok(true);
            }
            after = Some(upto);
        }
    }
    async fn window(
        &mut self,
        plan: &TablePlan,
        window: &Window,
        found: u32,
        deadline: Option<Instant>,
    ) -> Result<u32> {
        let sql = plan.select(window.filter.as_deref(), ROW_LIMIT.saturating_sub(found))?;
        let rows = self.query(&sql, deadline).await?;
        let shown = SEARCH_ROWS_PER_TABLE.saturating_sub(found) as usize;
        let mut matches = Vec::new();
        for row in rows.iter().take(shown) {
            matches.extend(plan.matches(row)?);
        }
        self.ledger().found(matches, window.percent);
        Ok(rows.len() as u32)
    }
    async fn query(&mut self, sql: &str, deadline: Option<Instant>) -> Result<Vec<Vec<Value>>> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(crate::operation::connection_closing)?;
        let stops = &self.search.stops;
        let work = read_rows(&mut **session, sql);
        let work = async {
            let cancel = work.0;
            stops.within(cancel, CANCELLED, deadline, work.1).await
        };
        tokio::pin!(work);
        let (events, id) = (&self.search.events, self.search.id);
        tokio::select! {
            biased;
            rows = &mut work => rows,
            () = tokio::time::sleep_until(self.sent_at + UPDATE_INTERVAL) => {
                self.sent_at = Instant::now();
                tokio::join!(announce(events, id), work).1
            }
        }
    }
}

fn read_rows<'a>(
    session: &'a mut dyn Connection,
    sql: &'a str,
) -> (
    Arc<dyn CancelHandle>,
    impl Future<Output = Result<Vec<Vec<Value>>>> + 'a,
) {
    let cancel = session.cancellation_handle();
    let work = async move {
        let mut cursor = session.execute(sql, QueryOptions::default()).await?;
        let mut rows = Vec::new();
        loop {
            let page = cursor.fetch_page(PageSize::default()).await?;
            rows.extend(page.rows);
            if !page.has_more {
                break;
            }
        }
        cursor.close().await?;
        Ok(rows)
    };
    (cancel, work)
}
