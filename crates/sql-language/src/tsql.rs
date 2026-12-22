use std::ops::Range;

pub const MAX_BATCH_REPEATS: u32 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TsqlBatch {
    pub range: Range<usize>,
    pub repeats: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GoLine {
    pub(crate) end: usize,
    pub(crate) repeats: Option<u32>,
}

fn blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r')
}

pub(crate) fn go_line(b: &[u8], start: usize) -> Option<GoLine> {
    if !b.get(start..start + 2)?.eq_ignore_ascii_case(b"GO")
        || !b[..start]
            .iter()
            .rev()
            .take_while(|byte| **byte != b'\n')
            .all(|byte| blank(*byte))
    {
        return None;
    }
    let end = b[start..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(b.len(), |offset| start + offset);
    let line = &b[start + 2..end];
    let line = match line.windows(2).position(|pair| pair == b"--") {
        Some(comment) => &line[..comment],
        None => line,
    };
    let argument = line.trim_ascii();
    let argument = argument
        .strip_suffix(b";")
        .unwrap_or(argument)
        .trim_ascii_end();
    if argument.is_empty() {
        return Some(GoLine {
            end,
            repeats: Some(1),
        });
    }
    if !line.first().is_some_and(|byte| blank(*byte)) || !argument.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(GoLine {
        end,
        repeats: std::str::from_utf8(argument)
            .ok()
            .and_then(|digits| digits.parse().ok())
            .filter(|count| *count <= MAX_BATCH_REPEATS),
    })
}

pub(crate) fn without_repeat(sql: &str) -> &str {
    let text = sql.trim_end();
    let line = text.rfind('\n').map_or(0, |index| index + 1);
    let start = line + (text.len() - line) - text[line..].trim_start().len();
    match go_line(text.as_bytes(), start) {
        Some(_) => &text[..start],
        None => sql,
    }
}

const MAX_HELD_BATCH_BYTES: usize = 1 << 20;

#[derive(Default)]
pub(crate) struct BatchUnit {
    pub(crate) start: usize,
    pub(crate) first_end: usize,
    pub(crate) whole: bool,
    module: bool,
    begin: bool,
}

impl BatchUnit {
    pub(crate) fn after(start: usize, first_end: usize) -> Self {
        Self {
            start,
            first_end,
            ..Self::default()
        }
    }

    pub(crate) fn word(&mut self, word: &str, first: bool) {
        if std::mem::take(&mut self.begin) {
            self.whole |= !matches!(word, "TRAN" | "TRANSACTION" | "DISTRIBUTED");
        }
        if first {
            self.module = matches!(word, "CREATE" | "ALTER");
            self.whole |= matches!(word, "IF" | "WHILE" | "DECLARE");
        }
        match word {
            "DECLARE" => self.whole = true,
            "BEGIN" => self.begin = true,
            "CREATE" | "OR" | "ALTER" => {}
            "PROC" | "PROCEDURE" | "FUNCTION" | "TRIGGER" => self.whole |= self.module,
            _ => self.module = false,
        }
    }

    pub(crate) fn held(&self, length: usize) -> bool {
        length - self.start <= MAX_HELD_BATCH_BYTES
    }
}

fn skip_quoted(b: &[u8], mut i: usize) -> usize {
    let close = if b[i] == b'[' { b']' } else { b[i] };
    i += 1;
    while i < b.len() {
        if b[i] == close {
            if b.get(i + 1) != Some(&close) {
                return i + 1;
            }
            i += 1;
        }
        i += 1;
    }
    b.len()
}

fn skip_comment(b: &[u8], mut i: usize) -> usize {
    let mut nesting = 1;
    i += 2;
    while i < b.len() && nesting > 0 {
        if b[i..].starts_with(b"/*") {
            nesting += 1;
            i += 2;
        } else if b[i..].starts_with(b"*/") {
            nesting -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    i
}

pub fn tsql_batches(sql: &str) -> Result<Vec<TsqlBatch>, String> {
    let b = sql.as_bytes();
    let mut batches = Vec::new();
    let (mut i, mut start) = (0, 0);
    let mut code = false;
    let mut push = |start: usize, end: usize, repeats: u32, code: bool| {
        if code {
            batches.push(TsqlBatch {
                range: start..end,
                repeats,
            });
        }
    };
    while i < b.len() {
        match b[i] {
            b'\'' | b'"' | b'[' => {
                i = skip_quoted(b, i);
                code = true;
            }
            b'-' if b[i..].starts_with(b"--") => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b[i..].starts_with(b"/*") => i = skip_comment(b, i),
            b'g' | b'G' => match go_line(b, i) {
                Some(line) => {
                    let repeats = line.repeats.ok_or_else(|| {
                        format!("GO accepts a count from 0 to {MAX_BATCH_REPEATS}.")
                    })?;
                    push(start, i, repeats, code);
                    i = line.end;
                    start = i;
                    code = false;
                }
                None => {
                    code = true;
                    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                        i += 1;
                    }
                }
            },
            byte => {
                code |= !byte.is_ascii_whitespace() && byte != b';';
                i += 1;
                if byte.is_ascii_alphabetic() {
                    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                        i += 1;
                    }
                }
            }
        }
    }
    push(start, b.len(), 1, code);
    Ok(batches)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sql: &str) -> Vec<(&str, u32)> {
        tsql_batches(sql)
            .unwrap()
            .into_iter()
            .map(|batch| (sql[batch.range].trim(), batch.repeats))
            .collect()
    }

    #[test]
    fn go_lines_split_batches_and_carry_a_count() {
        assert_eq!(
            texts("SELECT 1\nGO\n  select 2;\n go 3 -- again\nSELECT 3\ngo;\n"),
            [("SELECT 1", 1), ("select 2;", 3), ("SELECT 3", 1)]
        );
        assert_eq!(texts("GO\n\n-- only a comment\nGO\n;"), []);
    }

    #[test]
    fn go_inside_text_or_names_is_not_a_separator() {
        for sql in [
            "SELECT 'a\nGO\nb'",
            "SELECT 1 AS [a\nGO\nb]",
            "/* a /*\nGO\n*/ GO\nGO\n*/ SELECT 1",
            "SELECT 1 AS go",
            "SELECT\ngo_live FROM t",
            "SELECT\nGO + 1 FROM t",
            "SELECT 1 -- \rGO",
        ] {
            assert_eq!(texts(sql), [(sql.trim(), 1)], "{sql:?}");
        }
    }

    #[test]
    fn a_count_above_the_limit_is_an_error() {
        assert!(tsql_batches("SELECT 1\nGO 1000").is_ok());
        assert!(tsql_batches("SELECT 1\nGO 1001").is_err());
        assert!(tsql_batches("SELECT 1\nGO 99999999999").is_err());
    }
}
