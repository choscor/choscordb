use crate::SqlDialect;
use crate::scanner::statement_ranges;
use std::ops::Range;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionScope {
    Current,
    All,
}
pub fn execution_range(
    sql: &str,
    cursor: usize,
    selection: Option<Range<usize>>,
    scope: ExecutionScope,
    dialect: SqlDialect,
) -> Option<Range<usize>> {
    if let Some(range) = selection.filter(|r| !r.is_empty()) {
        return sql
            .get(range.clone())
            .filter(|s| !s.trim().is_empty())
            .map(|_| range);
    }
    if cursor > sql.len() || !sql.is_char_boundary(cursor) {
        return None;
    }
    let ranges = statement_ranges(sql, dialect);
    if scope == ExecutionScope::All {
        let (first, last) = (ranges.first()?, ranges.last()?);
        return Some(first.start..last.end);
    }
    ranges
        .iter()
        .find(|r| r.contains(&cursor))
        .cloned()
        .or_else(|| ranges.iter().find(|r| r.start >= cursor).cloned())
        .or_else(|| ranges.last().filter(|r| cursor >= r.end).cloned())
}
