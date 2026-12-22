use crate::error::stale;
use crate::object::{Group, Key, Module, Relation, SqlServerObject, qualified, quote};
use crate::session::{Db, Texts};
use crate::value::sized;
use choscordb_driver_api::{
    CatalogWindow, Column, DriverError, ErrorKind, MAX_CATALOG_OBJECTS, MetadataAvailability,
    MetadataPage, MetadataProperty, ObjectId, ObjectKind, PRIMARY_KEY_POSITION, Result,
    SchemaObject, TableRef, catalog_limit, catalog_page, labelled_properties,
};
use mssql_tds::datatypes::sqltypes::SqlType;

const MAX_DEFINITION: usize = 256 * 1024;
const LOW_PRIORITY_SCHEMAS: &str = "s.name IN ('sys', 'INFORMATION_SCHEMA', 'guest')";
const ROLE_SCHEMAS: &str = "s.schema_id BETWEEN 16384 AND 16399";

macro_rules! yes_no {
    ($flag:literal) => {
        concat!("CASE WHEN ", $flag, " THEN 'Yes' ELSE 'No' END")
    };
}

const INDEX_COLUMNS: &str = "STUFF((SELECT ', ' + c.name + CASE WHEN ic.is_descending_key = 1 THEN ' DESC' ELSE '' END FROM sys.index_columns ic JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 0 ORDER BY ic.key_ordinal, ic.index_column_id FOR XML PATH(''), TYPE).value('.', 'nvarchar(max)'), 1, 2, '')";
const INCLUDED_COLUMNS: &str = "STUFF((SELECT ', ' + c.name FROM sys.index_columns ic JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 1 ORDER BY ic.index_column_id FOR XML PATH(''), TYPE).value('.', 'nvarchar(max)'), 1, 2, '')";
const INDEX_PROPERTIES: &[&str] = &[
    "Table",
    "Unique",
    "Type",
    "Columns",
    "Included columns",
    "Filter",
];

fn index_select(filter: &str) -> String {
    format!(
        "SELECT i.name, s.name, o.name, s.name + '.' + o.name, {}, i.type_desc, {INDEX_COLUMNS}, {INCLUDED_COLUMNS}, i.filter_definition FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE i.type > 0 AND i.is_hypothetical = 0 AND o.type IN ('U', 'V') AND {filter}",
        yes_no!("i.is_unique = 1")
    )
}

const PAGE: &str = " OFFSET @P2 ROWS FETCH NEXT @P3 ROWS ONLY";

fn objects_sql(types: &str, extra: &str) -> String {
    format!(
        "SELECT o.name{extra} FROM sys.objects o WHERE o.schema_id = SCHEMA_ID(@P1) AND o.type IN ({types}) ORDER BY o.name{PAGE}"
    )
}

fn group_sql(group: Group) -> (String, &'static [&'static str]) {
    const CHANGED: &str = ", CONVERT(varchar(19), o.modify_date, 120)";
    match group {
        Group::Tables => (objects_sql("'U'", ""), &[]),
        Group::Views => (objects_sql("'V'", ""), &[]),
        Group::Procedures => (objects_sql("'P', 'PC', 'X'", CHANGED), &["Last change"]),
        Group::Functions => (
            objects_sql(
                "'FN', 'IF', 'TF', 'FS', 'FT', 'AF'",
                ", o.type_desc, CONVERT(varchar(19), o.modify_date, 120)",
            ),
            &["Type", "Last change"],
        ),
        Group::Indexes => (
            index_select(
                "o.schema_id = SCHEMA_ID(@P1) AND o.is_ms_shipped = 0 ORDER BY i.name, o.name",
            ) + PAGE,
            INDEX_PROPERTIES,
        ),
        Group::Sequences => (
            format!(
                "SELECT q.name, TYPE_NAME(q.user_type_id), CONVERT(varchar(50), q.minimum_value), CONVERT(varchar(50), q.maximum_value), CONVERT(varchar(50), q.increment), {}, CONVERT(varchar(50), q.current_value) FROM sys.sequences q WHERE q.schema_id = SCHEMA_ID(@P1) ORDER BY q.name{PAGE}",
                yes_no!("q.is_cycling = 1")
            ),
            &[
                "Type",
                "Minimum",
                "Maximum",
                "Increment",
                "Cycle",
                "Current value",
            ],
        ),
    }
}

fn member(group: Group, name: TableRef) -> Option<(SqlServerObject, ObjectKind, bool)> {
    Some(match group {
        Group::Tables => (
            SqlServerObject::Relation(name, Relation::Table),
            ObjectKind::Table,
            true,
        ),
        Group::Views => (
            SqlServerObject::Relation(name, Relation::View),
            ObjectKind::View,
            true,
        ),
        Group::Sequences => (SqlServerObject::Sequence(name), ObjectKind::Sequence, false),
        Group::Procedures => (
            SqlServerObject::Module(name, Module::Procedure),
            ObjectKind::Function,
            false,
        ),
        Group::Functions => (
            SqlServerObject::Module(name, Module::Function),
            ObjectKind::Function,
            false,
        ),
        Group::Indexes => return None,
    })
}

pub(crate) fn required(value: Option<Option<String>>) -> Result<String> {
    value.flatten().ok_or_else(|| {
        DriverError::new(
            ErrorKind::Internal,
            "The SQL Server catalog returned an empty value",
        )
    })
}

pub(crate) fn yes(value: Option<Option<String>>) -> bool {
    value.flatten().as_deref() == Some("1")
}

pub(crate) fn bounded(rows: Vec<Texts>) -> Result<Vec<Texts>> {
    if rows.len() > MAX_CATALOG_OBJECTS {
        return Err(catalog_limit());
    }
    Ok(rows)
}

fn window_values(window: CatalogWindow) -> Result<[SqlType; 2]> {
    let number = |value: u64| {
        i64::try_from(value)
            .map(|value| SqlType::BigInt(Some(value)))
            .map_err(|_| catalog_limit())
    };
    Ok([number(window.skip())?, number(window.probe())?])
}

pub(crate) async fn load(db: &mut Db, parent: Option<&ObjectId>) -> Result<Vec<SchemaObject>> {
    let window = CatalogWindow::new(0, MAX_CATALOG_OBJECTS as u32)?;
    let page = load_page(db, parent, window).await?;
    if page.next_offset.is_some() {
        return Err(catalog_limit());
    }
    Ok(page.objects)
}

pub(crate) async fn load_page(
    db: &mut Db,
    parent: Option<&ObjectId>,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    let Some(parent) = parent else {
        return schemas(db, window).await;
    };
    let (objects, next) = match SqlServerObject::parse(parent)? {
        SqlServerObject::Schema(schema) => {
            schema_exists(db, &schema).await?;
            window.slice(
                Group::ALL
                    .into_iter()
                    .map(|group| {
                        SchemaObject::node(
                            SqlServerObject::Group(schema.clone(), group).id(),
                            Some(parent),
                            group.label(),
                            "",
                            ObjectKind::Group,
                            true,
                        )
                    })
                    .collect(),
            )
        }
        SqlServerObject::Group(schema, group) => {
            return group_page(db, parent, schema, group, window).await;
        }
        SqlServerObject::Relation(table, _) => {
            window.slice(relation_children(db, parent, &table).await?)
        }
        _ => (Vec::new(), None),
    };
    catalog_page(objects, next)
}

async fn schema_exists(db: &mut Db, schema: &str) -> Result<()> {
    db.first("SELECT 1 WHERE SCHEMA_ID(@P1) IS NOT NULL", &[schema])
        .await?
        .map(drop)
        .ok_or_else(|| stale("schema"))
}

async fn schemas(db: &mut Db, window: CatalogWindow) -> Result<MetadataPage> {
    let rows = db
        .typed_rows(
            format!(
                "SELECT s.name, USER_NAME(s.principal_id) FROM sys.schemas s WHERE NOT ({ROLE_SCHEMAS}) ORDER BY CASE WHEN {LOW_PRIORITY_SCHEMAS} THEN 1 ELSE 0 END, s.name OFFSET @P1 ROWS FETCH NEXT @P2 ROWS ONLY"
            ),
            window_values(window)?.into(),
        )
        .await?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next())?;
            let qualified = quote(&name);
            Ok(SchemaObject::node(
                SqlServerObject::Schema(name.clone()).id(),
                None,
                name,
                qualified,
                ObjectKind::Schema,
                true,
            )
            .with_properties(labelled_properties(&["Owner"], values)))
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

async fn group_page(
    db: &mut Db,
    parent: &ObjectId,
    schema: String,
    group: Group,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    schema_exists(db, &schema).await?;
    let (sql, properties) = group_sql(group);
    let [skip, take] = window_values(window)?;
    let schema_value = crate::session::text_parameter(Some(&schema));
    let rows = db.typed_rows(sql, vec![schema_value, skip, take]).await?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| {
            if group == Group::Indexes {
                return index_node(parent, row);
            }
            let mut values = row.into_iter();
            let name = TableRef::new(schema.clone(), required(values.next())?);
            let label = name.name.clone();
            let full = qualified(&name);
            let (target, kind, children) = member(group, name).ok_or_else(catalog_limit)?;
            Ok(
                SchemaObject::node(target.id(), Some(parent), label, full, kind, children)
                    .with_properties(labelled_properties(properties, values)),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

fn index_node(parent: &ObjectId, row: Texts) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let name = required(values.next())?;
    let table = TableRef::new(required(values.next())?, required(values.next())?);
    let quoted = quote(&name);
    Ok(SchemaObject::node(
        SqlServerObject::Index(table, name.clone()).id(),
        Some(parent),
        name,
        quoted,
        ObjectKind::Index,
        false,
    )
    .with_properties(labelled_properties(INDEX_PROPERTIES, values)))
}

pub(crate) const COLUMN_TYPE: &str = "CASE WHEN t.is_user_defined = 1 AND t.is_assembly_type = 0 THEN TYPE_NAME(c.system_type_id) ELSE t.name END, c.max_length, c.precision, c.scale";
pub(crate) const COLUMN_FROM: &str =
    "FROM sys.all_columns c JOIN sys.types t ON t.user_type_id = c.user_type_id";
const PRIMARY_POSITION: &str = "(SELECT ic.key_ordinal FROM sys.indexes k JOIN sys.index_columns ic ON ic.object_id = k.object_id AND ic.index_id = k.index_id WHERE k.object_id = c.object_id AND k.is_primary_key = 1 AND ic.column_id = c.column_id AND ic.key_ordinal > 0)";

pub(crate) struct ColumnType {
    pub(crate) name: String,
    pub(crate) precision: Option<u32>,
    pub(crate) scale: Option<i32>,
}

pub(crate) fn column_type(values: &mut impl Iterator<Item = Option<String>>) -> Result<ColumnType> {
    let base = required(values.next())?;
    let mut number = || -> Result<i32> {
        required(values.next())?.parse().map_err(|_| {
            DriverError::new(
                ErrorKind::Internal,
                "The SQL Server catalog returned an invalid number",
            )
        })
    };
    let (length, precision, scale) = (number()?, number()?, number()?);
    let bytes = usize::try_from(length).ok();
    let mut exact = (None, None);
    let name = match base.as_str() {
        "timestamp" => "rowversion".into(),
        "nchar" | "nvarchar" => sized(&base, bytes.map(|bytes| bytes / 2)),
        "char" | "varchar" | "binary" | "varbinary" => sized(&base, bytes),
        "decimal" | "numeric" => {
            exact = (u32::try_from(precision).ok(), Some(scale));
            format!("{base}({precision},{scale})")
        }
        "time" | "datetime2" | "datetimeoffset" => format!("{base}({scale})"),
        _ => base,
    };
    Ok(ColumnType {
        name,
        precision: exact.0,
        scale: exact.1,
    })
}

fn column_node(parent: &ObjectId, table: &TableRef, row: Texts) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let name = required(values.next())?;
    let ColumnType {
        name: database_type,
        precision,
        scale,
    } = column_type(&mut values)?;
    let nullable = yes(values.next());
    let column = Column {
        name: name.clone(),
        timezone: database_type
            .starts_with("datetimeoffset")
            .then(|| "with time zone".into()),
        database_type,
        precision,
        scale,
        nullable: Some(nullable),
    };
    let default = values.next().flatten();
    let position = values.next().flatten();
    let mut properties = vec![
        MetadataProperty::available("Default", default.as_deref().unwrap_or("No default")),
        MetadataProperty::available(PRIMARY_KEY_POSITION, position.as_deref().unwrap_or("0")),
    ];
    properties.extend(labelled_properties(
        &["Identity", "Generated", "Collation", "Comment"],
        values,
    ));
    Ok(SchemaObject::node(
        SqlServerObject::Column(table.clone(), name.clone()).id(),
        Some(parent),
        name.clone(),
        format!("{}.{}", qualified(table), quote(&name)),
        ObjectKind::Column,
        false,
    )
    .with_column(column)
    .with_properties(properties))
}

pub(crate) fn key_kind(code: &str) -> Option<Key> {
    match code.trim() {
        "PK" => Some(Key::Primary),
        "UQ" => Some(Key::Unique),
        "F" => Some(Key::Foreign),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct KeyDefinition {
    pub(crate) name: String,
    pub(crate) key: Key,
    pub(crate) columns: Vec<String>,
    pub(crate) clustered: Option<bool>,
    pub(crate) target: Option<TableRef>,
    pub(crate) target_columns: Vec<String>,
    pub(crate) actions: String,
}

pub(crate) const KEYS_SQL: &str = "SELECT k.name, k.type, c.name, CASE i.type WHEN 1 THEN 1 ELSE 0 END, NULL, NULL, NULL, NULL, NULL, ic.key_ordinal AS position FROM sys.key_constraints k JOIN sys.indexes i ON i.object_id = k.parent_object_id AND i.index_id = k.unique_index_id JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.key_ordinal > 0 JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE k.parent_object_id = OBJECT_ID(@P1) UNION ALL SELECT f.name, f.type, c.name, NULL, SCHEMA_NAME(r.schema_id), r.name, rc.name, f.delete_referential_action_desc, f.update_referential_action_desc, fc.constraint_column_id FROM sys.foreign_keys f JOIN sys.foreign_key_columns fc ON fc.constraint_object_id = f.object_id JOIN sys.columns c ON c.object_id = fc.parent_object_id AND c.column_id = fc.parent_column_id JOIN sys.tables r ON r.object_id = f.referenced_object_id JOIN sys.columns rc ON rc.object_id = fc.referenced_object_id AND rc.column_id = fc.referenced_column_id WHERE f.parent_object_id = OBJECT_ID(@P1) ORDER BY 2 DESC, 1, position";

fn action(event: &str, code: Option<String>) -> String {
    match code.as_deref() {
        None | Some("NO_ACTION") => String::new(),
        Some(code) => format!(" ON {event} {}", code.replace('_', " ")),
    }
}

pub(crate) fn keys(rows: Vec<Texts>) -> Result<Vec<KeyDefinition>> {
    let mut keys: Vec<KeyDefinition> = Vec::new();
    for row in rows {
        let mut values = row.into_iter();
        let name = required(values.next())?;
        let Some(key) = key_kind(&required(values.next())?) else {
            continue;
        };
        let column = required(values.next())?;
        let mut next = || values.next().flatten();
        let clustered = next().map(|flag| flag == "1");
        let target = next().zip(next());
        let target_column = next();
        let actions = action("DELETE", next()) + &action("UPDATE", next());
        if keys.last().is_none_or(|last| last.name != name) {
            keys.push(KeyDefinition {
                name,
                key,
                columns: Vec::new(),
                clustered,
                target: target.map(|(schema, table)| TableRef::new(schema, table)),
                target_columns: Vec::new(),
                actions,
            });
        }
        if let Some(last) = keys.last_mut() {
            last.columns.push(column);
            last.target_columns.extend(target_column);
        }
    }
    Ok(keys)
}

pub(crate) fn column_list(columns: &[String]) -> String {
    columns
        .iter()
        .map(|column| quote(column))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn key_definition(key: &KeyDefinition) -> String {
    let columns = column_list(&key.columns);
    let clustered = match key.clustered {
        Some(true) => " CLUSTERED",
        Some(false) => " NONCLUSTERED",
        None => "",
    };
    match (key.key, &key.target) {
        (Key::Primary, _) => format!("PRIMARY KEY{clustered} ({columns})"),
        (Key::Unique, _) => format!("UNIQUE{clustered} ({columns})"),
        (Key::Foreign, Some(target)) => format!(
            "FOREIGN KEY ({columns}) REFERENCES {} ({}){}",
            qualified(target),
            column_list(&key.target_columns),
            key.actions
        ),
        (Key::Foreign, None) => format!("FOREIGN KEY ({columns})"),
    }
}

fn key_node(parent: &ObjectId, table: &TableRef, key: KeyDefinition) -> SchemaObject {
    let kind = match key.key {
        Key::Primary => ObjectKind::PrimaryKey,
        Key::Foreign => ObjectKind::ForeignKey,
        Key::Unique => ObjectKind::UniqueKey,
    };
    SchemaObject::node(
        SqlServerObject::Key(TableRef::new(&table.schema, &key.name), key.key).id(),
        Some(parent),
        &key.name,
        quote(&key.name),
        kind,
        false,
    )
    .with_properties(vec![MetadataProperty::available(
        "Definition",
        key_definition(&key),
    )])
}

fn trigger_node(parent: &ObjectId, table: &TableRef, row: Texts) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let trigger = TableRef::new(&table.schema, required(values.next())?);
    let definition = values.next().flatten();
    let mut properties = labelled_properties(&["Timing", "Event", "Status"], values);
    let unavailable = |reason: String| MetadataProperty {
        name: "Definition".into(),
        value: String::new(),
        availability: MetadataAvailability::Unavailable,
        reason,
    };
    properties.push(match definition {
        None => unavailable("The trigger is encrypted or your login cannot read it.".into()),
        Some(text) if text.len() > MAX_DEFINITION => unavailable(format!(
            "The trigger has {} bytes. ChoscorDB shows triggers up to {MAX_DEFINITION} bytes.",
            text.len()
        )),
        Some(text) => MetadataProperty::available("Definition", text),
    });
    Ok(SchemaObject::node(
        SqlServerObject::Module(trigger.clone(), Module::Trigger).id(),
        Some(parent),
        &trigger.name,
        qualified(&trigger),
        ObjectKind::Trigger,
        false,
    )
    .with_properties(properties))
}

pub(crate) async fn relation_exists(db: &mut Db, table: &TableRef) -> Result<()> {
    db.first(
        "SELECT 1 FROM sys.all_objects WHERE object_id = OBJECT_ID(@P1) AND type IN ('U', 'V', 'S', 'IT')",
        &[&qualified(table)],
    )
    .await?
    .map(drop)
    .ok_or_else(|| stale("table or view"))
}

async fn relation_children(
    db: &mut Db,
    parent: &ObjectId,
    table: &TableRef,
) -> Result<Vec<SchemaObject>> {
    relation_exists(db, table).await?;
    let name = qualified(table);
    let columns = db
        .rows(
            format!(
                "SELECT c.name, {COLUMN_TYPE}, c.is_nullable, d.definition, {PRIMARY_POSITION}, {}, CASE WHEN c.is_computed = 1 THEN 'Computed: ' + ISNULL(x.definition, '') WHEN c.generated_always_type > 0 THEN c.generated_always_type_desc COLLATE DATABASE_DEFAULT WHEN c.system_type_id = 189 THEN 'Row version' ELSE 'No' END, c.collation_name, CONVERT(nvarchar(4000), e.value) {COLUMN_FROM} LEFT JOIN sys.default_constraints d ON d.object_id = c.default_object_id LEFT JOIN sys.computed_columns x ON x.object_id = c.object_id AND x.column_id = c.column_id LEFT JOIN sys.extended_properties e ON e.class = 1 AND e.major_id = c.object_id AND e.minor_id = c.column_id AND e.name = 'MS_Description' WHERE c.object_id = OBJECT_ID(@P1) ORDER BY c.column_id",
                yes_no!("c.is_identity = 1")
            ),
            &[&name],
        )
        .await?;
    let key_rows = db.rows(KEYS_SQL, &[&name]).await?;
    let indexes = db
        .rows(
            index_select("i.object_id = OBJECT_ID(@P1) ORDER BY i.name"),
            &[&name],
        )
        .await?;
    let triggers = db
        .rows(
            "SELECT t.name, m.definition, CASE WHEN t.is_instead_of_trigger = 1 THEN 'INSTEAD OF' ELSE 'AFTER' END, STUFF((SELECT ', ' + e.type_desc FROM sys.trigger_events e WHERE e.object_id = t.object_id ORDER BY e.type FOR XML PATH('')), 1, 2, ''), CASE WHEN t.is_disabled = 1 THEN 'Disabled' ELSE 'Enabled' END FROM sys.triggers t LEFT JOIN sys.sql_modules m ON m.object_id = t.object_id WHERE t.parent_id = OBJECT_ID(@P1) ORDER BY t.name",
            &[&name],
        )
        .await?;
    let mut children = Vec::new();
    for row in bounded(columns)? {
        children.push(column_node(parent, table, row)?);
    }
    for key in keys(bounded(key_rows)?)? {
        children.push(key_node(parent, table, key));
    }
    for row in bounded(indexes)? {
        children.push(index_node(parent, row)?);
    }
    for row in bounded(triggers)? {
        children.push(trigger_node(parent, table, row)?);
    }
    if children.len() > MAX_CATALOG_OBJECTS {
        return Err(catalog_limit());
    }
    Ok(children)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(values: &[&str]) -> Texts {
        values.iter().map(|value| Some((*value).into())).collect()
    }

    #[test]
    fn catalog_types_become_declared_type_text() {
        for (values, expected) in [
            (["nvarchar", "100", "0", "0"], "nvarchar(50)"),
            (["nvarchar", "-1", "0", "0"], "nvarchar(max)"),
            (["varchar", "20", "0", "0"], "varchar(20)"),
            (["varbinary", "-1", "0", "0"], "varbinary(max)"),
            (["decimal", "9", "10", "2"], "decimal(10,2)"),
            (["datetime2", "8", "27", "7"], "datetime2(7)"),
            (["timestamp", "8", "0", "0"], "rowversion"),
            (["int", "4", "10", "0"], "int"),
            (["geography", "-1", "0", "0"], "geography"),
        ] {
            let found = column_type(&mut some(&values).into_iter()).unwrap();
            assert_eq!(found.name, expected);
        }
    }

    #[test]
    fn constraint_rows_group_into_key_definitions() {
        let primary = |column: &str| {
            let mut row = some(&["pk", "PK", column, "1"]);
            row.extend([None, None, None, None, None, Some("1".into())]);
            row
        };
        let foreign = |column: &str, target: &str| {
            let mut row = some(&["fk", "F ", column]);
            row.push(None);
            row.extend(some(&[
                "dbo",
                "parent",
                target,
                "CASCADE",
                "NO_ACTION",
                "1",
            ]));
            row
        };
        let grouped = keys(vec![
            primary("a"),
            primary("b"),
            foreign("x", "id"),
            foreign("y", "code"),
        ])
        .unwrap();
        assert_eq!(
            grouped.iter().map(key_definition).collect::<Vec<_>>(),
            [
                "PRIMARY KEY CLUSTERED (\"a\", \"b\")",
                "FOREIGN KEY (\"x\", \"y\") REFERENCES \"dbo\".\"parent\" (\"id\", \"code\") ON DELETE CASCADE",
            ]
        );
    }
}
