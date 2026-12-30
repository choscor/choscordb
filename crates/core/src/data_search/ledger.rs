use super::{
    DataSearchGap, DataSearchMatch, DataSearchStatus, DataSearchUpdate, MAX_SEARCH_MATCHES,
    SEARCH_ROWS_PER_TABLE, counted,
};
use crate::data_search_machine::{SearchCoverage, SearchEvent, SearchPhase, step};
use choscordb_driver_api::{DriverError, ErrorKind, ObjectId};
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub(crate) struct Entry<T> {
    pub name: String,
    pub object: ObjectId,
    pub table: T,
}

pub(crate) struct Ledger<T> {
    phase: SearchPhase,
    coverage: SearchCoverage,
    waiting: VecDeque<Entry<T>>,
    current: Option<(String, ObjectId)>,
    current_percent: u64,
    total: usize,
    searched: usize,
    searched_in_part: usize,
    noted: bool,
    matches: usize,
    views_left_out: usize,
    error: Option<String>,
    unsent: DataSearchUpdate,
}

impl<T> Default for Ledger<T> {
    fn default() -> Self {
        Self {
            phase: SearchPhase::default(),
            coverage: SearchCoverage::default(),
            waiting: VecDeque::new(),
            current: None,
            current_percent: 0,
            total: 0,
            searched: 0,
            searched_in_part: 0,
            noted: false,
            matches: 0,
            views_left_out: 0,
            error: None,
            unsent: DataSearchUpdate::default(),
        }
    }
}

impl<T> Ledger<T> {
    fn fire(&mut self, event: SearchEvent) -> Option<()> {
        (self.phase, self.coverage) = step(self.coverage, self.phase, event)?;
        Some(())
    }
    pub(super) fn start(&mut self) -> Option<()> {
        self.fire(SearchEvent::Start)
    }
    pub(super) fn listed(
        &mut self,
        tables: impl IntoIterator<Item = Entry<T>>,
        views_left_out: usize,
    ) -> Option<()> {
        self.fire(SearchEvent::Listed)?;
        self.waiting = tables.into_iter().collect();
        self.total = self.waiting.len();
        self.views_left_out = views_left_out;
        Some(())
    }
    pub(super) fn next(&mut self) -> Option<Entry<T>> {
        if self.waiting.is_empty() {
            self.fire(SearchEvent::Exhausted)?;
            return None;
        }
        if self.matches >= MAX_SEARCH_MATCHES {
            self.fire(SearchEvent::Capped)?;
            let limit = counted(MAX_SEARCH_MATCHES, "match");
            self.leave_waiting(&format!("Not searched, because the search found {limit}."));
            return None;
        }
        self.fire(SearchEvent::Next)?;
        let entry = self.waiting.pop_front()?;
        self.current = Some((entry.name.clone(), entry.object.clone()));
        self.current_percent = 0;
        self.noted = false;
        Some(entry)
    }
    pub(super) fn found(&mut self, matches: Vec<DataSearchMatch>, percent: u64) {
        if self.phase == SearchPhase::Searching {
            self.matches += matches.len();
            self.unsent.matches.extend(matches);
            self.current_percent = percent.min(100);
        }
    }
    pub(super) fn note(&mut self, reason: String) {
        if let Some((table, object)) = self.current.clone() {
            self.noted = true;
            self.gap(table, object, reason);
        }
    }
    pub(super) fn searched(&mut self) -> Option<()> {
        self.fire(SearchEvent::Searched)?;
        self.searched += 1;
        self.searched_in_part += usize::from(self.noted);
        self.leave_current(None);
        Some(())
    }
    pub(super) fn unfinished(&mut self, reason: String) -> Option<()> {
        self.fire(SearchEvent::Unfinished)?;
        self.leave_current(Some(reason));
        Some(())
    }
    pub(super) fn lost(&mut self, error: &DriverError) -> Option<()> {
        self.fire(SearchEvent::Lost)?;
        self.leave_current(Some(format!("The session was lost: {}", error.message)));
        Some(())
    }
    pub(super) fn reopened(&mut self) -> Option<()> {
        self.fire(SearchEvent::Reopened)
    }
    pub(crate) fn stop(&mut self, error: &DriverError) -> Option<()> {
        let cancelled = error.kind == ErrorKind::Cancelled;
        self.fire(if cancelled {
            SearchEvent::Cancel
        } else {
            SearchEvent::Broken
        })?;
        let why = if cancelled {
            "because you cancelled the search"
        } else {
            self.error = Some(error.message.clone());
            "because the search stopped"
        };
        self.leave_current(Some(format!("Not finished, {why}.")));
        self.leave_waiting(&format!("Not searched, {why}."));
        Some(())
    }
    fn leave_current(&mut self, reason: Option<String>) {
        if let Some((table, object)) = self.current.take() {
            if let Some(reason) = reason {
                self.gap(table, object, reason);
            }
        }
        self.current_percent = 0;
    }
    fn leave_waiting(&mut self, reason: &str) {
        for entry in std::mem::take(&mut self.waiting) {
            self.gap(entry.name, entry.object, reason.into());
        }
    }
    fn gap(&mut self, table: String, object: ObjectId, reason: String) {
        self.unsent.gaps.push(DataSearchGap {
            table,
            object,
            reason,
        });
    }
    pub(crate) fn take_update(&mut self) -> DataSearchUpdate {
        DataSearchUpdate {
            status: self.status(),
            ..std::mem::take(&mut self.unsent)
        }
    }
    fn status(&self) -> DataSearchStatus {
        DataSearchStatus {
            phase: self.phase,
            text: self.text(),
            tables: self.total,
            searched: self.searched,
            searched_in_part: self.searched_in_part,
            matches: self.matches,
        }
    }
    fn text(&self) -> String {
        let head = match self.phase {
            SearchPhase::Ready | SearchPhase::Listing => {
                return "Reading the list of tables…".into();
            }
            SearchPhase::Complete if self.total == 0 => "There are no tables to search".into(),
            SearchPhase::Complete if self.total == 1 => "Searched 1 table".into(),
            SearchPhase::Complete => format!("Searched all {}", counted(self.total, "table")),
            SearchPhase::Incomplete => format!("Not complete · {}", self.progress()),
            SearchPhase::Cancelled => format!("Cancelled · {}", self.progress()),
            SearchPhase::Failed => {
                let error = self.error.as_deref().unwrap_or("The search stopped.");
                format!("{error} · {}", self.progress())
            }
            SearchPhase::Reopening => {
                format!("Opening a new session… · {}", self.progress())
            }
            _ => match &self.current {
                Some((name, _)) if self.current_percent > 0 => format!(
                    "Searching {name}, {}% done · {}",
                    self.current_percent,
                    self.progress()
                ),
                Some((name, _)) => format!("Searching {name} · {}", self.progress()),
                None => self.progress(),
            },
        };
        let mut text = format!("{head} · {}", counted(self.matches, "match"));
        if self.phase == SearchPhase::Incomplete {
            let open = counted(self.total - self.searched, "table");
            text.push_str(&format!(" · {open} not finished"));
        }
        if self.phase.is_ended() && self.searched_in_part > 0 {
            let part = counted(self.searched_in_part, "table");
            text.push_str(&format!(" · {part} searched in part"));
        }
        if self.phase.is_ended() && self.views_left_out > 0 {
            let views = counted(self.views_left_out, "view");
            text.push_str(&format!(" · {views} not included"));
        }
        text
    }
    fn progress(&self) -> String {
        format!(
            "Searched {} of {}",
            self.searched,
            counted(self.total, "table")
        )
    }
}

pub(super) fn row_limit_reason() -> String {
    format!(
        "More than {SEARCH_ROWS_PER_TABLE} rows match. The results show the first {SEARCH_ROWS_PER_TABLE}."
    )
}
