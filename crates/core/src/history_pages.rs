use choscordb_driver_api::HISTORY_PAGE_ROWS;

const PART_UTF16_UNITS: usize = 65_536;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryPages {
    offset: u32,
    pending: u32,
    rows: u32,
    visited: Vec<u32>,
}

impl HistoryPages {
    pub const LIMIT: u32 = HISTORY_PAGE_ROWS;

    pub fn first(&mut self) -> u32 {
        self.pending = 0;
        self.pending
    }
    pub fn previous(&mut self) -> Option<u32> {
        let offset = *self.visited.last()?;
        self.pending = offset;
        Some(offset)
    }
    pub fn following(&mut self) -> Option<u32> {
        let offset = self.offset_after()?;
        self.pending = offset;
        Some(offset)
    }
    fn offset_after(&self) -> Option<u32> {
        self.offset.checked_add(self.rows).filter(|_| self.rows > 0)
    }
    pub fn show_rows(&mut self, rows: u32) {
        self.rows = rows;
    }
    pub fn loaded(&mut self) {
        if self.pending == 0 {
            self.visited.clear();
        } else if self.pending > self.offset {
            self.visited.push(self.offset);
        } else if self.pending < self.offset {
            self.visited.pop();
        }
        self.offset = self.pending;
    }
    pub fn has_previous(&self) -> bool {
        !self.visited.is_empty()
    }
    pub fn has_next(&self) -> bool {
        self.offset_after().is_some()
    }
    pub fn range(&self) -> String {
        let offset = u64::from(self.offset);
        match (self.rows, offset) {
            (0, 0) => "No rows".into(),
            (0, _) => format!("After row {offset}"),
            (rows, _) => format!("Rows {}–{}", offset + 1, offset + u64::from(rows)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlPart<'a> {
    pub text: &'a str,
    pub more: bool,
}

pub fn history_sql_part(sql: &str, part: usize) -> SqlPart<'_> {
    fn split(text: &str) -> (&str, &str) {
        let mut units = 0;
        text.char_indices()
            .find(|(_, character)| {
                units += character.len_utf16();
                units > PART_UTF16_UNITS
            })
            .and_then(|(at, _)| text.split_at_checked(at))
            .unwrap_or((text, ""))
    }
    let mut rest = sql;
    for _ in 0..part {
        rest = split(rest).1;
    }
    let (text, following) = split(rest);
    SqlPart {
        text,
        more: !following.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(pages: &mut HistoryPages, rows: u32) {
        pages.loaded();
        pages.show_rows(rows);
    }

    #[test]
    fn pages_go_forward_and_back_over_the_same_offsets() {
        let mut pages = HistoryPages::default();
        assert_eq!(pages.range(), "No rows");
        assert_eq!((pages.previous(), pages.following()), (None, None));
        pages.first();
        load(&mut pages, 100);
        assert_eq!(pages.range(), "Rows 1–100");
        assert_eq!(pages.following(), Some(100));
        load(&mut pages, 40);
        assert_eq!(pages.range(), "Rows 101–140");
        assert_eq!(pages.following(), Some(140));
        load(&mut pages, 0);
        assert_eq!(pages.range(), "After row 140");
        assert!(!pages.has_next());
        assert_eq!(pages.previous(), Some(100));
        load(&mut pages, 40);
        assert_eq!(pages.previous(), Some(0));
        load(&mut pages, 100);
        assert!(!pages.has_previous());
    }

    #[test]
    fn a_page_that_did_not_load_or_loads_again_keeps_the_place() {
        let mut pages = HistoryPages::default();
        pages.first();
        load(&mut pages, 100);
        pages.following();
        assert_eq!(pages.range(), "Rows 1–100");
        load(&mut pages, 100);
        load(&mut pages, 100);
        assert_eq!(pages.previous(), Some(0));
        pages.first();
        load(&mut pages, 100);
        assert!(!pages.has_previous());
    }

    #[test]
    fn long_sql_splits_between_characters_and_loses_nothing() {
        let sql = "x".repeat(PART_UTF16_UNITS - 1) + "😀tail";
        let first = history_sql_part(&sql, 0);
        let second = history_sql_part(&sql, 1);
        assert_eq!((first.text.len(), first.more), (PART_UTF16_UNITS - 1, true));
        assert_eq!((second.text, second.more), ("😀tail", false));
        assert_eq!(history_sql_part(&sql, 2).text, "");
        assert!(!history_sql_part("select 1", 0).more);
    }
}
