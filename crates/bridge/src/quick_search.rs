use crate::ffi;
use choscordb_core::quick_search::{
    Destination, DestinationKind, EditorLine, EditorScan, HistoryStep,
    MAX_QUICK_SEARCH_EDITOR_ROWS, MAX_RECENT_OBJECTS, QUICK_SEARCH_HISTORY_ROWS, history_step,
};

#[derive(Default)]
pub struct QuickSearchQuery(choscordb_core::quick_search::QuickSearchNeedle);

pub fn quick_search_query(query: &str) -> Box<QuickSearchQuery> {
    Box::new(QuickSearchQuery(
        choscordb_core::quick_search::QuickSearchNeedle::new(query),
    ))
}

pub fn quick_search_score(query: &QuickSearchQuery, name: &str) -> i32 {
    query.0.score(name).map_or(-1, |score| score as i32)
}

pub fn quick_search_plan(
    query: &QuickSearchQuery,
    destinations: &[ffi::QuickSearchDestinationDto],
    editor_rows: u32,
    history_rows: u32,
) -> ffi::QuickSearchPlanDto {
    let destinations: Vec<_> = destinations
        .iter()
        .map(|row| Destination {
            kind: match row.kind {
                ffi::QuickSearchDestinationKind::OpenTab => DestinationKind::OpenTab,
                ffi::QuickSearchDestinationKind::Command => DestinationKind::Command,
                _ => DestinationKind::Object,
            },
            group: &row.group,
            title: &row.title,
            context: &row.context,
            id: &row.id,
        })
        .collect();
    let plan = query
        .0
        .plan(&destinations, editor_rows as usize, history_rows as usize);
    ffi::QuickSearchPlanDto {
        destinations: plan.destinations.into_iter().map(|i| i as u32).collect(),
        editor_rows: plan.editor_rows as u32,
        history_rows: plan.history_rows as u32,
        more: plan.more,
    }
}

pub fn quick_search_limits() -> ffi::QuickSearchLimitsDto {
    ffi::QuickSearchLimitsDto {
        editor_rows: MAX_QUICK_SEARCH_EDITOR_ROWS as u32,
        recent_objects: MAX_RECENT_OBJECTS as u32,
        history_rows: QUICK_SEARCH_HISTORY_ROWS,
        query_characters: choscordb_core::quick_search::MAX_QUERY_CHARS as u32,
    }
}

#[derive(Default)]
pub struct TextFilterQuery(choscordb_core::text_filter::TextFilter);

pub fn text_filter_query(query: &str) -> Box<TextFilterQuery> {
    Box::new(TextFilterQuery(
        choscordb_core::text_filter::TextFilter::new(query),
    ))
}

pub fn text_filter_blank(filter: &TextFilterQuery) -> bool {
    filter.0.is_empty()
}

pub fn text_filter_accepts(filter: &TextFilterQuery, text: &str) -> bool {
    filter.0.matches(text)
}

#[derive(Default)]
pub struct TextFinderQuery(Option<choscordb_sql_language::TextFinder>);

pub fn text_finder(needle: &str) -> Box<TextFinderQuery> {
    Box::new(TextFinderQuery(
        choscordb_sql_language::TextFinder::new(
            needle,
            choscordb_sql_language::SearchOptions::default(),
        )
        .ok(),
    ))
}

pub fn text_finder_find_all(
    finder: &TextFinderQuery,
    source: &str,
    limit: u32,
) -> Vec<ffi::TextRangeDto> {
    finder
        .0
        .as_ref()
        .and_then(|finder| finder.find_all(source, limit as usize).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|range| ffi::TextRangeDto {
            start: range.start as u64,
            end: range.end as u64,
        })
        .collect()
}

pub fn quick_search_status(facts: &ffi::QuickSearchStatusDto) -> String {
    choscordb_core::quick_search::status(&choscordb_core::quick_search::QuickSearchStatus {
        editor_incomplete: facts.editor_incomplete,
        history_incomplete: facts.history_incomplete,
        history_clearing: facts.history_clearing,
        history_empty: facts.history_empty,
        no_results: facts.no_results,
        filtered: facts.filtered,
        recording_off: facts.recording_off,
        policy_error: &facts.policy_error,
        object_status: &facts.object_status,
        recent_status: &facts.recent_status,
        more: facts.more,
    })
}

pub fn history_recording_off_note() -> String {
    choscordb_core::quick_search::HISTORY_RECORDING_OFF.into()
}

#[derive(Default)]
pub struct RustEditorScan(EditorScan);

impl Default for ffi::EditorLineDto {
    fn default() -> Self {
        Self::Stop
    }
}

impl Default for ffi::QuickHistoryStepKind {
    fn default() -> Self {
        Self::Stopped
    }
}

pub fn editor_scan_new() -> Box<RustEditorScan> {
    Box::default()
}

pub fn editor_scan_begin_pass(scan: &mut RustEditorScan) {
    scan.0.begin_pass();
}

pub fn editor_scan_pass_has_room(scan: &RustEditorScan) -> bool {
    scan.0.pass_has_room()
}

pub fn editor_scan_can_read(scan: &RustEditorScan) -> bool {
    scan.0.can_read()
}

pub fn editor_scan_row_room(scan: &RustEditorScan) -> u32 {
    scan.0.row_room() as u32
}

pub fn editor_scan_line(scan: &mut RustEditorScan, chars: u64) -> ffi::EditorLineDto {
    match scan
        .0
        .offer_line(usize::try_from(chars).unwrap_or(usize::MAX))
    {
        EditorLine::Read => ffi::EditorLineDto::Read,
        EditorLine::Skip => ffi::EditorLineDto::Skip,
        EditorLine::Stop => ffi::EditorLineDto::Stop,
    }
}

pub fn editor_scan_keep_rows(scan: &mut RustEditorScan, found: u32) {
    scan.0.keep_rows(found as usize);
}

pub fn editor_scan_finish(scan: &mut RustEditorScan, text_left: bool) {
    scan.0.finish(text_left);
}

pub fn editor_scan_incomplete(scan: &RustEditorScan) -> bool {
    scan.0.incomplete()
}

pub fn quick_history_step(
    rows_found: u32,
    page_incomplete: bool,
    cursor: u64,
    next_cursor: u64,
) -> ffi::QuickHistoryStepDto {
    let step = ffi::QuickHistoryStepDto::default();
    match history_step(rows_found, page_incomplete, cursor, next_cursor) {
        HistoryStep::Continue { rows } => ffi::QuickHistoryStepDto {
            kind: ffi::QuickHistoryStepKind::Continue,
            rows,
            ..step
        },
        HistoryStep::Finished { incomplete } => ffi::QuickHistoryStepDto {
            kind: ffi::QuickHistoryStepKind::Finished,
            incomplete,
            ..step
        },
        HistoryStep::Stopped(message) => ffi::QuickHistoryStepDto { message, ..step },
    }
}
