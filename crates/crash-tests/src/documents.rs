use crate::random::Random;
use choscordb_core::{
    CsvOptions, ExportFormat, SqlDialect, import_saved_sql_files, write_cell_file,
    write_sql_document,
};
use choscordb_driver_api::{Column, Result as DriverResult, ResultPage, Value};
use choscordb_export::{Cancellation, ExportSource, FileSink, Limits, export};
use choscordb_pins::{PinRecord, PinStore};
use choscordb_update::UpdatePreferenceStore;
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

const PAGE_ROWS: usize = 40;
pub const SAVED_FOLDER: &str = "sql";
const SOURCE_FOLDER: &str = "source";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SqlFile,
    CellFile,
    Pins,
    UpdateConsent,
    Import,
    Csv,
    Json,
    JsonLines,
    Sql,
    Xlsx,
}

pub const KINDS: [Kind; 10] = [
    Kind::SqlFile,
    Kind::CellFile,
    Kind::Pins,
    Kind::UpdateConsent,
    Kind::Import,
    Kind::Csv,
    Kind::Json,
    Kind::JsonLines,
    Kind::Sql,
    Kind::Xlsx,
];

impl Kind {
    pub fn from_name(name: &str) -> Option<Self> {
        KINDS.into_iter().find(|kind| format!("{kind:?}") == name)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub kind: Kind,
    round: usize,
    content: u64,
}

pub fn plan(kind: Kind, seed: u64) -> [Step; 2] {
    let mut random = Random::new(seed);
    [0, 1].map(|round| Step {
        kind,
        round,
        content: random.value(),
    })
}

struct Rows {
    columns: Vec<Column>,
    pages: usize,
    index: u64,
    random: Random,
}

#[async_trait::async_trait]
impl ExportSource for Rows {
    fn columns(&self) -> &[Column] {
        &self.columns
    }
    async fn next_page(&mut self) -> DriverResult<Option<ResultPage>> {
        if self.pages == 0 {
            return Ok(None);
        }
        self.pages -= 1;
        let rows = (0..PAGE_ROWS)
            .map(|_| {
                vec![
                    Value::Text(format!("é{}", self.random.value())),
                    Value::Null,
                ]
            })
            .collect();
        self.index += 1;
        Ok(Some(ResultPage {
            index: self.index - 1,
            rows,
            has_more: self.pages > 0,
        }))
    }
}

fn column(name: &str) -> Column {
    Column {
        name: name.into(),
        database_type: "TEXT".into(),
        precision: None,
        scale: None,
        timezone: None,
        nullable: Some(true),
    }
}

fn write_export(path: PathBuf, format: ExportFormat, content: u64) -> Result<(), String> {
    let mut random = Random::new(content);
    let mut rows = Rows {
        columns: vec![column("value"), column("note")],
        pages: 1 + random.below(3),
        index: 0,
        random,
    };
    tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(async {
            let mut sink = FileSink::create(path).await?;
            export(
                &mut rows,
                &mut sink,
                format,
                Cancellation::default(),
                Limits::default(),
                None,
            )
            .await
        })
        .map(|_| ())
        .map_err(|error| error.message)
}

fn pins(content: u64) -> Vec<PinRecord> {
    let mut random = Random::new(content);
    (0..1 + random.below(20))
        .map(|index| PinRecord {
            profile_id: "p0".into(),
            object_id: format!("public.table_{index}_{}", random.value()),
            name: format!("table_{index}"),
            qualified_name: format!("public.table_{index}"),
            kind: "table".into(),
            parent_object_id: "public".into(),
            ..Default::default()
        })
        .collect()
}

fn text(content: u64) -> Vec<u8> {
    let mut random = Random::new(content);
    format!("SELECT 'é{}';\n", random.value())
        .repeat(1 + random.below(400))
        .into_bytes()
}

fn source(root: &Path, step: Step) -> PathBuf {
    root.join(SOURCE_FOLDER)
        .join(format!("imported {}.sql", step.round))
}

pub fn prepare(root: &Path, [old, new]: [Step; 2]) -> Result<(), String> {
    for folder in [SAVED_FOLDER, SOURCE_FOLDER] {
        std::fs::create_dir_all(root.join(folder)).map_err(|error| error.to_string())?;
    }
    if old.kind == Kind::Import {
        for step in [old, new] {
            std::fs::write(source(root, step), text(step.content))
                .map_err(|error| error.to_string())?;
        }
    }
    run(root, old)
}

pub fn run(root: &Path, step: Step) -> Result<(), String> {
    let export = |name: &str, format| write_export(root.join(name), format, step.content);
    match step.kind {
        Kind::SqlFile => write_sql_document(
            &root.join(SAVED_FOLDER).join("report.sql"),
            &text(step.content),
        )
        .map_err(|error| error.to_string()),
        Kind::CellFile => write_cell_file(&root.join("cell.bin"), &text(step.content))
            .map_err(|error| error.to_string()),
        Kind::Pins => PinStore::for_profile_storage(&root.join("choscordb.sqlite"))
            .save(&pins(step.content))
            .map_err(|error| error.to_string()),
        Kind::UpdateConsent => UpdatePreferenceStore::new(root)
            .save(step.round == 0)
            .map_err(|error| error.to_string()),
        Kind::Import => import_saved_sql_files(
            &root.join(SAVED_FOLDER),
            Path::new(""),
            &[source(root, step)],
        )
        .map(|_| ())
        .map_err(|error| error.to_string()),
        Kind::Csv => export("rows.csv", ExportFormat::Csv(CsvOptions::default())),
        Kind::Json => export("rows.json", ExportFormat::Json),
        Kind::JsonLines => export("rows.jsonl", ExportFormat::JsonLines),
        Kind::Sql => export(
            "rows.sql",
            ExportFormat::SqlInsert {
                table: vec!["rows".into()],
                dialect: SqlDialect::Sqlite,
            },
        ),
        Kind::Xlsx => export("rows.xlsx", ExportFormat::Xlsx),
    }
}

pub fn files(root: &Path) -> io::Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut found = BTreeMap::new();
    for folder in [root.to_path_buf(), root.join(SAVED_FOLDER)] {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_file()
                && let Ok(relative) = path.strip_prefix(root)
            {
                found.insert(relative.to_path_buf(), std::fs::read(&path)?);
            }
        }
    }
    Ok(found)
}
