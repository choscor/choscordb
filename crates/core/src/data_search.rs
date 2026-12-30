mod ledger;
mod plan;
mod run;
pub(crate) use ledger::Ledger;
pub(crate) use run::{Search, run};

use crate::data_search_machine::SearchPhase;
use choscordb_driver_api::{DriverError, ErrorKind, ObjectId, Result, SearchScope};
use std::time::Duration;

pub const MAX_SEARCH_TEXT_CHARS: usize = 1_000;
pub const SEARCH_ROWS_PER_TABLE: u32 = 100;
pub const MAX_SEARCH_MATCHES: usize = 10_000;
pub const SEARCH_TIME_LIMITS: [(&str, u64); 4] = [
    ("10 seconds", 10),
    ("1 minute", 60),
    ("10 minutes", 600),
    ("No limit", 0),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    #[default]
    Contains,
    Exact,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataSearchRequest {
    pub text: String,
    pub mode: SearchMode,
    pub match_case: bool,
    pub scope: SearchScope,
    pub include_views: bool,
    pub time_limit_seconds: u64,
}

impl DataSearchRequest {
    pub fn check(&self) -> Result<()> {
        let message = if self.text.is_empty() {
            "Enter the text to find.".to_owned()
        } else if self.text.chars().count() > MAX_SEARCH_TEXT_CHARS {
            format!("The text to find can have {MAX_SEARCH_TEXT_CHARS} characters at most.")
        } else if self.text.contains('\0') {
            "The text to find cannot contain a NUL character.".to_owned()
        } else {
            return Ok(());
        };
        Err(DriverError::new(ErrorKind::InvalidInput, message))
    }
    fn time_limit(&self) -> Option<Duration> {
        (self.time_limit_seconds > 0).then(|| Duration::from_secs(self.time_limit_seconds))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataSearchMatch {
    pub table: String,
    pub object: ObjectId,
    pub column: String,
    pub value: String,
    pub row: String,
    pub sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataSearchGap {
    pub table: String,
    pub object: ObjectId,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataSearchStatus {
    pub phase: SearchPhase,
    pub text: String,
    pub progress_percent: u8,
    pub tables: usize,
    pub searched: usize,
    pub matches: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataSearchUpdate {
    pub matches: Vec<DataSearchMatch>,
    pub gaps: Vec<DataSearchGap>,
    pub status: DataSearchStatus,
}

fn counted(count: usize, one: &str) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let plural = match (count, one) {
        (1, _) => "",
        (_, "match") => "es",
        _ => "s",
    };
    format!("{grouped} {one}{plural}")
}
