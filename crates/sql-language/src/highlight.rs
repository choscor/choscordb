use crate::SqlDialect;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    Keyword,
    String,
    Identifier,
    Comment,
    Number,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    pub range: Range<usize>,
    pub kind: HighlightKind,
}

const KEYWORDS: &[&str] = &[
    "ALTER",
    "AS",
    "BIGINT",
    "BOOLEAN",
    "CHECK",
    "CONSTRAINT",
    "CREATE",
    "DEFAULT",
    "DELETE",
    "DROP",
    "FALSE",
    "FOREIGN",
    "FROM",
    "INDEX",
    "INSERT",
    "INTEGER",
    "INTO",
    "KEY",
    "NOT",
    "NULL",
    "ON",
    "PRIMARY",
    "REFERENCES",
    "SELECT",
    "TABLE",
    "TEXT",
    "TIMESTAMP",
    "TRUE",
    "UNIQUE",
    "UPDATE",
    "VIEW",
    "WHERE",
];

fn word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

fn quoted_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while let Some(offset) = bytes[i..].iter().position(|&byte| byte == quote) {
        i += offset + 1;
        if bytes.get(i) != Some(&quote) {
            return i;
        }
        i += 1;
    }
    bytes.len()
}

pub fn highlight(sql: &str, dialect: SqlDialect) -> Vec<HighlightSpan> {
    if let Some(language) = dialect.language() {
        return language.highlight(sql);
    }
    let bytes = sql.as_bytes();
    let mut spans = Vec::new();
    let mut push = |range: Range<usize>, kind| spans.push(HighlightSpan { range, kind });
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let next = bytes.get(i + 1).copied();
        if bytes[i] == b'-' && next == Some(b'-') {
            i = sql[i..].find('\n').map_or(bytes.len(), |end| i + end);
            push(start..i, HighlightKind::Comment);
        } else if bytes[i] == b'/' && next == Some(b'*') {
            i = sql[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |end| i + 2 + end + 2);
            push(start..i, HighlightKind::Comment);
        } else if let quote @ (b'\'' | b'"' | b'`') = bytes[i] {
            i = quoted_end(bytes, i, quote);
            let kind = if quote == b'\'' {
                HighlightKind::String
            } else {
                HighlightKind::Identifier
            };
            push(start..i, kind);
        } else if word_byte(bytes[i]) {
            while i < bytes.len() && word_byte(bytes[i]) {
                i += 1;
            }
            let word = &sql[start..i];
            if word.bytes().all(|byte| byte.is_ascii_digit()) {
                let fraction =
                    bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
                if fraction {
                    let end = i + 1 + bytes[i + 1..].iter().take_while(|b| word_byte(**b)).count();
                    if sql[i + 1..end].bytes().all(|byte| byte.is_ascii_digit()) {
                        i = end;
                    }
                }
                push(start..i, HighlightKind::Number);
            } else if KEYWORDS
                .iter()
                .any(|keyword| keyword.eq_ignore_ascii_case(word))
            {
                push(start..i, HighlightKind::Keyword);
            }
        } else {
            i += sql[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    spans
}
