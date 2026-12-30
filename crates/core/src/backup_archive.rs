use choscordb_driver_api::lowercase_hex;
use choscordb_export::Cancellation;
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;

const FORMAT: &str = "choscordb-backup";
const VERSION: u32 = 1;
const MAX_LINE_BYTES: u64 = 1024 * 1024 * 1024;
const NOT_A_BACKUP: &str = "This file is not a backup that ChoscorDB wrote.";
const DAMAGED: &str = "The backup file is cut or damaged. ChoscorDB did not use it.";

pub type Archived<T> = Result<T, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedObject {
    pub label: String,
    pub taken: Option<String>,
    pub create: Vec<String>,
    pub drop: Option<String>,
    pub has_rows: bool,
    pub count: Option<String>,
    pub after_rows: bool,
    pub belongs_to_table: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveHead {
    format: String,
    version: u32,
    pub product: String,
    pub scope: String,
    pub names_scope: bool,
    pub objects: Vec<ArchivedObject>,
}

impl ArchiveHead {
    pub fn new(product: &str, scope: String, names_scope: bool) -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            product: product.to_owned(),
            scope,
            names_scope,
            objects: Vec::new(),
        }
    }

    fn tables(&self) -> usize {
        self.objects.iter().filter(|item| item.has_rows).count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveLine {
    Rows { sql: String, rows: u64 },
    TableEnd { rows: u64 },
    End { tables: usize, sha256: String },
}

pub struct ArchiveWriter {
    file: GzEncoder<BufWriter<File>>,
    hash: Sha256,
    tables: usize,
}

fn failed(error: impl std::fmt::Display) -> String {
    format!("Could not write the backup file: {error}")
}

impl ArchiveWriter {
    pub fn create(path: &Path, head: &ArchiveHead) -> Archived<Self> {
        let file = File::create_new(path).map_err(failed)?;
        let mut writer = Self {
            file: GzEncoder::new(BufWriter::new(file), Compression::fast()),
            hash: Sha256::new(),
            tables: 0,
        };
        writer.line(head)?;
        Ok(writer)
    }

    fn line(&mut self, line: &impl Serialize) -> Archived<()> {
        let mut bytes = serde_json::to_vec(line).map_err(failed)?;
        bytes.push(b'\n');
        self.hash.update(&bytes);
        self.file.write_all(&bytes).map_err(failed)
    }

    pub fn rows(&mut self, sql: String, rows: u64) -> Archived<()> {
        self.line(&ArchiveLine::Rows { sql, rows })
    }

    pub fn end_table(&mut self, rows: u64) -> Archived<()> {
        self.tables += 1;
        self.line(&ArchiveLine::TableEnd { rows })
    }

    pub fn finish(mut self) -> Archived<()> {
        let end = ArchiveLine::End {
            tables: self.tables,
            sha256: lowercase_hex(&self.hash.clone().finalize()),
        };
        self.line(&end)?;
        let mut file = self.file.finish().map_err(failed)?;
        file.flush().map_err(failed)
    }
}

pub struct ArchiveReader {
    lines: BufReader<GzDecoder<BufReader<File>>>,
    hash: Sha256,
    tables: usize,
    rows: u64,
    pub head: ArchiveHead,
}

impl ArchiveReader {
    pub fn open(path: &Path) -> Archived<Self> {
        let file = File::open(path)
            .map_err(|error| format!("{} cannot be read: {error}", path.display()))?;
        let mut reader = Self {
            lines: BufReader::new(GzDecoder::new(BufReader::new(file))),
            hash: Sha256::new(),
            tables: 0,
            rows: 0,
            head: ArchiveHead::default(),
        };
        let first = reader.bytes().map_err(|_| NOT_A_BACKUP)?;
        let head: ArchiveHead = serde_json::from_slice(&first).map_err(|_| NOT_A_BACKUP)?;
        if head.format != FORMAT {
            return Err(NOT_A_BACKUP.to_owned());
        }
        if head.version != VERSION {
            return Err("A newer version of ChoscorDB wrote this backup. Update ChoscorDB.".into());
        }
        reader.hash.update(&first);
        reader.head = head;
        Ok(reader)
    }

    fn bytes(&mut self) -> Archived<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut line = self.lines.by_ref().take(MAX_LINE_BYTES);
        line.read_until(b'\n', &mut bytes).map_err(|_| DAMAGED)?;
        if bytes.last() == Some(&b'\n') {
            Ok(bytes)
        } else {
            Err(DAMAGED.to_owned())
        }
    }

    pub fn next_line(&mut self) -> Archived<ArchiveLine> {
        let bytes = self.bytes()?;
        let line: ArchiveLine = serde_json::from_slice(&bytes).map_err(|_| DAMAGED)?;
        match &line {
            ArchiveLine::Rows { rows, .. } => self.rows += rows,
            ArchiveLine::TableEnd { rows } => {
                if std::mem::take(&mut self.rows) != *rows {
                    return Err(DAMAGED.to_owned());
                }
                self.tables += 1;
            }
            ArchiveLine::End { tables, sha256 } => {
                let hash = lowercase_hex(&self.hash.clone().finalize());
                let whole = *sha256 == hash
                    && *tables == self.tables
                    && self.tables == self.head.tables()
                    && self.rows == 0;
                let mut rest = [0; 1];
                let extra = self.lines.read(&mut rest).map_err(|_| DAMAGED)?;
                if !whole || extra != 0 {
                    return Err(DAMAGED.to_owned());
                }
            }
        }
        self.hash.update(&bytes);
        Ok(line)
    }
}

pub fn check_archive(path: &Path, cancellation: &Cancellation) -> Archived<ArchiveHead> {
    let mut reader = ArchiveReader::open(path)?;
    while !cancellation.is_cancelled() {
        if matches!(reader.next_line()?, ArchiveLine::End { .. }) {
            break;
        }
    }
    Ok(reader.head)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(folder: &Path) -> std::path::PathBuf {
        let path = folder.join("shop.backup");
        let mut head = ArchiveHead::new("oracle", "SHOP".into(), false);
        head.objects.push(ArchivedObject {
            label: "ORDERS".into(),
            has_rows: true,
            ..Default::default()
        });
        let mut writer = ArchiveWriter::create(&path, &head).unwrap();
        writer.rows("INSERT 1".into(), 2).unwrap();
        writer.rows("INSERT 2\n".into(), 1).unwrap();
        writer.end_table(3).unwrap();
        writer.finish().unwrap();
        path
    }

    fn check(path: &Path) -> Archived<ArchiveHead> {
        check_archive(path, &Cancellation::default())
    }

    fn rewritten(path: &Path, change: impl Fn(&str) -> String) -> Archived<ArchiveHead> {
        let mut text = String::new();
        let file = BufReader::new(File::open(path).unwrap());
        GzDecoder::new(file).read_to_string(&mut text).unwrap();
        let changed = path.with_extension("changed");
        let mut file = GzEncoder::new(File::create(&changed).unwrap(), Compression::fast());
        file.write_all(change(&text).as_bytes()).unwrap();
        file.finish().unwrap();
        check(&changed)
    }

    #[test]
    fn a_whole_archive_gives_back_its_head_and_lines() {
        let folder = tempfile::tempdir().unwrap();
        let path = written(folder.path());
        assert_eq!(check(&path).unwrap().scope, "SHOP");
        let mut reader = ArchiveReader::open(&path).unwrap();
        let first = ArchiveLine::Rows {
            sql: "INSERT 1".into(),
            rows: 2,
        };
        assert_eq!(reader.next_line().unwrap(), first);
        assert!(ArchiveWriter::create(&path, &ArchiveHead::default()).is_err());
    }

    #[test]
    fn an_archive_that_is_cut_at_any_byte_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = written(folder.path());
        let bytes = std::fs::read(&path).unwrap();
        let cut = folder.path().join("cut");
        for length in 0..bytes.len() {
            std::fs::write(&cut, &bytes[..length]).unwrap();
            check(&cut).unwrap_err();
        }
        std::fs::write(&cut, b"SELECT 1;").unwrap();
        assert_eq!(check(&cut).unwrap_err(), NOT_A_BACKUP);
    }

    #[test]
    fn an_archive_with_a_changed_missing_or_extra_line_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = written(folder.path());
        assert!(rewritten(&path, str::to_owned).is_ok());
        let without = |line: usize| {
            move |text: &str| {
                let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
                lines.remove(line);
                lines.concat()
            }
        };
        for line in 0..5 {
            rewritten(&path, without(line)).unwrap_err();
        }
        let changes: [fn(&str) -> String; 4] = [
            |text| text.replace("INSERT 2", "DELETE 2"),
            |text| text.replace("SHOP", "SHAP"),
            |text| format!("{text}\n"),
            |text| text.replace("\"version\":1", "\"version\":2"),
        ];
        for change in changes {
            rewritten(&path, change).unwrap_err();
        }
    }
}
