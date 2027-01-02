use choscordb_driver_api::{RecoveryHint, recovery_hint};

pub const MAX_QUERY_CHARS: usize = 128;
const MAX_NAME_CHARS: usize = 1024;

#[derive(Clone, Debug, Default)]
pub struct QuickSearchNeedle {
    blank: bool,
    oversized: bool,
    folded: Vec<char>,
    words: Vec<Vec<char>>,
}

fn fold(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

fn find(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|found| found + from)
}

impl QuickSearchNeedle {
    pub fn new(query: &str) -> Self {
        if query.chars().count() > MAX_QUERY_CHARS {
            return Self {
                oversized: true,
                ..Self::default()
            };
        }
        let blank = query.trim().is_empty();
        let folded = fold(query.trim());
        let words = folded
            .split(|character| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(<[char]>::to_vec)
            .collect();
        Self {
            blank,
            oversized: false,
            folded,
            words,
        }
    }

    pub fn score(&self, name: &str) -> Option<u32> {
        if self.folded.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return None;
        }
        let haystack = fold(name);
        let needle = &self.folded;
        if haystack.is_empty() {
            return None;
        }
        let rank = |base: usize, spread: usize, cap: usize| (base + spread.min(cap)) as u32;
        if haystack == *needle {
            return Some(0);
        }
        if haystack.starts_with(needle) {
            return Some(rank(10, (haystack.len() - needle.len()) / 8, 9));
        }
        if let Some(found) = find(&haystack, needle, 0) {
            return Some(rank(25, found / 4, 14));
        }
        if self.words.len() > 1 {
            let mut position = 0;
            let mut gaps = 0;
            let mut first = None;
            let matched = self.words.iter().all(|word| {
                let Some(found) = find(&haystack, word, position) else {
                    return false;
                };
                first.get_or_insert(found);
                gaps += found - position;
                position = found + word.len();
                true
            });
            if matched {
                return Some(rank(45, first.unwrap_or(0) / 4 + gaps / 4, 19));
            }
        }
        let mut position = 0;
        let mut first = None;
        let mut last = 0;
        for &character in needle.iter().filter(|c| c.is_alphanumeric()) {
            let found = haystack[position..].iter().position(|&c| c == character)? + position;
            first.get_or_insert(found);
            last = found;
            position = found + 1;
        }
        let first = first?;
        Some(rank(70, first / 4 + (last - first) / 4, 29))
    }
}

pub const MAX_QUICK_SEARCH_RESULTS: usize = 80;
pub const MAX_QUICK_SEARCH_EDITOR_ROWS: usize = 40;
pub const MAX_RECENT_OBJECTS: usize = 12;
pub const QUICK_SEARCH_HISTORY_ROWS: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationKind {
    OpenTab,
    Command,
    Object,
}

#[derive(Clone, Copy, Debug)]
pub struct Destination<'a> {
    pub kind: DestinationKind,
    pub group: &'a str,
    pub title: &'a str,
    pub context: &'a str,
    pub id: &'a str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickSearchPlan {
    pub destinations: Vec<usize>,
    pub editor_rows: usize,
    pub history_rows: usize,
    pub more: bool,
}

impl QuickSearchNeedle {
    pub fn plan(
        &self,
        destinations: &[Destination<'_>],
        editor_rows: usize,
        history_rows: usize,
    ) -> QuickSearchPlan {
        const UNMATCHED_OBJECT: u32 = 99;
        let score = |destination: &Destination<'_>| match (self.blank, destination.kind) {
            (true, DestinationKind::Command) => Some(0),
            (true, DestinationKind::OpenTab) => Some(50),
            (true, DestinationKind::Object) => Some(80),
            (false, DestinationKind::Object) => Some(
                self.score(destination.title)
                    .or_else(|| self.score(destination.context))
                    .unwrap_or(UNMATCHED_OBJECT),
            ),
            (false, _) => self.score(destination.title),
        };
        let mut ranked: Vec<_> = destinations
            .iter()
            .enumerate()
            .filter(|_| !self.oversized)
            .filter_map(|(index, destination)| Some((score(destination)?, destination, index)))
            .collect();
        ranked.sort_by(|(left_score, left, _), (right_score, right, _)| {
            (left_score, left.group, left.title, left.id).cmp(&(
                right_score,
                right.group,
                right.title,
                right.id,
            ))
        });
        let mut remaining = MAX_QUICK_SEARCH_RESULTS;
        let mut take = |available: usize| {
            let taken = available.min(remaining);
            remaining -= taken;
            taken
        };
        let matched = ranked.len();
        let shown = take(matched);
        let (editor, history) = (take(editor_rows), take(history_rows));
        QuickSearchPlan {
            destinations: ranked
                .into_iter()
                .take(shown)
                .map(|(.., index)| index)
                .collect(),
            editor_rows: editor,
            history_rows: history,
            more: matched + editor_rows + history_rows > MAX_QUICK_SEARCH_RESULTS,
        }
    }
}

pub const HISTORY_RECORDING_OFF: &str =
    "History recording is off. Saved history remains searchable.";

#[derive(Clone, Copy, Debug, Default)]
pub struct QuickSearchStatus<'a> {
    pub editor_incomplete: bool,
    pub history_incomplete: bool,
    pub history_clearing: bool,
    pub history_empty: bool,
    pub no_results: bool,
    pub filtered: bool,
    pub recording_off: bool,
    pub policy_error: &'a str,
    pub object_status: &'a str,
    pub recent_status: &'a str,
    pub more: bool,
}

pub fn status(facts: &QuickSearchStatus<'_>) -> String {
    let history = if facts.history_clearing {
        Some("History is being cleared.")
    } else if facts.history_empty && facts.no_results {
        None
    } else if facts.history_empty && facts.filtered {
        Some("No saved history matches this search.")
    } else if facts.history_empty {
        Some("No saved history yet.")
    } else {
        None
    };
    let notes = [
        facts
            .editor_incomplete
            .then_some("Some SQL text was skipped. Refine the query to search again."),
        (facts.history_incomplete && facts.filtered)
            .then_some("History results are incomplete. Refine the query."),
        history,
        facts.recording_off.then_some(HISTORY_RECORDING_OFF),
        Some(facts.policy_error),
        Some(facts.object_status),
        Some(facts.recent_status),
        facts
            .more
            .then_some("More results exist. Refine the query."),
    ];
    notes
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
}

const EDITOR_SCAN_CHARS: usize = 1024 * 1024;
const EDITOR_LINE_CHARS: usize = 8192;
const EDITOR_PASS_LINES: usize = 80;
const EDITOR_PASS_CHARS: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorLine {
    Read,
    Skip,
    Stop,
}

#[derive(Clone, Debug)]
pub struct EditorScan {
    remaining_chars: usize,
    rows: usize,
    pass_lines: usize,
    pass_chars: usize,
    incomplete: bool,
}

impl Default for EditorScan {
    fn default() -> Self {
        Self {
            remaining_chars: EDITOR_SCAN_CHARS,
            rows: 0,
            pass_lines: 0,
            pass_chars: 0,
            incomplete: false,
        }
    }
}

impl EditorScan {
    pub fn begin_pass(&mut self) {
        self.pass_lines = 0;
        self.pass_chars = 0;
    }

    pub fn row_room(&self) -> usize {
        MAX_QUICK_SEARCH_EDITOR_ROWS - self.rows
    }

    pub fn can_read(&self) -> bool {
        self.remaining_chars > 0 && self.row_room() > 0
    }

    pub fn pass_has_room(&self) -> bool {
        self.can_read()
            && self.pass_lines < EDITOR_PASS_LINES
            && self.pass_chars < EDITOR_PASS_CHARS
    }

    pub fn offer_line(&mut self, chars: usize) -> EditorLine {
        self.pass_lines += 1;
        if chars > EDITOR_LINE_CHARS {
            self.incomplete = true;
            self.remaining_chars = self.remaining_chars.saturating_sub(chars);
            return EditorLine::Skip;
        }
        if chars > self.remaining_chars {
            self.incomplete = true;
            self.remaining_chars = 0;
            return EditorLine::Stop;
        }
        self.remaining_chars -= chars;
        self.pass_chars += chars;
        EditorLine::Read
    }

    pub fn keep_rows(&mut self, found: usize) {
        self.rows += found.min(self.row_room());
        self.incomplete |= self.row_room() == 0;
    }

    pub fn finish(&mut self, text_left: bool) {
        self.incomplete |= text_left;
    }

    pub fn incomplete(&self) -> bool {
        self.incomplete
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryStep {
    Continue { rows: u32 },
    Finished { incomplete: bool },
    Stopped(String),
}

pub fn history_step(
    rows_found: u32,
    page_incomplete: bool,
    cursor: u64,
    next_cursor: u64,
) -> HistoryStep {
    let missing = QUICK_SEARCH_HISTORY_ROWS.saturating_sub(rows_found);
    if !page_incomplete || missing == 0 {
        return HistoryStep::Finished {
            incomplete: page_incomplete,
        };
    }
    if next_cursor == 0 || next_cursor == cursor {
        return HistoryStep::Stopped(format!(
            "History search stopped. {}",
            recovery_hint(RecoveryHint::RetryQuery)
        ));
    }
    HistoryStep::Continue { rows: missing }
}
