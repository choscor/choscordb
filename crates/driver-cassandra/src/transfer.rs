use crate::{
    catalog::{COUNTER, text},
    connect::Flavor,
    frame::Rows,
    kind::{is_simple, quoted},
    store::{Bound, CqlStore, Page},
};
use async_trait::async_trait;
use choscordb_driver_api::{DriverError, ErrorKind, Escapes, Result, Row, Value, without_scope};
use choscordb_nosql::{
    ColumnRole, DatasetRef, PartName, Patience, Records, Stored, StoredPart, TableColumn, Transfer,
    WideColumnStore, damaged,
    error::{invalid, unsupported},
    packed, quote, unpacked,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const TABLE: &str = "table";
const TYPE: &str = "type";
const INDEX: &str = "index";
const VIEW: &str = "materialized view";
const ROWS: usize = 1000;
const NO_END: i32 = 0;
const NO_KEYSPACE: &str = "Choose a keyspace for this connection first.";
const KEPT_OPTIONS: [&str; 3] = ["CLUSTERING ORDER BY", "comment", "default_time_to_live"];

#[derive(Serialize, Deserialize)]
struct Definition {
    engine: String,
    statement: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredColumn {
    name: String,
    place: Place,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    Partition,
    Clustering,
    Static,
    Regular,
    Counter,
}

#[derive(Serialize, Deserialize)]
struct Chunk {
    columns: Vec<StoredColumn>,
    rows: String,
}

#[derive(Clone)]
struct Cell {
    value: Option<Vec<u8>>,
    seconds: i32,
}

#[derive(Clone)]
pub(crate) struct Reading {
    columns: Vec<StoredColumn>,
    lives: Vec<bool>,
}

fn engine<F: Flavor>() -> &'static str {
    F::ENGINE.traits().id
}

fn place(column: &TableColumn) -> Place {
    match column.role {
        ColumnRole::Partition => Place::Partition,
        ColumnRole::Clustering => Place::Clustering,
        _ if column.counter => Place::Counter,
        ColumnRole::Static => Place::Static,
        ColumnRole::Regular => Place::Regular,
    }
}

fn has_life(column: &TableColumn) -> bool {
    let kind = column.database_type.as_str();
    let whole = is_simple(kind) || kind.starts_with("frozen<") || kind.starts_with("vector<");
    matches!(column.role, ColumnRole::Static | ColumnRole::Regular) && kind != COUNTER && whole
}

fn unquoted(name: &str) -> String {
    name.strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'))
        .map_or_else(|| name.to_owned(), |name| name.replace("\"\"", "\""))
}

struct Described {
    kind: String,
    name: String,
    statement: String,
}

fn described(found: &Rows) -> Option<Vec<Described>> {
    let place = |name: &str| found.columns.iter().position(|column| column.name == name);
    let (kind, name, statement) = (place(TYPE)?, place("name")?, place("create_statement")?);
    Some(
        found
            .rows
            .iter()
            .map(|row| Described {
                kind: text(row.get(kind)).to_lowercase().replace('_', " "),
                name: unquoted(&text(row.get(name))),
                statement: text(row.get(statement)),
            })
            .collect(),
    )
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|next: char| next.is_whitespace() || "<>(),;.".contains(next))
        .filter(|word| !word.is_empty())
        .map(unquoted)
}

fn used_types(parts: Vec<Described>, mut used: HashSet<String>) -> Vec<Described> {
    let mut types: Vec<_> = parts
        .into_iter()
        .rev()
        .filter(|part| {
            let needed = part.kind == TYPE && used.contains(&part.name);
            if needed {
                used.extend(words(&part.statement));
            }
            needed
        })
        .collect();
    types.reverse();
    types
}

fn same_statement(one: &str, other: &str) -> bool {
    let compact = |text: &str| -> String {
        text.chars()
            .filter(|next| !next.is_whitespace() && *next != ';')
            .collect()
    };
    compact(one) == compact(other)
}

fn split_at_top<'a>(sql: &'a str, word: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut start) = (0_usize, None, 0);
    for (at, next) in sql.char_indices() {
        match (quote, next) {
            (Some(open), _) if open == next => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(next),
            (None, '(' | '{') => depth += 1,
            (None, ')' | '}') => depth = depth.saturating_sub(1),
            (None, _) if depth == 0 && at >= start && next.is_whitespace() => {
                let here = sql.get(at + next.len_utf8()..).unwrap_or_default();
                let found = here.split_whitespace().next();
                if found.is_some_and(|found| found.eq_ignore_ascii_case(word)) {
                    parts.push(sql.get(start..at).unwrap_or_default());
                    start = at + next.len_utf8() + word.len();
                }
            }
            _ => {}
        }
    }
    parts.push(sql.get(start..).unwrap_or_default());
    parts
}

fn portable(kind: &str, statement: &str) -> String {
    let plain = statement.trim().trim_end_matches(';');
    let mut parts = split_at_top(plain, "WITH").into_iter();
    let head = parts.next().unwrap_or_default().trim().to_owned();
    let kept: Vec<_> = parts
        .next()
        .map(|options| split_at_top(options, "AND"))
        .unwrap_or_default()
        .into_iter()
        .map(str::trim)
        .filter(|option| {
            let mut kept = KEPT_OPTIONS.iter();
            kind != INDEX
                && kept.any(|name| {
                    option
                        .get(..name.len())
                        .is_some_and(|start| start.eq_ignore_ascii_case(name))
                })
        })
        .collect();
    if kept.is_empty() {
        head
    } else {
        format!("{head} WITH {}", kept.join(" AND "))
    }
}

fn encode(row: Row, reading: &Reading, bytes: &mut Vec<u8>) -> Option<bool> {
    let mut cells = row.into_iter();
    for _ in &reading.columns {
        match cells.next()? {
            Value::Null => bytes.extend((-1_i32).to_be_bytes()),
            Value::Binary(raw) => {
                bytes.extend(i32::try_from(raw.len()).ok()?.to_be_bytes());
                bytes.extend(raw);
            }
            _ => return None,
        }
    }
    let mut expires = false;
    for lives in &reading.lives {
        let seconds = if *lives {
            match cells.next()? {
                Value::Null => NO_END,
                Value::Binary(raw) => i32::from_be_bytes(raw.try_into().ok()?),
                _ => return None,
            }
        } else {
            NO_END
        };
        expires |= seconds != NO_END;
        bytes.extend(seconds.to_be_bytes());
    }
    Some(expires)
}

fn number(bytes: &mut &[u8]) -> Option<i32> {
    let (number, rest) = bytes.split_first_chunk::<4>()?;
    *bytes = rest;
    Some(i32::from_be_bytes(*number))
}

fn decode(bytes: &mut &[u8], columns: usize) -> Option<Vec<Cell>> {
    let mut cells = Vec::with_capacity(columns);
    for _ in 0..columns {
        let value = match usize::try_from(number(bytes)?) {
            Ok(length) => {
                let (value, rest) = bytes.split_at_checked(length)?;
                *bytes = rest;
                Some(value.to_vec())
            }
            Err(_) => None,
        };
        cells.push(Cell { value, seconds: 0 });
    }
    for cell in &mut cells {
        cell.seconds = number(bytes)?;
    }
    Some(cells)
}

type Batches = BTreeMap<String, Vec<Vec<Bound>>>;

fn bound(cell: &Cell) -> Bound {
    cell.value.clone().map_or(Bound::Unset, Bound::Bytes)
}

fn insert(table: &str, cells: &[(&StoredColumn, &Cell)], batches: &mut Batches) {
    let names: Vec<_> = cells
        .iter()
        .map(|(column, _)| quote(&column.name))
        .collect();
    let statement = format!(
        "INSERT INTO {table} ({}) VALUES ({}) USING TTL ?",
        names.join(", "),
        vec!["?"; names.len()].join(", ")
    );
    let is_key =
        |column: &StoredColumn| matches!(column.place, Place::Partition | Place::Clustering);
    let mut lives: Vec<i32> = cells
        .iter()
        .filter(|(column, cell)| !is_key(column) && cell.value.is_some())
        .map(|(_, cell)| cell.seconds)
        .collect();
    if lives.is_empty() {
        lives.push(NO_END);
    }
    lives.sort_unstable();
    lives.dedup();
    let rows = batches.entry(statement).or_default();
    for life in lives {
        let mut row: Vec<_> = cells
            .iter()
            .map(|(column, cell)| {
                if is_key(column) || cell.seconds == life {
                    bound(cell)
                } else {
                    Bound::Unset
                }
            })
            .collect();
        row.push(Bound::Bytes(life.to_be_bytes().to_vec()));
        rows.push(row);
    }
}

fn add_counters(table: &str, cells: &[(&StoredColumn, &Cell)], batches: &mut Batches) {
    let present = |counter: bool| {
        cells.iter().filter(move |(column, cell)| {
            (column.place == Place::Counter) == counter && cell.value.is_some()
        })
    };
    let changes: Vec<_> = present(true)
        .map(|(column, _)| {
            let name = quote(&column.name);
            format!("{name} = {name} + ?")
        })
        .collect();
    let keys: Vec<_> = present(false)
        .map(|(column, _)| format!("{} = ?", quote(&column.name)))
        .collect();
    let statement = format!(
        "UPDATE {table} SET {} WHERE {}",
        changes.join(", "),
        keys.join("AND")
    );
    let row = present(true)
        .chain(present(false))
        .map(|(_, cell)| bound(cell))
        .collect();
    batches.entry(statement).or_default().push(row);
}

fn write_row(table: &str, columns: &[StoredColumn], cells: &[Cell], batches: &mut Batches) {
    let mut row: Vec<_> = columns.iter().zip(cells).collect();
    let no_clustering = row
        .iter()
        .any(|(column, cell)| column.place == Place::Clustering && cell.value.is_none());
    if no_clustering {
        row.retain(|(column, cell)| {
            matches!(column.place, Place::Partition | Place::Static)
                || (column.place == Place::Counter && cell.value.is_some())
        });
    }
    if row.iter().any(|(column, _)| column.place == Place::Counter) {
        add_counters(table, &row, batches);
    } else {
        insert(table, &row, batches);
    }
}

fn catalog(kind: &str) -> Result<(&'static str, &'static str, &'static str)> {
    match kind {
        TABLE => Ok(("tables", "table_name", "TABLE")),
        TYPE => Ok(("types", "type_name", "TYPE")),
        INDEX => Ok(("indexes", "index_name", "INDEX")),
        VIEW => Ok(("views", "view_name", "MATERIALIZED VIEW")),
        _ => Err(damaged()),
    }
}

impl<F: Flavor> CqlStore<F> {
    fn own_keyspace(&self) -> Result<String> {
        if self.keyspace.is_empty() {
            return Err(invalid(NO_KEYSPACE));
        }
        Ok(self.keyspace.clone())
    }

    async fn describe(&mut self, subject: &str) -> Result<Vec<Described>> {
        let found =
            self.all(&format!("DESCRIBE {subject}"))
                .await
                .map_err(|error| match error.kind {
                    ErrorKind::Query if error.message.contains("no viable alternative") => {
                        unsupported("This server version cannot show the definition of a table.")
                    }
                    _ => error,
                })?;
        described(&found).ok_or_else(|| self.unreadable())
    }

    async fn parts_of(
        &mut self,
        keyspace: &str,
        chosen: Option<&[DatasetRef]>,
    ) -> Result<Vec<Described>> {
        let Some(chosen) = chosen else {
            return self
                .describe(&format!("KEYSPACE {}", quote(keyspace)))
                .await;
        };
        let mut used = HashSet::new();
        let mut tables = Vec::new();
        for table in chosen {
            let columns = self.table(table).await?.columns;
            used.extend(
                columns
                    .iter()
                    .flat_map(|column| words(&column.database_type)),
            );
            tables.extend(
                self.describe(&format!("TABLE {}", table.qualified()))
                    .await?,
            );
        }
        tables.retain(|part| !part.kind.contains("view"));
        let whole = self
            .describe(&format!("KEYSPACE {}", quote(keyspace)))
            .await?;
        let mut parts = used_types(whole, used);
        parts.extend(tables);
        Ok(parts)
    }

    async fn has_type(&mut self, part: &PartName, statement: &str) -> Result<bool> {
        if !self.taken(part).await? {
            self.shared_types.remove(&part.name);
            return Ok(false);
        }
        self.shared_types.insert(part.name.clone());
        let keyspace = self.own_keyspace()?;
        let subject = DatasetRef::new(&keyspace, &part.name).qualified();
        let found = self.describe(&format!("TYPE {subject}")).await?;
        let known: HashSet<_> = words(statement).collect();
        let known = known.iter().map(String::as_str).collect();
        let same = found.iter().any(|found| {
            let found = without_scope(&found.statement, &keyspace, &known, Escapes::Doubled);
            same_statement(&found, statement)
        });
        if same {
            return Ok(true);
        }
        Err(invalid(format!(
            "The database already has the type {} with other fields. Rename or drop it.",
            part.name
        )))
    }

    async fn start(&mut self, table: &DatasetRef) -> Result<Reading> {
        let columns = self.table(table).await?.columns;
        let reading = Reading {
            lives: columns.iter().map(has_life).collect(),
            columns: columns
                .iter()
                .map(|column| StoredColumn {
                    name: column.name.clone(),
                    place: place(column),
                })
                .collect(),
        };
        self.reading = Some(reading.clone());
        Ok(reading)
    }

    async fn versions(&mut self) -> Result<Vec<Value>> {
        let mut versions = Vec::new();
        for place in ["local", "peers"] {
            let found = self
                .all(&format!("SELECT schema_version FROM system.{place}"))
                .await?;
            for value in found.rows.into_iter().flatten() {
                if value != Value::Null && !versions.contains(&value) {
                    versions.push(value);
                }
            }
        }
        Ok(versions)
    }
}

fn select(table: &DatasetRef, reading: &Reading) -> String {
    let names = reading.columns.iter().map(|column| quote(&column.name));
    let lives = reading
        .columns
        .iter()
        .zip(&reading.lives)
        .filter(|(_, lives)| **lives)
        .map(|(column, _)| format!("TTL({})", quote(&column.name)));
    let columns: Vec<_> = names.chain(lives).collect();
    format!("SELECT {} FROM {}", columns.join(", "), table.qualified())
}

#[async_trait]
impl<F: Flavor> Transfer for CqlStore<F> {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored> {
        let keyspace = match chosen.and_then(<[DatasetRef]>::first) {
            Some(first) => first.namespace.clone(),
            None => self.own_keyspace()?,
        };
        let found = self.parts_of(&keyspace, chosen).await?;
        let names: HashSet<&str> = found.iter().map(|part| part.name.as_str()).collect();
        let mut stored = Stored {
            scope: keyspace.clone(),
            ..Default::default()
        };
        for part in &found {
            let kind = match part.kind.as_str() {
                "keyspace" => continue,
                "view" => VIEW,
                kind => kind,
            };
            if catalog(kind).is_err() || !part.statement.trim_start().starts_with("CREATE") {
                stored.left_out.push(format!("the {kind} {}", part.name));
                continue;
            }
            let statement = without_scope(&part.statement, &keyspace, &names, Escapes::Doubled);
            let definition = Definition {
                engine: engine::<F>().to_owned(),
                statement,
            };
            let definition = serde_json::to_string(&definition)
                .map_err(|error| DriverError::new(ErrorKind::Internal, error.to_string()))?;
            let mut created = StoredPart::new(kind, &part.name, definition);
            created.adds_to_existing = kind == TYPE && chosen.is_some();
            if kind == TABLE {
                created = created.with_records(DatasetRef::new(&keyspace, &part.name));
            }
            stored.parts.push(created);
        }
        Ok(stored)
    }

    async fn taken(&mut self, part: &PartName) -> Result<bool> {
        let keyspace = self.own_keyspace()?;
        let (table, column, _) = catalog(&part.kind)?;
        let statement = format!(
            "SELECT {column} FROM system_schema.{table} WHERE keyspace_name = {}",
            quoted(&keyspace)
        );
        Ok(self.texts(&statement).await?.contains(&part.name))
    }

    async fn create(&mut self, part: &PartName, definition: &str) -> Result<()> {
        self.own_keyspace()?;
        catalog(&part.kind)?;
        let definition: Definition = serde_json::from_str(definition).map_err(|_| damaged())?;
        let statement = if definition.engine == engine::<F>() {
            definition.statement
        } else {
            portable(&part.kind, &definition.statement)
        };
        if part.kind == TYPE && self.has_type(part, &statement).await? {
            return Ok(());
        }
        let page = Page {
            after: None,
            count: 1,
        };
        self.page(&statement, page).await.map(drop)
    }

    async fn settle(&mut self, _part: &PartName) -> Result<()> {
        let mut patience = Patience::default();
        while self.versions().await?.len() > 1 {
            patience
                .wait("The servers of the cluster did not agree on the new schema in time.")
                .await?;
        }
        Ok(())
    }

    async fn records(&mut self, table: &DatasetRef, after: Option<String>) -> Result<Records> {
        let reading = match (&after, self.reading.clone()) {
            (Some(_), Some(reading)) => reading,
            _ => self.start(table).await?,
        };
        let after = after.map(|after| unpacked(&after)).transpose()?;
        let page = Page {
            after: after.as_deref(),
            count: ROWS,
        };
        let found = self.raw_rows(&select(table, &reading), page).await?;
        let count = found.rows.len() as u64;
        let mut bytes = Vec::new();
        for row in found.rows {
            encode(row, &reading, &mut bytes).ok_or_else(|| self.unreadable())?;
        }
        let chunk = Chunk {
            columns: reading.columns,
            rows: packed(&bytes),
        };
        Ok(Records {
            part: PartName {
                kind: TABLE.into(),
                name: table.name.clone(),
            },
            content: serde_json::to_string(&chunk).map_err(|_| self.unreadable())?,
            count,
            next: found.next.map(|next| packed(&next)),
        })
    }

    async fn add(&mut self, part: &PartName, content: &str) -> Result<()> {
        let chunk: Chunk = serde_json::from_str(content).map_err(|_| damaged())?;
        let bytes = unpacked(&chunk.rows)?;
        let mut rest = bytes.as_slice();
        let table = quote(&part.name);
        let mut batches = Batches::new();
        while !rest.is_empty() {
            let cells = decode(&mut rest, chunk.columns.len()).ok_or_else(damaged)?;
            if cells.iter().any(|cell| cell.seconds != NO_END) {
                self.expiring.insert(part.name.clone());
            }
            write_row(&table, &chunk.columns, &cells, &mut batches);
        }
        for (statement, rows) in batches {
            self.execute_all(&statement, &rows).await?;
        }
        Ok(())
    }

    async fn count(&mut self, part: &PartName) -> Result<Option<u64>> {
        if self.expiring.contains(&part.name) {
            return Ok(None);
        }
        let table = DatasetRef::new(self.own_keyspace()?, &part.name);
        let keys: Vec<_> = self
            .table(&table)
            .await?
            .columns
            .into_iter()
            .filter(|column| column.role == ColumnRole::Partition)
            .map(|column| quote(&column.name))
            .collect();
        let statement = format!("SELECT {} FROM {}", keys.join(", "), table.qualified());
        let mut count = 0;
        let mut after: Option<Vec<u8>> = None;
        loop {
            let page = Page {
                after: after.as_deref(),
                count: ROWS * 10,
            };
            let found = self.raw_rows(&statement, page).await?;
            count += found.rows.len() as u64;
            after = found.next;
            if after.is_none() {
                return Ok(Some(count));
            }
        }
    }

    async fn remove(&mut self, part: &PartName) -> Result<()> {
        self.expiring.remove(&part.name);
        if part.kind == TYPE && self.shared_types.contains(&part.name) {
            return Ok(());
        }
        if !self.taken(part).await? {
            return Ok(());
        }
        let (_, _, kind) = catalog(&part.kind)?;
        let page = Page {
            after: None,
            count: 1,
        };
        self.page(&format!("DROP {kind} {}", quote(&part.name)), page)
            .await
            .map(drop)
    }

    async fn keep(&mut self) -> Result<()> {
        self.expiring.clear();
        self.shared_types.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_for_another_product_keeps_only_the_shared_options() {
        let statement = "CREATE TABLE t (\n    id int,\n    \"a WITH b\" text,\n    PRIMARY KEY (id, \"a WITH b\")\n) WITH CLUSTERING ORDER BY (\"a WITH b\" DESC)\n    AND comment = 'one AND two WITH three'\n    AND compaction = {'class': 'X', 'y': 'AND z'}\n    AND default_time_to_live = 60;";
        assert_eq!(
            portable(TABLE, statement),
            "CREATE TABLE t (\n    id int,\n    \"a WITH b\" text,\n    PRIMARY KEY (id, \"a WITH b\")\n) WITH CLUSTERING ORDER BY (\"a WITH b\" DESC) AND comment = 'one AND two WITH three' AND default_time_to_live = 60"
        );
        assert_eq!(
            portable(TYPE, "CREATE TYPE a (b int);"),
            "CREATE TYPE a (b int)"
        );
        assert_eq!(
            portable(INDEX, "CREATE INDEX i ON t(a) WITH comment = '' AND x = 1;"),
            "CREATE INDEX i ON t(a)"
        );
    }

    fn column(name: &str, place: Place) -> StoredColumn {
        StoredColumn {
            name: name.into(),
            place,
        }
    }

    fn cell(value: Option<&[u8]>, seconds: i32) -> Cell {
        Cell {
            value: value.map(<[u8]>::to_vec),
            seconds,
        }
    }

    #[test]
    fn each_value_keeps_its_own_life() {
        let columns = [
            column("p", Place::Partition),
            column("a", Place::Regular),
            column("b", Place::Regular),
            column("c", Place::Regular),
        ];
        let cells = [
            cell(Some(&[1]), 0),
            cell(Some(&[2]), 60),
            cell(Some(&[3]), 0),
            cell(None, 0),
        ];
        let mut batches = Batches::new();
        write_row("t", &columns, &cells, &mut batches);
        let one = |byte: u8| Bound::Bytes(vec![byte]);
        let life = |seconds: i32| Bound::Bytes(seconds.to_be_bytes().to_vec());
        assert_eq!(
            batches.into_iter().collect::<Vec<_>>(),
            [(
                "INSERT INTO t (\"p\", \"a\", \"b\", \"c\") VALUES (?, ?, ?, ?) USING TTL ?"
                    .to_owned(),
                vec![
                    vec![one(1), Bound::Unset, one(3), Bound::Unset, life(0)],
                    vec![one(1), one(2), Bound::Unset, Bound::Unset, life(60)],
                ]
            )]
        );
    }

    #[test]
    fn a_partition_without_rows_and_a_counter_have_their_own_statements() {
        let columns = [
            column("p", Place::Partition),
            column("k", Place::Clustering),
            column("s", Place::Static),
            column("v", Place::Regular),
        ];
        let cells = [
            cell(Some(&[1]), 0),
            cell(None, 0),
            cell(Some(&[2]), 0),
            cell(None, 0),
        ];
        let mut batches = Batches::new();
        write_row("t", &columns, &cells, &mut batches);
        let columns = [
            column("p", Place::Partition),
            column("n", Place::Counter),
            column("m", Place::Counter),
        ];
        write_row("c", &columns, &cells[..3], &mut batches);
        let statements: Vec<_> = batches.into_keys().collect();
        assert_eq!(
            statements,
            [
                "INSERT INTO t (\"p\", \"s\") VALUES (?, ?) USING TTL ?",
                "UPDATE c SET \"m\" = \"m\" + ? WHERE \"p\" = ?",
            ]
        );
    }

    #[test]
    fn a_chosen_table_brings_only_the_types_that_it_uses() {
        let part = |name: &str, fields: &str| Described {
            kind: TYPE.into(),
            name: name.into(),
            statement: format!("CREATE TYPE shop.\"{name}\" (\n    {fields}\n);"),
        };
        let parts = vec![
            part("Street", "name text"),
            part("other", "n int"),
            part("address", "street frozen<\"Street\">, zip int"),
            part("contact", "home frozen<address>"),
        ];
        let used = words("map<text, frozen<contact>>").collect();
        let names: Vec<_> = used_types(parts, used)
            .into_iter()
            .map(|part| part.name)
            .collect();
        assert_eq!(names, ["Street", "address", "contact"]);
        assert!(same_statement(
            "CREATE TYPE a (b int);",
            "CREATE TYPE a (\n b int\n)"
        ));
        assert!(!same_statement(
            "CREATE TYPE a (b int)",
            "CREATE TYPE a (b text)"
        ));
    }

    #[test]
    fn a_row_survives_the_file() {
        let reading = Reading {
            columns: vec![column("p", Place::Partition), column("v", Place::Regular)],
            lives: vec![false, true],
        };
        let row = vec![
            Value::Binary(vec![1, 2]),
            Value::Null,
            Value::Binary(vec![0, 0, 0, 9]),
        ];
        let mut bytes = Vec::new();
        assert_eq!(encode(row, &reading, &mut bytes), Some(true));
        let cells = decode(&mut bytes.as_slice(), 2).unwrap();
        assert_eq!(cells[0].value.as_deref(), Some(&[1, 2][..]));
        assert_eq!((cells[1].value.clone(), cells[1].seconds), (None, 9));
        for end in 0..bytes.len() {
            assert!(decode(&mut &bytes[..end], 2).is_none());
        }
    }
}
