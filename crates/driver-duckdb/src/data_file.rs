use crate::catalog::required;
use crate::error::invalid;
use crate::object::{DuckDbObject, Entity, qualified};
use crate::session::Db;
use choscordb_driver_api::{
    DataFileFormat, DriverError, ErrorKind, ObjectId, Result, TableRef, data_file_table,
};
use std::io::Read;
use std::path::Path;

const SCHEMA: &str = "main";
const FULL_SCAN_BYTES: u64 = 32 * 1024 * 1024;
const FULL_SCAN_COMPRESSED_BYTES: u64 = 4 * 1024 * 1024;
const NOT_SEEN: &str = "(empty)";
const NO_PARQUET_MARK: &str = "No magic bytes found";
const NO_COLUMNS_FOUND: &str = "not possible to automatically detect the CSV";
const NOT_UTF8: &str = "not utf-8 encoded";
const UTF16_MARKS: [[u8; 2]; 2] = [[0xFF, 0xFE], [0xFE, 0xFF]];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Database,
    DataFile,
}

impl Access {
    pub(crate) fn require_write(self) -> Result<()> {
        match self {
            Self::Database => Ok(()),
            Self::DataFile => Err(DriverError::new(
                ErrorKind::Unsupported,
                "ChoscorDB only reads a data file. To change data or create tables, use a DuckDB database.",
            )),
        }
    }

    pub(crate) fn require_backup(self) -> Result<()> {
        match self {
            Self::Database => Ok(()),
            Self::DataFile => Err(DriverError::new(
                ErrorKind::Unsupported,
                "ChoscorDB does not change a data file. To keep a backup, copy the file.",
            )),
        }
    }

    pub(crate) fn require_database(self) -> Result<()> {
        match self {
            Self::Database => Ok(()),
            Self::DataFile => Err(DriverError::new(
                ErrorKind::Unsupported,
                "A data file has no other databases. Open another file from the File menu.",
            )),
        }
    }
}

fn table(path: &Path) -> Result<TableRef> {
    data_file_table(path)
        .map(|name| TableRef::new(SCHEMA, name))
        .ok_or_else(|| invalid("Choose a CSV or Parquet file."))
}

pub struct DataFileView {
    pub id: ObjectId,
    pub qualified_name: String,
}

pub fn data_file_view(path: &Path) -> Result<DataFileView> {
    let table = table(path)?;
    Ok(DataFileView {
        qualified_name: qualified(&table),
        id: DuckDbObject::Entity(Entity::View, table).id(),
    })
}

fn unreadable(path: &Path, reason: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Io,
        format!("Cannot read {}: {reason}", path.display()),
    )
}

pub(crate) fn require(path: &Path) -> Result<()> {
    let metadata = std::fs::metadata(path).map_err(|error| unreadable(path, &error.to_string()))?;
    if !metadata.is_file() {
        return Err(unreadable(path, "it is not a file."));
    }
    Ok(())
}

fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn one_file(path: &str) -> String {
    let mut pattern = String::with_capacity(path.len());
    for character in path.chars() {
        match character {
            '*' | '?' | '[' => pattern.extend(['[', character, ']']),
            _ => pattern.push(character),
        }
    }
    literal(&pattern)
}

struct Csv<'a> {
    file: &'a str,
    encoding: &'static str,
    full_scan: bool,
}

struct Shape {
    delimiter: String,
    quote: String,
    escape: String,
    comment: String,
    skipped: u64,
    header: bool,
    date: Option<String>,
    timestamp: Option<String>,
    columns: Vec<(String, String)>,
    padded: bool,
}

impl Csv<'_> {
    fn sniff(&self, db: &Db, padded: bool) -> Result<Shape> {
        let sample = if self.full_scan {
            ", sample_size = -1"
        } else {
            ""
        };
        let padding = if padded { ", null_padding = true" } else { "" };
        let rows = db.rows(
            &format!(
                "SELECT Delimiter, Quote, Escape, Comment, SkipRows, HasHeader, DateFormat, TimestampFormat, unnest(Columns, recursive := true) FROM sniff_csv({}, encoding = {}{sample}{padding})",
                self.file,
                literal(self.encoding)
            ),
            &[],
        )?;
        let mut shape: Option<Shape> = None;
        for row in rows {
            let mut values = row.into_iter();
            let (delimiter, quote, escape, comment) = (
                required(values.next())?,
                required(values.next())?,
                required(values.next())?,
                required(values.next())?,
            );
            let skipped = required(values.next())?
                .parse()
                .map_err(|_| invalid("DuckDB did not describe the rows of the file."))?;
            let header = required(values.next())? == "true";
            let (date, timestamp) = (values.next().flatten(), values.next().flatten());
            let column = (required(values.next())?, required(values.next())?);
            shape
                .get_or_insert_with(|| Shape {
                    delimiter,
                    quote,
                    escape,
                    comment,
                    skipped,
                    header,
                    date,
                    timestamp,
                    columns: Vec::new(),
                    padded,
                })
                .columns
                .push(column);
        }
        shape.ok_or_else(|| invalid("The file has no columns."))
    }

    fn shape(&self, db: &Db) -> Result<Shape> {
        let strict = self.sniff(db, false)?;
        let lost_header = strict.skipped > 0 && !strict.header;
        if !lost_header && strict.columns.len() > 1 {
            return Ok(strict);
        }
        let padded = self.sniff(db, true)?;
        let joined_header = strict.columns.len() == 1
            && padded.columns.len() > 1
            && strict
                .columns
                .iter()
                .any(|(name, _)| name.contains(&padded.delimiter));
        Ok(if lost_header || joined_header {
            padded
        } else {
            strict
        })
    }

    fn reader(&self, shape: &Shape) -> String {
        let seen = |text: &str| if text == NOT_SEEN { "" } else { text }.to_owned();
        let quoting = |text: &str| {
            if text == NOT_SEEN && !self.full_scan {
                "\"".to_owned()
            } else {
                seen(text)
            }
        };
        let columns = shape
            .columns
            .iter()
            .map(|(name, kind)| format!("{}: {}", literal(name), literal(kind)))
            .collect::<Vec<_>>()
            .join(", ");
        let mut sql = format!(
            "read_csv({}, auto_detect = false, encoding = {}, delim = {}, quote = {}, escape = {}, comment = {}, skip = {}, header = {}, columns = {{{columns}}}",
            self.file,
            literal(self.encoding),
            literal(&seen(&shape.delimiter)),
            literal(&quoting(&shape.quote)),
            literal(&quoting(&shape.escape)),
            literal(&seen(&shape.comment)),
            shape.skipped,
            shape.header,
        );
        for (option, value) in [
            ("dateformat", &shape.date),
            ("timestampformat", &shape.timestamp),
        ] {
            if let Some(value) = value {
                sql.push_str(&format!(", {option} = {}", literal(value)));
            }
        }
        if shape.padded {
            sql.push_str(", null_padding = true, parallel = false");
        }
        sql.push(')');
        sql
    }
}

fn starts_as_utf16(path: &Path) -> Result<bool> {
    let mut start = Vec::with_capacity(2);
    std::fs::File::open(path)
        .and_then(|file| file.take(2).read_to_end(&mut start))
        .map_err(|error| unreadable(path, &error.to_string()))?;
    Ok(UTF16_MARKS.iter().any(|mark| start == mark))
}

fn skipped_lines(path: &Path, lines: u64) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if lines == 1 {
        format!("The first line of {name} is not shown, because it does not match the columns.")
    } else {
        format!(
            "The first {lines} lines of {name} are not shown, because they do not match the columns."
        )
    }
}

fn csv_reader(db: &Db, path: &Path, file: &str, compressed: bool) -> Result<(String, Vec<String>)> {
    let bytes = std::fs::metadata(path)
        .map_err(|error| unreadable(path, &error.to_string()))?
        .len();
    let limit = if compressed {
        FULL_SCAN_COMPRESSED_BYTES
    } else {
        FULL_SCAN_BYTES
    };
    let mut csv = Csv {
        file,
        encoding: if starts_as_utf16(path)? {
            "utf-16"
        } else {
            "utf-8"
        },
        full_scan: bytes <= limit,
    };
    let shape = match csv.shape(db) {
        Err(error) if error.message.contains(NOT_UTF8) => {
            csv.encoding = "latin-1";
            csv.shape(db)?
        }
        shape => shape?,
    };
    let notices = (shape.skipped > 0)
        .then(|| skipped_lines(path, shape.skipped))
        .into_iter()
        .collect();
    Ok((csv.reader(&shape), notices))
}

fn without_statement(error: DriverError) -> DriverError {
    if error.message.contains(NO_COLUMNS_FOUND) {
        return invalid("The lines of the file do not form columns. It may not be a CSV file.");
    }
    if error.message.contains(NO_PARQUET_MARK) {
        return invalid("It is damaged or not a Parquet file.");
    }
    let reason = error
        .message
        .split_once("\nLINE ")
        .map_or(error.message.as_str(), |(reason, _)| reason);
    let reason = reason
        .split_once(" Error: ")
        .map_or(reason, |(_, reason)| reason);
    DriverError::new(error.kind, reason.trim_end())
}

pub(crate) fn show(db: &mut Db, path: &Path, format: DataFileFormat) -> Result<Vec<String>> {
    create_view(db, path, format).map_err(without_statement)
}

fn create_view(db: &mut Db, path: &Path, format: DataFileFormat) -> Result<Vec<String>> {
    let text = path
        .to_str()
        .ok_or_else(|| invalid("The path of the data file is not valid Unicode."))?;
    let table = table(path)?;
    let file = one_file(text);
    let (reader, notices) = match format {
        DataFileFormat::Parquet => (format!("read_parquet({file})"), Vec::new()),
        DataFileFormat::Csv { compressed } => csv_reader(db, path, &file, compressed)?,
    };
    db.run(&format!(
        "CREATE VIEW {} AS SELECT * FROM {reader}",
        qualified(&table)
    ))?;
    Ok(notices)
}
