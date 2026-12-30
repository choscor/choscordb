use crate::SqlDialect;
use crate::scanner::{scan_script, slash_line};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptChunk {
    pub statements: Vec<Range<usize>>,
    pub consumed: usize,
    pub delimiter: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub offset: usize,
    pub message: String,
}

fn trimmed(sql: &str, range: Range<usize>) -> Range<usize> {
    let text = &sql[range.clone()];
    range.start..range.end - (text.len() - text.trim_end().len())
}

fn held(dialect: SqlDialect, rest: &str, end: usize, open_batch: Option<usize>) -> bool {
    match dialect {
        SqlDialect::Oracle => slash_line(rest.as_bytes(), end - 1) && !rest[end..].contains('\n'),
        SqlDialect::SqlServer => {
            !rest[end..].contains('\n') || open_batch.is_some_and(|start| end > start)
        }
        SqlDialect::Standard
        | SqlDialect::Duckdb
        | SqlDialect::ClickHouse
        | SqlDialect::MongoShell
        | SqlDialect::RedisCli
        | SqlDialect::Cql
        | SqlDialect::InfluxQl
        | SqlDialect::ElasticConsole
        | SqlDialect::PartiQl
        | SqlDialect::Mysql(_) => false,
    }
}

fn chunk(
    statements: Vec<Range<usize>>,
    consumed: usize,
    delimiter: String,
) -> Result<ScriptChunk, ScriptError> {
    Ok(ScriptChunk {
        statements,
        consumed,
        delimiter,
    })
}

pub fn split_script(
    sql: &str,
    dialect: SqlDialect,
    delimiter: &str,
    at_end: bool,
) -> Result<ScriptChunk, ScriptError> {
    if let Some(language) = dialect.language() {
        return Ok(language.split_script(sql, at_end));
    }
    let mut delimiter = delimiter.to_owned();
    let mut statements = Vec::new();
    let mut position = 0;
    loop {
        let rest = &sql[position..];
        let scan = scan_script(rest, dialect, delimiter.as_bytes(), true);
        let held = |end: usize| !at_end && held(dialect, rest, end, scan.open_batch);
        let terminator = match dialect {
            SqlDialect::SqlServer => 0,
            _ => delimiter.len(),
        };
        let mut tokens = scan.tokens.iter().peekable();
        let mut start = 0;
        let mut push = |start: usize, end: usize, statements: &mut Vec<Range<usize>>| {
            let mut first = None;
            while let Some(token) = tokens.next_if(|token| token.start < end) {
                if token.start >= start {
                    first.get_or_insert(token.start);
                }
            }
            if let Some(first) = first {
                statements.push(trimmed(sql, position + first..position + end));
            }
        };
        for &end in scan.ends.iter().filter(|end| !held(**end)) {
            push(start, end - terminator, &mut statements);
            start = end;
        }
        let Some(directive) = scan.directive else {
            if !at_end {
                return chunk(statements, position + start, delimiter);
            }
            push(start, rest.len(), &mut statements);
            return chunk(statements, sql.len(), delimiter);
        };
        let line_end = match rest[directive..].find('\n') {
            Some(offset) => directive + offset,
            None if at_end => rest.len(),
            None => {
                return chunk(statements, position + start, delimiter);
            }
        };
        let argument = rest[directive + "DELIMITER".len()..line_end]
            .split_whitespace()
            .next();
        delimiter = match argument {
            Some(text) => text.to_owned(),
            None => {
                return Err(ScriptError {
                    offset: position + directive,
                    message: "DELIMITER needs a delimiter text.".into(),
                });
            }
        };
        position += (line_end + 1).min(rest.len());
    }
}
