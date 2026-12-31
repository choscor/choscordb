use crate::SqlDialect;
use crate::tsql::{BatchUnit, go_line};
use std::ops::Range;
#[derive(Debug)]
pub(crate) struct Token {
    pub(crate) word: String,
    pub(crate) start: usize,
    pub(crate) depth: usize,
}

pub(crate) fn scan(sql: &str, dialect: SqlDialect) -> (Vec<Token>, Vec<usize>, bool) {
    let scan = scan_script(sql, dialect, b";", false);
    (scan.tokens, scan.ends, scan.valid)
}

pub(crate) struct Scan {
    pub(crate) tokens: Vec<Token>,
    pub(crate) ends: Vec<usize>,
    pub(crate) valid: bool,
    pub(crate) directive: Option<usize>,
    pub(crate) open_batch: Option<usize>,
}

fn repeats_to_escape(close: u8, dialect: SqlDialect) -> bool {
    close != b']' || dialect == SqlDialect::SqlServer
}

pub(crate) fn scan_script(
    sql: &str,
    dialect: SqlDialect,
    delimiter: &[u8],
    stop_at_directive: bool,
) -> Scan {
    let mode = dialect.mysql_mode();
    let mysql = mode.is_some();
    let oracle = dialect == SqlDialect::Oracle;
    let standard = dialect == SqlDialect::Standard;
    let tsql = dialect == SqlDialect::SqlServer;
    let custom = delimiter != b";";
    let b = sql.as_bytes();
    let (mut i, mut depth) = (0, 0usize);
    let (mut tokens, mut ends): (Vec<Token>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut valid = true;
    let mut block = StatementBlock::of(dialect);
    let mut plsql = PlsqlUnit::default();
    let mut batch = BatchUnit::default();
    while i < b.len() {
        let start = i;
        if custom && b[i..].starts_with(delimiter) {
            i += delimiter.len();
            ends.push(i);
        } else if (b[i..].starts_with(b"--")
            && (!mysql || b.get(i + 2).is_some_and(|c| c.is_ascii_whitespace())))
            || dialect.hash_comment(b, i)
        {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i..].starts_with(b"/*") {
            if mysql
                && (b[i..].starts_with(b"/*!")
                    || (mode.is_some_and(|mode| mode.mariadb) && b[i..].starts_with(b"/*M!")))
            {
                valid = false;
                tokens.push(Token {
                    word: String::new(),
                    start,
                    depth,
                });
            }
            i += 2;
            let mut nesting = 1;
            while i < b.len() && nesting > 0 {
                if dialect.nested_comments() && b[i..].starts_with(b"/*") {
                    nesting += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    nesting -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            valid &= nesting == 0;
        } else if let Some(open) = oracle.then(|| q_quote_open(b, i)).flatten() {
            match q_quote_end(sql, open) {
                Some(end) => i = end,
                None => {
                    valid = false;
                    i = b.len();
                }
            }
        } else if matches!(b[i], b'\'' | b'"')
            || (!oracle && !tsql && b[i] == b'`')
            || ((standard || tsql) && b[i] == b'[')
        {
            let close = if b[i] == b'[' { b']' } else { b[i] };
            let escape = dialect.backslash_escapes(b, i);
            i += 1;
            let mut closed = false;
            while i < b.len() {
                if escape && b[i] == b'\\' {
                    i = (i + 2).min(b.len());
                } else if b[i] == close {
                    i += 1;
                    if b.get(i) == Some(&close) && repeats_to_escape(close, dialect) {
                        i += 1;
                    } else {
                        closed = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            valid &= closed;
        } else if dialect.dollar_quotes() && b[i] == b'$' && {
            let mut j = i + 1;
            if j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'_') {
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
            }
            j < b.len() && b[j] == b'$'
        } {
            let mut j = i + 1;
            while b[j] != b'$' {
                j += 1;
            }
            let delimiter = &sql[i..=j];
            if let Some(offset) = sql[j + 1..].find(delimiter) {
                i = j + 1 + offset + delimiter.len();
            } else {
                valid = false;
                i = b.len();
            }
        } else if let Some(line) = tsql.then(|| go_line(b, i)).flatten() {
            valid &= depth == 0;
            depth = 0;
            if line.repeats == Some(1) {
                ends.push(start);
            } else {
                ends.truncate(batch.first_end);
            }
            i = line.end;
            ends.push(i);
            batch = BatchUnit::after(i, ends.len());
        } else if b[i].is_ascii_alphabetic()
            || b[i] == b'_'
            || (tsql && (matches!(b[i], b'@' | b'#') || b[i] >= 128))
        {
            i += 1;
            while i < b.len()
                && (b[i].is_ascii_alphanumeric()
                    || b[i] == b'_'
                    || b[i] == b'$'
                    || b[i] >= 128
                    || (oracle && b[i] == b'#')
                    || (tsql && matches!(b[i], b'@' | b'#')))
            {
                i += 1;
            }
            let word = sql[start..i].to_ascii_uppercase();
            let first = tokens
                .last()
                .is_none_or(|last| ends.last().is_some_and(|end| last.start < *end));
            if stop_at_directive && mysql && first && word == "DELIMITER" {
                return Scan {
                    tokens,
                    ends,
                    valid,
                    directive: Some(start),
                    open_batch: None,
                };
            }
            if oracle {
                plsql.word(&word, first);
            } else if tsql {
                batch.word(&word, first);
            } else {
                block.word(&word, first, depth);
            }
            tokens.push(Token { word, start, depth });
        } else {
            match b[i] {
                b'(' => depth += 1,
                b')' => {
                    tokens.push(Token {
                        word: ")".into(),
                        start,
                        depth,
                    });
                    valid &= depth > 0;
                    depth = depth.saturating_sub(1);
                }
                b';' if oracle => {
                    if depth == 0 && !plsql.active {
                        ends.push(i + 1);
                    }
                }
                b';' if tsql => {
                    if depth == 0 && !batch.whole {
                        ends.push(i + 1);
                    }
                }
                b';' if depth == 0 && !custom && block.statement_end() => ends.push(i + 1),
                b'/' if oracle && slash_line(b, i) => {
                    ends.push(i + 1);
                    valid &= depth == 0;
                    depth = 0;
                    plsql = PlsqlUnit::default();
                }
                _ => {}
            }
            i += 1;
        }
    }
    Scan {
        tokens,
        ends,
        valid: valid && depth == 0,
        directive: None,
        open_batch: (tsql && batch.held(b.len())).then_some(batch.start),
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CqlBatch {
    #[default]
    Outside,
    Begun,
    Open,
    Applying,
}

impl CqlBatch {
    fn word(self, word: &str, first: bool) -> Self {
        match (self, word) {
            (_, "BEGIN") if first => Self::Begun,
            (Self::Begun, "UNLOGGED" | "COUNTER") => Self::Begun,
            (Self::Begun, "BATCH") => Self::Open,
            (Self::Open | Self::Applying, "APPLY") => Self::Applying,
            (Self::Open, _) => Self::Open,
            (Self::Applying, "BATCH") => Self::Outside,
            (Self::Applying, _) => Self::Open,
            _ => Self::Outside,
        }
    }

    fn holds(self) -> bool {
        matches!(self, Self::Open | Self::Applying)
    }
}

enum StatementBlock {
    CqlBatch(CqlBatch),
    Trigger(TriggerBlock),
}

impl StatementBlock {
    fn of(dialect: SqlDialect) -> Self {
        if dialect == SqlDialect::Cql {
            Self::CqlBatch(CqlBatch::default())
        } else {
            Self::Trigger(TriggerBlock::default())
        }
    }

    fn word(&mut self, word: &str, first: bool, paren_depth: usize) {
        match self {
            Self::CqlBatch(batch) => *batch = batch.word(word, first),
            Self::Trigger(trigger) => trigger.word(word, first, paren_depth),
        }
    }

    fn statement_end(&mut self) -> bool {
        match self {
            Self::CqlBatch(batch) => !batch.holds(),
            Self::Trigger(trigger) => trigger.statement_end(),
        }
    }
}

#[derive(Default)]
struct TriggerBlock {
    prefix: bool,
    definer: bool,
    active: bool,
    depth: usize,
    after_end: bool,
}

impl TriggerBlock {
    fn word(&mut self, word: &str, first: bool, paren_depth: usize) {
        if first {
            *self = Self {
                prefix: word == "CREATE",
                ..Self::default()
            };
            return;
        }
        if self.prefix {
            match word {
                "TRIGGER" if paren_depth == 0 => {
                    self.prefix = false;
                    self.active = true;
                }
                "DEFINER" => self.definer = true,
                "OR" | "REPLACE" | "TEMP" | "TEMPORARY" | "CONSTRAINT" | "CURRENT_USER" => {}
                _ if self.definer => {}
                _ => self.prefix = false,
            }
            return;
        }
        if !self.active {
            return;
        }
        let after_end = std::mem::take(&mut self.after_end);
        match word {
            "IF" | "LOOP" | "WHILE" | "REPEAT" if after_end => self.depth += 1,
            "CASE" if after_end => {}
            "BEGIN" | "CASE" => self.depth += 1,
            "END" if self.depth > 0 => {
                self.depth -= 1;
                self.after_end = true;
            }
            _ => {}
        }
    }

    fn statement_end(&mut self) -> bool {
        self.after_end = false;
        self.depth == 0
    }
}

pub(crate) fn q_quote_open(b: &[u8], i: usize) -> Option<usize> {
    if i > 0 && (b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'_' | b'$' | b'#')) {
        return None;
    }
    let q = if matches!(b[i], b'n' | b'N') {
        i + 1
    } else {
        i
    };
    (matches!(b.get(q), Some(b'q' | b'Q')) && b.get(q + 1) == Some(&b'\'')).then_some(q + 2)
}

pub(crate) fn q_quote_end(sql: &str, open: usize) -> Option<usize> {
    let opening = sql.get(open..)?.chars().next()?;
    if opening.is_whitespace() {
        return None;
    }
    let closing = match opening {
        '[' => ']',
        '{' => '}',
        '(' => ')',
        '<' => '>',
        other => other,
    };
    let body = open + opening.len_utf8();
    let mut terminator = [0u8; 5];
    let length = closing.encode_utf8(&mut terminator).len();
    terminator[length] = b'\'';
    let terminator = &terminator[..=length];
    let found = sql.as_bytes()[body..]
        .windows(terminator.len())
        .position(|window| window == terminator)?;
    Some(body + found + terminator.len())
}

pub(crate) fn slash_line(b: &[u8], i: usize) -> bool {
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r');
    b[..i]
        .iter()
        .rev()
        .take_while(|byte| **byte != b'\n')
        .all(blank)
        && b[i + 1..]
            .iter()
            .take_while(|byte| **byte != b'\n')
            .all(blank)
}

#[derive(Default)]
pub(crate) struct PlsqlUnit {
    create: bool,
    pub(crate) active: bool,
}

impl PlsqlUnit {
    pub(crate) fn word(&mut self, word: &str, first: bool) {
        if first {
            *self = Self {
                create: word == "CREATE",
                active: matches!(word, "BEGIN" | "DECLARE"),
            };
            return;
        }
        if !self.create {
            return;
        }
        match word {
            "OR" | "REPLACE" | "EDITIONABLE" | "NONEDITIONABLE" => {}
            "PROCEDURE" | "FUNCTION" | "PACKAGE" | "TRIGGER" | "TYPE" | "LIBRARY" => {
                self.create = false;
                self.active = true;
            }
            _ => self.create = false,
        }
    }
}

pub fn leading_word(sql: &str, dialect: SqlDialect) -> Option<String> {
    scan(sql, dialect)
        .0
        .into_iter()
        .next()
        .map(|token| token.word)
}

pub(crate) fn tokens_in(tokens: &[Token], range: Range<usize>) -> &[Token] {
    let first = tokens.partition_point(|token| token.start < range.start);
    let end = tokens.partition_point(|token| token.start < range.end);
    tokens.get(first..end).unwrap_or_default()
}

pub fn statement_ranges(sql: &str, dialect: SqlDialect) -> Vec<Range<usize>> {
    if let Some(language) = dialect.language() {
        return language.statement_ranges(sql);
    }
    let (tokens, mut ends, _) = scan(sql, dialect);
    if ends.last().copied() != Some(sql.len()) {
        ends.push(sql.len());
    }
    let mut start = 0;
    let mut ranges = Vec::new();
    for end in ends {
        let text = &sql[start..end];
        let left = start + text.len() - text.trim_start().len();
        let right = end - (text.len() - text.trim_end().len());
        if !tokens_in(&tokens, left..right).is_empty() {
            ranges.push(left..right);
        }
        start = end;
    }
    ranges
}
