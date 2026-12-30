use super::column_kind::{ColumnKind, column_kind};
use super::literal::WrittenColumn;
use super::target_type::{TargetType, target_type};
use choscordb_driver_api::{
    BackupColumn, BackupRows, DriverError, ErrorKind, GridEditDriver, Result, Row, Value,
    clickhouse_nullable_type, clickhouse_value_type,
};
use choscordb_export::{SqlDialect, sql_identifier};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Product {
    pub(crate) id: &'static str,
    pub(crate) driver: GridEditDriver,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceColumn {
    pub(crate) name: String,
    pub(crate) database_type: String,
    pub(crate) nullable: bool,
    pub(crate) key: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceForeignKey {
    pub(crate) columns: Vec<String>,
    pub(crate) target: String,
    pub(crate) target_columns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceTable {
    pub(crate) object: String,
    pub(crate) label: String,
    pub(crate) name: String,
    pub(crate) qualified_name: String,
    pub(crate) columns: Vec<SourceColumn>,
    pub(crate) foreign_keys: Vec<SourceForeignKey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlannedTable {
    pub(crate) label: String,
    pub(crate) name: String,
    pub(crate) create: String,
    pub(crate) drop: String,
    pub(crate) count: String,
    pub(crate) insert: String,
    pub(crate) columns: Vec<WrittenColumn>,
    pub(crate) links: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MigrationPlan {
    pub(crate) tables: Vec<PlannedTable>,
    pub(crate) notes: Vec<String>,
}

const POSTGRES_TYPES: [&str; 28] = [
    "money",
    "interval",
    "inet",
    "cidr",
    "macaddr",
    "macaddr8",
    "point",
    "line",
    "lseg",
    "box",
    "path",
    "polygon",
    "circle",
    "tsvector",
    "tsquery",
    "bit",
    "bit varying",
    "int4range",
    "int8range",
    "numrange",
    "daterange",
    "tsrange",
    "tstzrange",
    "time with time zone",
    "jsonpath",
    "oid",
    "pg_lsn",
    "xid8",
];
const ORACLE_TYPES: [&str; 4] = ["interval", "rowid", "urowid", "vector"];

fn invalid(message: String) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

fn quoted(name: &str, driver: GridEditDriver) -> Result<String> {
    sql_identifier(name, SqlDialect::from(driver))
}

fn quoted_list(names: &[String], driver: GridEditDriver) -> Result<String> {
    let names = names
        .iter()
        .map(|name| quoted(name, driver))
        .collect::<Result<Vec<_>>>()?;
    Ok(names.join(", "))
}

fn postgres_builtin(database_type: &str, kind: ColumnKind) -> bool {
    let element = database_type.trim_end_matches("[]");
    let base = match element.split_once('(') {
        Some((head, rest)) => {
            let tail = rest.split_once(')').map_or("", |(_, tail)| tail);
            format!("{head}{tail}")
        }
        None => element.to_owned(),
    };
    let known = kind != ColumnKind::Other
        || column_kind(GridEditDriver::Postgres, element) != ColumnKind::Other;
    known || POSTGRES_TYPES.contains(&base.as_str())
}

fn sql_server_unicode(database_type: &str, kind: ColumnKind) -> bool {
    let code_page = ["char", "varchar", "text"]
        .iter()
        .any(|name| database_type.split('(').next() == Some(name));
    kind != ColumnKind::Other && !code_page && !matches!(database_type, "rowversion" | "timestamp")
}

fn mysql_family(source: Product, target: Product, database_type: &str, kind: ColumnKind) -> bool {
    let words = database_type.to_lowercase();
    let shared = kind != ColumnKind::Other || words.starts_with("enum") || words.starts_with("set");
    source.id == target.id || (shared && kind != ColumnKind::Uuid)
}

fn same_type(source: Product, target: Product, database_type: &str, kind: ColumnKind) -> bool {
    if source.driver != target.driver {
        return false;
    }
    let words = database_type.to_lowercase();
    match source.driver {
        GridEditDriver::Postgres => postgres_builtin(database_type, kind),
        GridEditDriver::Mysql => mysql_family(source, target, database_type, kind),
        GridEditDriver::Oracle => {
            kind != ColumnKind::Other || ORACLE_TYPES.iter().any(|name| words.starts_with(name))
        }
        GridEditDriver::SqlServer => sql_server_unicode(&words, kind),
        GridEditDriver::Duckdb => !words.starts_with("union("),
        GridEditDriver::ClickHouse | GridEditDriver::Sqlite => true,
    }
}

fn same_kind(driver: GridEditDriver, kind: ColumnKind) -> Option<ColumnKind> {
    let instant = matches!(kind, ColumnKind::Timestamp { .. });
    (driver == GridEditDriver::ClickHouse && instant).then_some(kind)
}

fn changed_meaning(source: ColumnKind, stored: ColumnKind) -> bool {
    match (source, stored) {
        (ColumnKind::Text { .. }, _) => false,
        (_, ColumnKind::Text { .. }) => true,
        (ColumnKind::Timestamp { zone, .. }, ColumnKind::Timestamp { zone: kept, .. }) => {
            zone && !kept
        }
        _ => false,
    }
}

fn keeps_offsets(driver: GridEditDriver, database_type: &str) -> bool {
    let words = database_type.to_lowercase();
    match driver {
        GridEditDriver::SqlServer => words.starts_with("datetimeoffset"),
        GridEditDriver::Oracle => {
            words.starts_with("timestamp") && words.ends_with("with time zone")
        }
        _ => false,
    }
}

fn creatable_type(driver: GridEditDriver, database_type: &str) -> String {
    let nested = database_type
        .strip_prefix("Nested(")
        .filter(|_| driver == GridEditDriver::ClickHouse);
    match (driver, nested) {
        (_, Some(fields)) => format!("Array(Tuple({fields})"),
        (GridEditDriver::Mysql, _) if database_type == "geomcollection" => {
            "geometrycollection".to_owned()
        }
        _ => database_type.to_owned(),
    }
}

struct Planner<'a> {
    source: Product,
    target: Product,
    keys: HashMap<&'a str, BTreeSet<&'a str>>,
    names: HashMap<&'a str, &'a str>,
    notes: Vec<String>,
}

impl<'a> Planner<'a> {
    fn new(source: Product, target: Product, tables: &'a [SourceTable]) -> Self {
        let unique_keys = target.driver == GridEditDriver::ClickHouse
            || source.driver != GridEditDriver::ClickHouse;
        let keys = tables.iter().map(|table| {
            let columns = table.columns.iter();
            let columns = columns.filter(|column| column.key && unique_keys);
            let names = columns.map(|column| column.name.as_str()).collect();
            (table.object.as_str(), names)
        });
        Self {
            source,
            target,
            keys: keys.collect(),
            names: tables
                .iter()
                .map(|table| (table.object.as_str(), table.name.as_str()))
                .collect(),
            notes: Vec::new(),
        }
    }

    fn key_of(&self, table: &SourceTable) -> Vec<String> {
        let key = self.keys.get(table.object.as_str());
        let names = table.columns.iter().map(|column| column.name.clone());
        names
            .filter(|name| key.is_some_and(|key| key.contains(name.as_str())))
            .collect()
    }

    fn refused_link(
        &self,
        table: &SourceTable,
        link: &SourceForeignKey,
        created: &HashSet<&str>,
    ) -> Option<&'static str> {
        let target = link.target.as_str();
        let Some(key) = self.keys.get(target) else {
            return Some("its target table is not in the copy");
        };
        let columns: BTreeSet<&str> = link.target_columns.iter().map(String::as_str).collect();
        if *key != columns {
            return Some("its target is not the primary key");
        }
        match self.target.driver {
            GridEditDriver::ClickHouse => Some("ClickHouse has no foreign keys"),
            GridEditDriver::Duckdb if target == table.object || !created.contains(target) => {
                Some("DuckDB cannot add rows that refer to each other")
            }
            _ => None,
        }
    }

    fn links(
        &mut self,
        table: &'a SourceTable,
        created: &HashSet<&str>,
    ) -> Vec<&'a SourceForeignKey> {
        let mut kept = Vec::new();
        for link in &table.foreign_keys {
            match self.refused_link(table, link, created) {
                None => kept.push(link),
                Some(reason) => self.notes.push(format!(
                    "{}: the foreign key on {} was not copied, because {reason}.",
                    table.label,
                    link.columns.join(", ")
                )),
            }
        }
        kept
    }

    fn references(&self, link: &SourceForeignKey) -> Result<String> {
        let driver = self.target.driver;
        let name = self.names.get(link.target.as_str()).copied();
        Ok(format!(
            "FOREIGN KEY ({}) REFERENCES {} ({})",
            quoted_list(&link.columns, driver)?,
            quoted(name.unwrap_or_default(), driver)?,
            quoted_list(&link.target_columns, driver)?
        ))
    }

    fn column_type(
        &mut self,
        table: &SourceTable,
        column: &SourceColumn,
        key: bool,
    ) -> Result<(TargetType, Option<ColumnKind>)> {
        let kind = column_kind(self.source.driver, &column.database_type);
        if kind == ColumnKind::Unreadable {
            return Err(invalid(format!(
                "Could not copy the column {} of {}. ChoscorDB cannot read the type {}.",
                column.name, table.label, column.database_type
            )));
        }
        if same_type(self.source, self.target, &column.database_type, kind) {
            let sql = creatable_type(self.source.driver, &column.database_type);
            return Ok((
                TargetType { sql, stored: kind },
                same_kind(self.target.driver, kind),
            ));
        }
        let target = target_type(self.target.driver, kind, key);
        if changed_meaning(kind, target.stored) {
            let declared = match column.database_type.as_str() {
                "" => "column without a type".to_owned(),
                declared => format!("type {declared}"),
            };
            self.notes.push(format!(
                "{}.{}: the {declared} became {}.",
                table.label, column.name, target.sql
            ));
        }
        if keeps_offsets(self.source.driver, &column.database_type) {
            self.notes.push(format!(
                "{}.{}: each time became UTC, because the copy does not keep the offset of a value.",
                table.label, column.name
            ));
        }
        let stored = target.stored;
        Ok((target, Some(stored)))
    }

    fn definition(&self, column: &WrittenColumn) -> Result<String> {
        let driver = self.target.driver;
        let name = quoted(&column.name, driver)?;
        let kind = &column.sql_type;
        Ok(match driver {
            GridEditDriver::ClickHouse if column.required || column.stored.is_none() => {
                format!("{name} {kind}")
            }
            GridEditDriver::ClickHouse => {
                let kind = clickhouse_nullable_type(kind).unwrap_or_else(|_| kind.clone());
                format!("{name} {kind}")
            }
            _ if column.required => format!("{name} {kind} NOT NULL"),
            GridEditDriver::Mysql | GridEditDriver::SqlServer => format!("{name} {kind} NULL"),
            _ => format!("{name} {kind}").trim_end().to_owned(),
        })
    }

    fn create(
        &self,
        name: &str,
        columns: &[WrittenColumn],
        key: &[String],
        inline: &[String],
    ) -> Result<String> {
        let driver = self.target.driver;
        let mut parts = columns
            .iter()
            .map(|column| self.definition(column))
            .collect::<Result<Vec<_>>>()?;
        let clickhouse = driver == GridEditDriver::ClickHouse;
        if !key.is_empty() && !clickhouse {
            parts.push(format!("PRIMARY KEY ({})", quoted_list(key, driver)?));
        }
        parts.extend(inline.iter().cloned());
        let suffix = match driver {
            GridEditDriver::ClickHouse if key.is_empty() => {
                " ENGINE = MergeTree ORDER BY tuple()".to_owned()
            }
            GridEditDriver::ClickHouse => format!(
                " ENGINE = MergeTree ORDER BY ({})",
                quoted_list(key, driver)?
            ),
            GridEditDriver::Mysql => " DEFAULT CHARSET = utf8mb4".to_owned(),
            _ => String::new(),
        };
        Ok(format!(
            "CREATE TABLE {name} ({}){suffix}",
            parts.join(", ")
        ))
    }

    fn table(&mut self, table: &'a SourceTable, created: &HashSet<&str>) -> Result<PlannedTable> {
        let driver = self.target.driver;
        let key = self.key_of(table);
        if key.is_empty() && table.columns.iter().any(|column| column.key) {
            self.notes.push(format!(
                "{}: the sorting key was not copied, because ClickHouse keys are not unique.",
                table.label
            ));
        }
        let links = self.links(table, created);
        let mut columns = Vec::with_capacity(table.columns.len());
        for column in &table.columns {
            let linked = links.iter().any(|link| link.columns.contains(&column.name));
            let primary = key.contains(&column.name);
            let (target, stored) = self.column_type(table, column, primary || linked)?;
            let own_null = stored.is_none() && driver == GridEditDriver::ClickHouse;
            let required_key = primary && driver != GridEditDriver::Sqlite;
            columns.push(WrittenColumn {
                name: column.name.clone(),
                sql_type: target.sql,
                stored,
                required: !own_null && (!column.nullable || required_key),
            });
        }
        let references = links
            .into_iter()
            .map(|link| self.references(link))
            .collect::<Result<Vec<_>>>()?;
        let name = quoted(&table.name, driver)?;
        let inline = matches!(driver, GridEditDriver::Sqlite | GridEditDriver::Duckdb);
        let (inside, after) = if inline {
            (references, Vec::new())
        } else {
            let alter = |link| format!("ALTER TABLE {name} ADD {link}");
            (Vec::new(), references.into_iter().map(alter).collect())
        };
        let names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
        let settings = match driver {
            GridEditDriver::ClickHouse => " SETTINGS input_format_null_as_default = 0",
            _ => "",
        };
        let cascade = match driver {
            GridEditDriver::Oracle => " CASCADE CONSTRAINTS PURGE",
            _ => "",
        };
        Ok(PlannedTable {
            label: table.label.clone(),
            create: self.create(&name, &columns, &key, &inside)?,
            drop: format!("DROP TABLE {name}{cascade}"),
            count: format!("SELECT COUNT(*) FROM {name}"),
            insert: format!(
                "INSERT INTO {name} ({}){settings} VALUES ",
                quoted_list(&names, driver)?
            ),
            name,
            columns,
            links: after,
        })
    }
}

pub(crate) fn parents_first(tables: Vec<SourceTable>) -> Vec<SourceTable> {
    let mut waiting: Vec<Option<SourceTable>> = tables.into_iter().map(Some).collect();
    let mut ordered: Vec<SourceTable> = Vec::with_capacity(waiting.len());
    while ordered.len() < waiting.len() {
        let open: HashSet<String> = waiting
            .iter()
            .flatten()
            .map(|table| table.object.clone())
            .collect();
        let ready = |table: &SourceTable| {
            table
                .foreign_keys
                .iter()
                .all(|link| link.target == table.object || !open.contains(&link.target))
        };
        let next = waiting
            .iter()
            .position(|table| table.as_ref().is_some_and(ready))
            .or_else(|| waiting.iter().position(Option::is_some));
        let Some(table) = next.and_then(|index| waiting.get_mut(index)?.take()) else {
            break;
        };
        ordered.push(table);
    }
    ordered
}

pub(crate) fn plan_migration(
    source: Product,
    target: Product,
    tables: &[SourceTable],
) -> Result<MigrationPlan> {
    let mut names = HashSet::new();
    for table in tables {
        if !names.insert(table.name.as_str()) {
            return Err(invalid(format!(
                "Two selected tables have the name {}. Copy them one at a time.",
                table.name
            )));
        }
        if table.columns.is_empty() {
            return Err(invalid(format!(
                "The table {} has no columns.",
                table.label
            )));
        }
    }
    let mut planner = Planner::new(source, target, tables);
    let mut created = HashSet::new();
    let mut planned = Vec::with_capacity(tables.len());
    for table in tables {
        planned.push(planner.table(table, &created)?);
        created.insert(table.object.as_str());
    }
    Ok(MigrationPlan {
        tables: planned,
        notes: planner.notes,
    })
}

pub(crate) struct RowQuery {
    pub(crate) sql: String,
    columns: usize,
    large: Vec<(usize, Value)>,
}

impl RowQuery {
    pub(crate) fn restore_empty(&self, rows: &mut [Row]) {
        for row in rows {
            for (flag, (index, empty)) in (self.columns..).zip(&self.large) {
                let is_empty = row.get(flag).is_some_and(|flag| *flag != Value::Null);
                if let Some(value) = row.get_mut(*index).filter(|_| is_empty) {
                    *value = empty.clone();
                }
            }
            row.truncate(self.columns);
        }
    }
}

fn read_column(name: &str, database_type: &str, source: GridEditDriver) -> String {
    let instant = source == GridEditDriver::ClickHouse
        && clickhouse_value_type(database_type).starts_with("DateTime");
    if instant {
        format!("toTimeZone({name}, 'UTC')")
    } else {
        name.to_owned()
    }
}

fn empty_large_value(source: GridEditDriver, database_type: &str) -> Option<Value> {
    match database_type {
        _ if source != GridEditDriver::Oracle => None,
        "CLOB" | "NCLOB" => Some(Value::Text(String::new())),
        "BLOB" => Some(Value::Binary(Vec::new())),
        _ => None,
    }
}

fn row_query<'a>(
    source: GridEditDriver,
    from: &str,
    columns: impl Iterator<Item = (&'a str, &'a str, Option<&'a str>)>,
) -> Result<RowQuery> {
    let mut read = Vec::new();
    let mut flags = Vec::new();
    let mut large = Vec::new();
    for (index, (name, database_type, expression)) in columns.enumerate() {
        let name = quoted(name, source)?;
        if let Some(expression) = expression {
            read.push(expression.to_owned());
            continue;
        }
        read.push(read_column(&name, database_type, source));
        if let Some(empty) = empty_large_value(source, database_type) {
            flags.push(format!(
                "CASE WHEN DBMS_LOB.GETLENGTH({name}) = 0 THEN 1 END"
            ));
            large.push((index, empty));
        }
    }
    let columns = read.len();
    read.extend(flags);
    Ok(RowQuery {
        sql: format!("SELECT {} FROM {from}", read.join(", ")),
        columns,
        large,
    })
}

pub(crate) fn select_rows(source: GridEditDriver, table: &SourceTable) -> Result<RowQuery> {
    let columns = table.columns.iter();
    let columns = columns.map(|column| (column.name.as_str(), column.database_type.as_str(), None));
    row_query(source, &table.qualified_name, columns)
}

pub(crate) fn select_backup_rows(source: GridEditDriver, rows: &BackupRows) -> Result<RowQuery> {
    let columns = rows.columns.iter().map(|column| {
        let read = column.read.as_deref();
        (column.name.as_str(), column.database_type.as_str(), read)
    });
    row_query(source, &rows.source, columns)
}

pub(crate) fn same_column(driver: GridEditDriver, column: &BackupColumn) -> WrittenColumn {
    let kind = column_kind(driver, &column.database_type);
    let read_as_text = column.read.is_some();
    WrittenColumn {
        name: column.name.clone(),
        sql_type: column.database_type.clone(),
        stored: same_kind(driver, kind).filter(|_| !read_as_text),
        required: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GridEditDriver as D;

    fn product(driver: GridEditDriver) -> Product {
        Product { id: "test", driver }
    }

    fn column(name: &str, database_type: &str, key: bool) -> SourceColumn {
        SourceColumn {
            name: name.into(),
            database_type: database_type.into(),
            nullable: !key,
            key,
        }
    }

    fn table(name: &str, columns: Vec<SourceColumn>, parents: &[&str]) -> SourceTable {
        SourceTable {
            object: name.into(),
            label: name.into(),
            name: name.into(),
            qualified_name: name.into(),
            columns,
            foreign_keys: parents
                .iter()
                .map(|parent| SourceForeignKey {
                    columns: vec!["parent".into()],
                    target: (*parent).into(),
                    target_columns: vec!["id".into()],
                })
                .collect(),
        }
    }

    fn linked(name: &str, parents: &[&str]) -> SourceTable {
        let columns = vec![
            column("id", "INTEGER", true),
            column("parent", "INTEGER", false),
        ];
        table(name, columns, parents)
    }

    fn plan(source: D, target: D, tables: &[SourceTable]) -> MigrationPlan {
        plan_migration(product(source), product(target), tables).unwrap()
    }

    fn one_type(source: D, target: D, database_type: &str) -> (String, Vec<String>) {
        let columns = vec![column("v", database_type, false)];
        let plan = plan(source, target, &[table("t", columns, &[])]);
        (plan.tables[0].columns[0].sql_type.clone(), plan.notes)
    }

    #[test]
    fn a_parent_is_created_before_its_children_and_a_cycle_keeps_each_table() {
        let order = |tables| -> Vec<String> {
            let ordered = parents_first(tables);
            ordered.into_iter().map(|table| table.name).collect()
        };
        let chain = vec![
            linked("c", &["b"]),
            linked("b", &["a", "b"]),
            linked("a", &[]),
        ];
        assert_eq!(order(chain), ["a", "b", "c"]);
        assert_eq!(
            order(vec![linked("a", &["b"]), linked("b", &["a"])]),
            ["a", "b"]
        );
    }

    #[test]
    fn a_foreign_key_is_created_or_its_absence_is_noted() {
        let tables = [linked("parent", &[]), linked("child", &["parent"])];
        let inline = plan(D::Postgres, D::Sqlite, &tables);
        assert!(
            inline.tables[1]
                .create
                .contains("FOREIGN KEY (\"parent\") REFERENCES")
        );
        assert!(inline.tables[1].links.is_empty() && inline.notes.is_empty());
        let after = plan(D::Sqlite, D::Postgres, &tables);
        assert!(!after.tables[1].create.contains("FOREIGN KEY"));
        assert_eq!(
            after.tables[1].links,
            ["ALTER TABLE \"child\" ADD FOREIGN KEY (\"parent\") REFERENCES \"parent\" (\"id\")"]
        );
        for (target, tables, reason) in [
            (
                D::Postgres,
                &tables[1..],
                "its target table is not in the copy",
            ),
            (D::ClickHouse, &tables[..], "ClickHouse has no foreign keys"),
            (
                D::Duckdb,
                &[linked("child", &["child"])][..],
                "DuckDB cannot add rows that refer to each other",
            ),
        ] {
            let plan = plan(D::Sqlite, target, tables);
            assert!(plan.tables.iter().all(|table| table.links.is_empty()));
            assert_eq!(
                plan.notes,
                [format!(
                    "child: the foreign key on parent was not copied, because {reason}."
                )]
            );
        }
        let mut other = tables.clone();
        other[1].foreign_keys[0].target_columns = vec!["parent".into()];
        let notes = plan(D::Sqlite, D::Postgres, &other).notes;
        assert!(notes[0].contains("its target is not the primary key"));
    }

    #[test]
    fn a_type_that_the_target_cannot_create_is_rewritten() {
        for (driver, declared, created) in [
            (
                D::ClickHouse,
                "Nested(a Int32, b Array(String))",
                "Array(Tuple(a Int32, b Array(String)))",
            ),
            (D::ClickHouse, "Array(UInt8)", "Array(UInt8)"),
            (D::Mysql, "geomcollection", "geometrycollection"),
            (D::Postgres, "integer[]", "integer[]"),
        ] {
            let (sql, notes) = one_type(driver, driver, declared);
            assert_eq!(sql, created);
            assert!(notes.is_empty());
        }
    }

    #[test]
    fn a_lost_offset_and_a_changed_type_are_noted() {
        let utc =
            "t.v: each time became UTC, because the copy does not keep the offset of a value.";
        for (source, target, declared, expected) in [
            (D::SqlServer, D::Postgres, "datetimeoffset(7)", Some(utc)),
            (
                D::Oracle,
                D::Sqlite,
                "TIMESTAMP(6) WITH TIME ZONE",
                Some(utc),
            ),
            (D::Oracle, D::Oracle, "TIMESTAMP(6) WITH TIME ZONE", None),
            (
                D::Oracle,
                D::Sqlite,
                "TIMESTAMP(6) WITH LOCAL TIME ZONE",
                None,
            ),
            (D::Postgres, D::Sqlite, "timestamp with time zone", None),
            (
                D::Sqlite,
                D::Postgres,
                "ANY",
                Some("t.v: the type ANY became text."),
            ),
            (
                D::Sqlite,
                D::Postgres,
                "",
                Some("t.v: the column without a type became text."),
            ),
        ] {
            let (_, notes) = one_type(source, target, declared);
            assert_eq!(notes.first().map(String::as_str), expected, "{declared}");
        }
    }

    #[test]
    fn a_table_that_cannot_be_copied_whole_is_refused() {
        let refused = |source: D, tables: &[SourceTable]| {
            let plan = plan_migration(product(source), product(D::Sqlite), tables);
            plan.unwrap_err().message
        };
        let twice = [linked("a", &[]), linked("a", &[])];
        assert!(refused(D::Sqlite, &twice).starts_with("Two selected tables have the name a."));
        let empty = [table("a", Vec::new(), &[])];
        assert_eq!(refused(D::Sqlite, &empty), "The table a has no columns.");
        let unreadable = [table("a", vec![column("v", "BFILE", false)], &[])];
        assert!(refused(D::Oracle, &unreadable).contains("ChoscorDB cannot read the type BFILE."));
    }
    #[test]
    fn an_empty_large_value_of_oracle_is_not_read_as_null() {
        let columns = vec![
            column("a", "CLOB", false),
            column("b", "NUMBER(10)", false),
            column("c", "BLOB", false),
        ];
        let query = select_rows(D::Oracle, &table("t", columns, &[])).unwrap();
        assert_eq!(
            query.sql,
            "SELECT \"a\", \"b\", \"c\", CASE WHEN DBMS_LOB.GETLENGTH(\"a\") = 0 THEN 1 END, CASE WHEN DBMS_LOB.GETLENGTH(\"c\") = 0 THEN 1 END FROM t"
        );
        let (null, one, text) = (Value::Null, Value::Integer(1), Value::Text("x".into()));
        let mut rows: Vec<Row> = vec![
            vec![
                null.clone(),
                one.clone(),
                null.clone(),
                one.clone(),
                null.clone(),
            ],
            vec![
                text.clone(),
                null.clone(),
                null.clone(),
                null.clone(),
                one.clone(),
            ],
        ];
        query.restore_empty(&mut rows);
        let (no_text, no_bytes) = (Value::Text(String::new()), Value::Binary(Vec::new()));
        assert_eq!(rows[0], [no_text, one, null.clone()]);
        assert_eq!(rows[1], [text, null, no_bytes]);
        let plain = select_rows(D::Postgres, &linked("t", &[])).unwrap();
        assert_eq!(plain.sql, "SELECT \"id\", \"parent\" FROM t");
    }
}
