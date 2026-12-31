use choscordb_sql_language::{SqlDialect, split_script};
use std::path::PathBuf;

pub const SQL_FILE_READ_BYTES: usize = 1 << 20;
pub const MAX_SQL_FILE_STATEMENT_BYTES: usize = 64 << 20;
pub const MAX_SQL_FILE_ERRORS: usize = 100;
pub const SQL_FILE_PROGRESS_STATEMENTS: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqlFileMode {
    StopOnError,
    ContinueOnError,
    Transaction,
}

impl SqlFileMode {
    pub const ALL: [Self; 3] = [Self::StopOnError, Self::ContinueOnError, Self::Transaction];
    pub fn available(dialect: SqlDialect) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(move |mode| *mode != Self::Transaction || dialect.has_transactions())
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::StopOnError => "stop",
            Self::ContinueOnError => "continue",
            Self::Transaction => "transaction",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::StopOnError => "Stop at the first error",
            Self::ContinueOnError => "Continue after errors",
            Self::Transaction => "Run in one transaction and roll back on error",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.code() == code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlFileRun {
    pub file: PathBuf,
    pub dialect: SqlDialect,
    pub mode: SqlFileMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlFileStatement {
    pub line: u64,
    pub sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlFileError {
    pub line: u64,
    pub message: String,
}

pub struct SqlFileSplitter {
    dialect: SqlDialect,
    pending: Vec<u8>,
    delimiter: String,
    line: u64,
    started: bool,
}

fn lines(text: &str) -> u64 {
    text.bytes().filter(|byte| *byte == b'\n').count() as u64
}

impl SqlFileSplitter {
    pub fn new(dialect: SqlDialect) -> Self {
        Self {
            dialect,
            pending: Vec::new(),
            delimiter: ";".into(),
            line: 1,
            started: false,
        }
    }

    pub fn push(
        &mut self,
        bytes: &[u8],
        at_end: bool,
    ) -> Result<Vec<SqlFileStatement>, SqlFileError> {
        self.pending.extend_from_slice(bytes);
        if !self.started && (self.pending.len() >= 3 || at_end) {
            self.started = true;
            if self.pending.starts_with(b"\xef\xbb\xbf") {
                self.pending.drain(..3);
            }
        }
        let text = match std::str::from_utf8(&self.pending) {
            Ok(text) => text,
            Err(error) if error.error_len().is_none() && !at_end => {
                std::str::from_utf8(&self.pending[..error.valid_up_to()]).map_err(|_| {
                    SqlFileError {
                        line: self.line,
                        message: "The file is not UTF-8 text.".into(),
                    }
                })?
            }
            Err(error) => {
                let valid = String::from_utf8_lossy(&self.pending[..error.valid_up_to()]);
                return Err(SqlFileError {
                    line: self.line + lines(&valid),
                    message: "The file is not UTF-8 text.".into(),
                });
            }
        };
        let complete = at_end && text.len() == self.pending.len();
        let chunk =
            split_script(text, self.dialect, &self.delimiter, complete).map_err(|error| {
                SqlFileError {
                    line: self.line + lines(&text[..error.offset]),
                    message: error.message,
                }
            })?;
        let mut statements = Vec::with_capacity(chunk.statements.len());
        let (mut counted, mut line) = (0, self.line);
        for range in chunk.statements {
            line += lines(&text[counted..range.start]);
            counted = range.start;
            statements.push(SqlFileStatement {
                line,
                sql: text[range].to_owned(),
            });
        }
        self.line = line + lines(&text[counted..chunk.consumed]);
        self.delimiter = chunk.delimiter;
        self.pending.drain(..chunk.consumed);
        if self.pending.len() > MAX_SQL_FILE_STATEMENT_BYTES {
            return Err(SqlFileError {
                line: self.line,
                message: format!(
                    "A statement is larger than {} MiB.",
                    MAX_SQL_FILE_STATEMENT_BYTES >> 20
                ),
            });
        }
        Ok(statements)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlFileReport {
    pub failed: bool,
    pub message: String,
}

fn count(statements: u64) -> String {
    match statements {
        1 => "1 statement".into(),
        _ => format!("{statements} statements"),
    }
}

pub fn sql_file_progress(statements: u64, read: u64, total: u64) -> SqlFileReport {
    let percent = match total {
        0 => 100,
        _ => u128::from(read.min(total)) * 100 / u128::from(total),
    };
    SqlFileReport {
        failed: false,
        message: format!("Ran {}. Read {percent}% of the file.", count(statements)),
    }
}

pub fn sql_file_result(statements: u64, failed: u64) -> SqlFileReport {
    let ran = format!("Ran {}.", count(statements));
    SqlFileReport {
        failed: failed > 0,
        message: match failed {
            0 => ran,
            _ => format!("{ran} {} failed.", count(failed)),
        },
    }
}

pub fn sql_file_failure(statements: u64, error: &str) -> SqlFileReport {
    SqlFileReport {
        failed: true,
        message: format!("Ran {}. {error}", count(statements)),
    }
}
