use crate::ffi;
use choscordb_core::HistoryStatus;
use choscordb_core::history_pages::{HistoryPages, history_sql_part as sql_part};

#[derive(Default)]
pub struct RustHistoryPages(HistoryPages);

fn page_request(offset: Option<u32>) -> ffi::HistoryPageRequestDto {
    offset.map_or_else(Default::default, |offset| ffi::HistoryPageRequestDto {
        valid: true,
        offset,
        limit: HistoryPages::LIMIT,
    })
}

pub fn history_pages_new() -> Box<RustHistoryPages> {
    Box::default()
}
pub fn history_pages_view(pages: &RustHistoryPages) -> ffi::HistoryPagesViewDto {
    ffi::HistoryPagesViewDto {
        has_previous: pages.0.has_previous(),
        has_next: pages.0.has_next(),
        range: pages.0.range(),
    }
}
pub fn history_pages_first(pages: &mut RustHistoryPages) -> ffi::HistoryPageRequestDto {
    page_request(Some(pages.0.first()))
}
pub fn history_pages_previous(pages: &mut RustHistoryPages) -> ffi::HistoryPageRequestDto {
    page_request(pages.0.previous())
}
pub fn history_pages_following(pages: &mut RustHistoryPages) -> ffi::HistoryPageRequestDto {
    page_request(pages.0.following())
}
pub fn history_pages_loaded(pages: &mut RustHistoryPages) {
    pages.0.loaded();
}
pub fn history_pages_show_rows(pages: &mut RustHistoryPages, rows: u32) {
    pages.0.show_rows(rows);
}
pub fn history_sql_part(sql: &str, part: u32) -> ffi::HistorySqlPartDto {
    let part = sql_part(sql, part as usize);
    ffi::HistorySqlPartDto {
        text: part.text.into(),
        more: part.more,
    }
}
pub fn history_statuses() -> Vec<ffi::CodeLabelDto> {
    HistoryStatus::ALL
        .into_iter()
        .map(|status| ffi::CodeLabelDto {
            code: status.code().into(),
            label: status.label().into(),
        })
        .collect()
}
