use crate::object::{Group, Key, Name, OracleObject, Relation, Routine, quote};
use crate::session::{Guard, call};
use choscordb_driver_api::{
    Column, DriverError, ErrorKind, MetadataAvailability, MetadataPage, MetadataProperty, ObjectId,
    ObjectKind, PRIMARY_KEY_POSITION, Result, SchemaObject,
};
use oracle::sql_type::ToSql;
use std::sync::Arc;

pub(crate) const MAX_OBJECTS: usize = 10_000;
pub(crate) const MAX_TEXT: usize = 1024 * 1024;
const MAX_DEFINITION: usize = 256 * 1024;

macro_rules! table_filter {
    () => {
        "t.dropped='NO' AND t.nested='NO' AND t.secondary='N' AND (t.iot_type IS NULL OR t.iot_type='IOT') AND NOT EXISTS (SELECT 1 FROM all_mviews m WHERE m.owner=t.owner AND m.mview_name=t.table_name)"
    };
}
pub(crate) use table_filter;

macro_rules! index_select {
    ($filter:literal) => {
        concat!(
            "SELECT i.owner, i.index_name, i.table_owner || '.' || i.table_name, CASE i.uniqueness WHEN 'UNIQUE' THEN 'Yes' ELSE 'No' END, i.index_type, (SELECT LISTAGG(c.column_name, ', ' ON OVERFLOW TRUNCATE) WITHIN GROUP (ORDER BY c.column_position) FROM all_ind_columns c WHERE c.index_owner=i.owner AND c.index_name=i.index_name), i.status FROM all_indexes i WHERE i.index_type <> 'LOB' AND ",
            $filter
        )
    };
}

macro_rules! routine_select {
    ($kind:literal) => {
        concat!(
            "SELECT o.owner, o.object_name, o.status, TO_CHAR(o.last_ddl_time, 'YYYY-MM-DD HH24:MI:SS') FROM all_objects o WHERE o.owner=:1 AND o.object_type='",
            $kind,
            "' ORDER BY o.object_name OFFSET :2 ROWS FETCH NEXT :3 ROWS ONLY"
        )
    };
}

const PAGE: &str = " OFFSET :2 ROWS FETCH NEXT :3 ROWS ONLY";
const INDEX_PROPERTIES: &[&str] = &["Table", "Unique", "Type", "Columns", "Status"];
const ROUTINE_PROPERTIES: &[&str] = &["Status", "Last DDL time"];

struct Catalog {
    sql: String,
    properties: &'static [&'static str],
}

fn catalog(group: Group) -> Catalog {
    let (sql, properties): (String, &'static [&'static str]) = match group {
        Group::Tables => (
            concat!(
                "SELECT t.owner, t.table_name FROM all_tables t WHERE t.owner=:1 AND ",
                table_filter!(),
                " ORDER BY t.table_name"
            )
            .to_owned()
                + PAGE,
            &[],
        ),
        Group::Views => (
            format!(
                "SELECT v.owner, v.view_name FROM all_views v WHERE v.owner=:1 ORDER BY v.view_name{PAGE}"
            ),
            &[],
        ),
        Group::MaterializedViews => (
            format!(
                "SELECT m.owner, m.mview_name, 'materialized_view', m.refresh_method, m.staleness FROM all_mviews m WHERE m.owner=:1 ORDER BY m.mview_name{PAGE}"
            ),
            &["Relation subtype", "Refresh method", "Staleness"],
        ),
        Group::Indexes => (
            index_select!("i.owner=:1 ORDER BY i.index_name").to_owned() + PAGE,
            INDEX_PROPERTIES,
        ),
        Group::Sequences => (
            format!(
                "SELECT s.sequence_owner, s.sequence_name, TO_CHAR(s.min_value), TO_CHAR(s.max_value), TO_CHAR(s.increment_by), TO_CHAR(s.cache_size), CASE s.cycle_flag WHEN 'Y' THEN 'Yes' ELSE 'No' END, TO_CHAR(s.last_number) FROM all_sequences s WHERE s.sequence_owner=:1 AND NOT EXISTS (SELECT 1 FROM all_tab_identity_cols i WHERE i.owner=s.sequence_owner AND i.sequence_name=s.sequence_name) ORDER BY s.sequence_name{PAGE}"
            ),
            &[
                "Minimum",
                "Maximum",
                "Increment",
                "Cache",
                "Cycle",
                "Last number",
            ],
        ),
        Group::Procedures => (routine_select!("PROCEDURE").to_owned(), ROUTINE_PROPERTIES),
        Group::Functions => (routine_select!("FUNCTION").to_owned(), ROUTINE_PROPERTIES),
        Group::Packages => (routine_select!("PACKAGE").to_owned(), ROUTINE_PROPERTIES),
    };
    Catalog { sql, properties }
}

fn member(group: Group, name: Name) -> (OracleObject, ObjectKind, bool) {
    match group {
        Group::Tables => (
            OracleObject::Relation(name, Relation::Table),
            ObjectKind::Table,
            true,
        ),
        Group::Views => (
            OracleObject::Relation(name, Relation::View),
            ObjectKind::View,
            true,
        ),
        Group::MaterializedViews => (
            OracleObject::Relation(name, Relation::MaterializedView),
            ObjectKind::View,
            true,
        ),
        Group::Indexes => (OracleObject::Index(name), ObjectKind::Index, false),
        Group::Sequences => (OracleObject::Sequence(name), ObjectKind::Sequence, false),
        Group::Procedures => (
            OracleObject::Routine(name, Routine::Procedure),
            ObjectKind::Function,
            false,
        ),
        Group::Functions => (
            OracleObject::Routine(name, Routine::Function),
            ObjectKind::Function,
            false,
        ),
        Group::Packages => (
            OracleObject::Routine(name, Routine::Package),
            ObjectKind::Function,
            false,
        ),
    }
}

pub(crate) fn limit() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "Oracle metadata exceeds the display limit",
    )
}

fn stale(what: &str) -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        format!("The Oracle {what} no longer exists"),
    )
}

type Texts = Vec<Option<String>>;

fn texts(row: &oracle::Row) -> oracle::Result<Texts> {
    (0..row.sql_values().len())
        .map(|index| row.get::<usize, Option<String>>(index))
        .collect()
}

pub(crate) fn text_rows(
    conn: &oracle::Connection,
    sql: &str,
    params: &[&dyn ToSql],
) -> oracle::Result<Vec<Texts>> {
    conn.query(sql, params)?
        .take(MAX_OBJECTS + 1)
        .map(|row| texts(&row?))
        .collect()
}

pub(crate) fn typed_rows<T: oracle::RowValue>(
    conn: &oracle::Connection,
    sql: &str,
    params: &[&dyn ToSql],
) -> oracle::Result<Vec<T>> {
    conn.query_as::<T>(sql, params)?
        .take(MAX_OBJECTS + 1)
        .collect()
}

pub(crate) fn bounded<T>(rows: Vec<T>) -> Result<Vec<T>> {
    if rows.len() > MAX_OBJECTS {
        return Err(limit());
    }
    Ok(rows)
}

fn exists(conn: &oracle::Connection, sql: &str, params: &[&dyn ToSql]) -> oracle::Result<bool> {
    conn.query_row_as::<i64>(sql, params).map(|count| count > 0)
}

fn schema_exists(conn: &oracle::Connection, owner: &str) -> oracle::Result<bool> {
    exists(
        conn,
        "SELECT COUNT(*) FROM all_users WHERE username=:1",
        &[&owner],
    )
}

fn node(
    target: &OracleObject,
    parent: Option<&ObjectId>,
    name: String,
    qualified_name: String,
    kind: ObjectKind,
    has_children: bool,
) -> SchemaObject {
    SchemaObject {
        id: target.id(),
        parent: parent.cloned(),
        name,
        qualified_name,
        kind,
        has_children,
        column: None,
        properties: Vec::new(),
    }
}

fn required(value: Option<String>) -> Result<String> {
    value.ok_or_else(|| {
        DriverError::new(
            ErrorKind::Internal,
            "The Oracle catalog returned an empty object name",
        )
    })
}

fn labelled(
    labels: &[&str],
    values: impl IntoIterator<Item = Option<String>>,
) -> Vec<MetadataProperty> {
    labels
        .iter()
        .zip(values)
        .filter_map(|(label, value)| value.map(|value| MetadataProperty::available(label, value)))
        .collect()
}

fn window<T>(items: Vec<T>, offset: u64, limit: u32) -> Result<(Vec<T>, Option<u64>)> {
    let start = usize::try_from(offset)
        .map_err(|_| DriverError::new(ErrorKind::InvalidInput, "Invalid metadata offset"))?;
    let end = start.saturating_add(limit as usize);
    let next = (end < items.len()).then_some(end as u64);
    Ok((
        items.into_iter().skip(start).take(limit as usize).collect(),
        next,
    ))
}

fn checked_page(objects: Vec<SchemaObject>, next_offset: Option<u64>) -> Result<MetadataPage> {
    let bytes: usize = objects
        .iter()
        .map(|object| {
            object.id.0.len()
                + object.name.len()
                + object.qualified_name.len()
                + object
                    .column
                    .as_ref()
                    .map_or(0, |column| column.database_type.len())
                + object
                    .properties
                    .iter()
                    .map(|property| {
                        property.name.len() + property.value.len() + property.reason.len()
                    })
                    .sum::<usize>()
        })
        .sum();
    if bytes > MAX_TEXT {
        return Err(limit());
    }
    Ok(MetadataPage {
        objects,
        next_offset,
    })
}

fn page_binds(offset: u64, limit: u32) -> Result<(i64, i64)> {
    let offset = i64::try_from(offset)
        .map_err(|_| DriverError::new(ErrorKind::InvalidInput, "Invalid metadata offset"))?;
    Ok((offset, i64::from(limit) + 1))
}

fn paged(mut rows: Vec<Texts>, offset: u64, limit: u32) -> (Vec<Texts>, Option<u64>) {
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    (rows, more.then(|| offset.saturating_add(u64::from(limit))))
}

pub(crate) async fn load(
    conn: &Arc<oracle::Connection>,
    parent: Option<&ObjectId>,
) -> Result<Vec<SchemaObject>> {
    let page = load_page(conn, parent, 0, MAX_OBJECTS as u32).await?;
    if page.next_offset.is_some() {
        return Err(limit());
    }
    Ok(page.objects)
}

pub(crate) async fn load_page(
    conn: &Arc<oracle::Connection>,
    parent: Option<&ObjectId>,
    offset: u64,
    limit: u32,
) -> Result<MetadataPage> {
    if limit == 0 || limit as usize > MAX_OBJECTS {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Invalid metadata page size",
        ));
    }
    let Some(parent) = parent else {
        return schemas(conn, offset, limit).await;
    };
    match OracleObject::parse(parent)? {
        OracleObject::Schema(owner) => {
            let found = call(conn, Guard::NONE, {
                let owner = owner.clone();
                move |conn| schema_exists(conn, &owner)
            })
            .await?;
            if !found {
                return Err(stale("schema"));
            }
            let groups = Group::ALL
                .into_iter()
                .map(|group| {
                    node(
                        &OracleObject::Group(owner.clone(), group),
                        Some(parent),
                        group.label().into(),
                        String::new(),
                        ObjectKind::Group,
                        true,
                    )
                })
                .collect();
            let (objects, next) = window(groups, offset, limit)?;
            checked_page(objects, next)
        }
        OracleObject::Group(owner, group) => {
            group_page(conn, parent, owner, group, offset, limit).await
        }
        OracleObject::Relation(table, _) => {
            let children = relation_children(conn, parent, table).await?;
            let (objects, next) = window(children, offset, limit)?;
            checked_page(objects, next)
        }
        _ => checked_page(Vec::new(), None),
    }
}

async fn schemas(conn: &Arc<oracle::Connection>, offset: u64, limit: u32) -> Result<MetadataPage> {
    let (skip, take) = page_binds(offset, limit)?;
    let rows = call(conn, Guard::NONE, move |conn| {
        text_rows(
            conn,
            "SELECT u.username, CASE u.oracle_maintained WHEN 'Y' THEN 'Yes' ELSE 'No' END FROM all_users u ORDER BY CASE u.oracle_maintained WHEN 'Y' THEN 1 ELSE 0 END, u.username OFFSET :1 ROWS FETCH NEXT :2 ROWS ONLY",
            &[&skip, &take],
        )
    })
    .await?;
    let (rows, next) = paged(rows, offset, limit);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next().flatten())?;
            let mut schema = node(
                &OracleObject::Schema(name.clone()),
                None,
                name.clone(),
                quote(&name),
                ObjectKind::Schema,
                true,
            );
            schema.properties = labelled(&["Oracle maintained"], values);
            Ok(schema)
        })
        .collect::<Result<Vec<_>>>()?;
    checked_page(objects, next)
}

async fn group_page(
    conn: &Arc<oracle::Connection>,
    parent: &ObjectId,
    owner: String,
    group: Group,
    offset: u64,
    limit: u32,
) -> Result<MetadataPage> {
    let Catalog { sql, properties } = catalog(group);
    let (skip, take) = page_binds(offset, limit)?;
    let rows = call(conn, Guard::NONE, move |conn| {
        if !schema_exists(conn, &owner)? {
            return Ok(None);
        }
        text_rows(conn, &sql, &[&owner, &skip, &take]).map(Some)
    })
    .await?
    .ok_or_else(|| stale("schema"))?;
    let (rows, next) = paged(rows, offset, limit);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let owner = required(values.next().flatten())?;
            let name = Name::new(owner, required(values.next().flatten())?);
            let qualified = name.qualified();
            let label = name.name.clone();
            let (target, kind, has_children) = member(group, name);
            let mut item = node(&target, Some(parent), label, qualified, kind, has_children);
            item.properties = labelled(properties, values);
            Ok(item)
        })
        .collect::<Result<Vec<_>>>()?;
    checked_page(objects, next)
}

type ColumnRow = (
    String,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    String,
    Option<String>,
    String,
    String,
    Option<i64>,
);

type KeyRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

type TriggerRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

struct RelationRows {
    columns: Vec<ColumnRow>,
    keys: Vec<KeyRow>,
    indexes: Vec<Texts>,
    triggers: Vec<TriggerRow>,
}

const COLUMNS_SQL: &str = "SELECT c.column_name, c.data_type, c.data_length, c.char_length, c.char_used, c.data_precision, c.data_scale, c.nullable, c.data_default_vc, c.identity_column, c.virtual_column, (SELECT kc.position FROM all_constraints k JOIN all_cons_columns kc ON kc.owner=k.owner AND kc.constraint_name=k.constraint_name AND kc.table_name=k.table_name WHERE k.owner=c.owner AND k.table_name=c.table_name AND k.constraint_type='P' AND kc.column_name=c.column_name) FROM all_tab_cols c WHERE c.owner=:1 AND c.table_name=:2 AND c.hidden_column='NO' ORDER BY c.column_id";

const KEYS_SQL: &str = "SELECT k.constraint_name, k.constraint_type, kc.column_name, rc.owner, rc.table_name, rc.column_name FROM all_constraints k JOIN all_cons_columns kc ON kc.owner=k.owner AND kc.constraint_name=k.constraint_name AND kc.table_name=k.table_name LEFT JOIN all_cons_columns rc ON rc.owner=k.r_owner AND rc.constraint_name=k.r_constraint_name AND rc.position=kc.position WHERE k.owner=:1 AND k.table_name=:2 AND k.constraint_type IN ('P','R','U') ORDER BY k.constraint_name, kc.position";

const TRIGGERS_SQL: &str = "SELECT t.owner, t.trigger_name, t.trigger_type, t.triggering_event, t.status, t.description, t.when_clause, t.trigger_body FROM all_triggers t WHERE t.table_owner=:1 AND t.table_name=:2 AND t.base_object_type IN ('TABLE','VIEW') ORDER BY t.trigger_name";

async fn relation_children(
    conn: &Arc<oracle::Connection>,
    parent: &ObjectId,
    table: Name,
) -> Result<Vec<SchemaObject>> {
    let (owner, name) = (table.owner.clone(), table.name.clone());
    let rows = call(conn, Guard::NONE, move |conn| {
        let binds: [&dyn ToSql; 2] = [&owner, &name];
        if !exists(
            conn,
            "SELECT COUNT(*) FROM all_objects WHERE owner=:1 AND object_name=:2 AND object_type IN ('TABLE','VIEW','MATERIALIZED VIEW')",
            &binds,
        )? {
            return Ok(None);
        }
        Ok(Some(RelationRows {
            columns: typed_rows(conn, COLUMNS_SQL, &binds)?,
            keys: typed_rows(conn, KEYS_SQL, &binds)?,
            indexes: text_rows(
                conn,
                index_select!("i.table_owner=:1 AND i.table_name=:2 ORDER BY i.index_name"),
                &binds,
            )?,
            triggers: typed_rows(conn, TRIGGERS_SQL, &binds)?,
        }))
    })
    .await?
    .ok_or_else(|| stale("table or view"))?;
    let mut children = Vec::new();
    for row in bounded(rows.columns)? {
        children.push(column_node(parent, &table, row));
    }
    for key in keys(bounded(rows.keys)?) {
        children.push(key_node(parent, &table, key));
    }
    for row in bounded(rows.indexes)? {
        let mut values = row.into_iter();
        let owner = required(values.next().flatten())?;
        let index = Name::new(owner, required(values.next().flatten())?);
        let mut item = node(
            &OracleObject::Index(index.clone()),
            Some(parent),
            index.name.clone(),
            index.qualified(),
            ObjectKind::Index,
            false,
        );
        item.properties = labelled(INDEX_PROPERTIES, values);
        children.push(item);
    }
    for row in bounded(rows.triggers)? {
        children.push(trigger_node(parent, row));
    }
    if children.len() > MAX_OBJECTS {
        return Err(limit());
    }
    Ok(children)
}

pub(crate) fn column_type(
    data_type: &str,
    data_length: Option<i64>,
    char_length: Option<i64>,
    char_used: Option<&str>,
    precision: Option<i64>,
    scale: Option<i64>,
) -> (String, Option<u32>, Option<i32>) {
    let national = matches!(data_type, "NVARCHAR2" | "NCHAR");
    match data_type {
        "VARCHAR2" | "NVARCHAR2" | "CHAR" | "NCHAR" => {
            let length = char_length.or(data_length).unwrap_or(0);
            let unit = if !national && char_used == Some("C") {
                " CHAR"
            } else {
                ""
            };
            (format!("{data_type}({length}{unit})"), None, None)
        }
        "RAW" => (format!("RAW({})", data_length.unwrap_or(0)), None, None),
        "NUMBER" => {
            let precision = precision.and_then(|value| u32::try_from(value).ok());
            let scale = scale.and_then(|value| i32::try_from(value).ok());
            match (precision, scale) {
                (None, None) => ("NUMBER".into(), None, None),
                (None, Some(0)) => ("INTEGER".into(), Some(38), Some(0)),
                (None, Some(scale)) => (format!("NUMBER(*,{scale})"), None, Some(scale)),
                (Some(precision), Some(0) | None) => {
                    (format!("NUMBER({precision})"), Some(precision), Some(0))
                }
                (Some(precision), Some(scale)) => (
                    format!("NUMBER({precision},{scale})"),
                    Some(precision),
                    Some(scale),
                ),
            }
        }
        "FLOAT" => match precision.and_then(|value| u32::try_from(value).ok()) {
            Some(precision) => (format!("FLOAT({precision})"), Some(precision), None),
            None => ("FLOAT".into(), None, None),
        },
        _ => (data_type.to_owned(), None, None),
    }
}

fn column_node(parent: &ObjectId, table: &Name, row: ColumnRow) -> SchemaObject {
    let (
        name,
        data_type,
        data_length,
        char_length,
        char_used,
        precision,
        scale,
        nullable,
        default,
        identity,
        generated,
        primary_position,
    ) = row;
    let (database_type, precision, scale) = column_type(
        &data_type,
        data_length,
        char_length,
        char_used.as_deref(),
        precision,
        scale,
    );
    let mut item = node(
        &OracleObject::Column(table.clone(), name.clone()),
        Some(parent),
        name.clone(),
        format!("{}.{}", table.qualified(), quote(&name)),
        ObjectKind::Column,
        false,
    );
    item.column = Some(Column {
        name,
        timezone: data_type
            .contains("TIME ZONE")
            .then(|| "with time zone".into()),
        database_type,
        precision,
        scale,
        nullable: Some(nullable == "Y"),
    });
    item.properties = vec![
        MetadataProperty::available(
            "Default",
            default
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("No default"),
        ),
        MetadataProperty::available(PRIMARY_KEY_POSITION, primary_position.unwrap_or(0)),
        MetadataProperty::available("Identity", if identity == "YES" { "Yes" } else { "No" }),
        MetadataProperty::available(
            "Generated",
            if generated == "YES" { "Virtual" } else { "No" },
        ),
    ];
    item
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct KeyDefinition {
    name: String,
    key: Key,
    columns: Vec<String>,
    target: Option<Name>,
    target_columns: Vec<String>,
}

fn keys(rows: Vec<KeyRow>) -> Vec<KeyDefinition> {
    let mut keys: Vec<KeyDefinition> = Vec::new();
    for (name, code, column, target_owner, target_table, target_column) in rows {
        let Some(key) = Key::from_constraint_type(&code) else {
            continue;
        };
        if keys.last().is_none_or(|last| last.name != name) {
            keys.push(KeyDefinition {
                name,
                key,
                columns: Vec::new(),
                target: target_owner
                    .zip(target_table)
                    .map(|(owner, table)| Name::new(owner, table)),
                target_columns: Vec::new(),
            });
        }
        if let Some(last) = keys.last_mut() {
            last.columns.push(column);
            last.target_columns.extend(target_column);
        }
    }
    keys
}

fn column_list(columns: &[String]) -> String {
    columns
        .iter()
        .map(|column| quote(column))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn key_definition(key: &KeyDefinition) -> String {
    let columns = column_list(&key.columns);
    match (key.key, &key.target) {
        (Key::Primary, _) => format!("PRIMARY KEY ({columns})"),
        (Key::Unique, _) => format!("UNIQUE ({columns})"),
        (Key::Foreign, Some(target)) => format!(
            "FOREIGN KEY ({columns}) REFERENCES {} ({})",
            target.qualified(),
            column_list(&key.target_columns)
        ),
        (Key::Foreign, None) => format!("FOREIGN KEY ({columns})"),
    }
}

fn key_node(parent: &ObjectId, table: &Name, key: KeyDefinition) -> SchemaObject {
    let kind = match key.key {
        Key::Primary => ObjectKind::PrimaryKey,
        Key::Foreign => ObjectKind::ForeignKey,
        Key::Unique => ObjectKind::UniqueKey,
    };
    let mut item = node(
        &OracleObject::Key(Name::new(table.owner.clone(), key.name.clone()), key.key),
        Some(parent),
        key.name.clone(),
        quote(&key.name),
        kind,
        false,
    );
    item.properties = vec![MetadataProperty::available(
        "Definition",
        key_definition(&key),
    )];
    item
}

pub(crate) fn trigger_timing(trigger_type: &str) -> &str {
    [" EACH ROW", " STATEMENT", " EVENT", " CALL"]
        .into_iter()
        .find_map(|suffix| trigger_type.strip_suffix(suffix))
        .unwrap_or(trigger_type)
}

pub(crate) fn trigger_definition(description: &str, when: Option<&str>, body: &str) -> String {
    let mut definition = format!("CREATE OR REPLACE TRIGGER {}", description.trim_end());
    if let Some(when) = when.map(str::trim).filter(|when| !when.is_empty()) {
        definition.push_str(&format!("\nWHEN ({when})"));
    }
    definition.push('\n');
    definition.push_str(body.trim_end());
    definition
}

fn trigger_node(parent: &ObjectId, row: TriggerRow) -> SchemaObject {
    let (owner, name, trigger_type, event, status, description, when, body) = row;
    let trigger = Name::new(owner, name);
    let mut item = node(
        &OracleObject::Trigger(trigger.clone()),
        Some(parent),
        trigger.name.clone(),
        trigger.qualified(),
        ObjectKind::Trigger,
        false,
    );
    let body = body.as_deref().unwrap_or("");
    let definition = if body.len() > MAX_DEFINITION {
        MetadataProperty {
            name: "Definition".into(),
            value: String::new(),
            availability: MetadataAvailability::Unavailable,
            reason: format!(
                "The trigger body has {} bytes. ChoscorDB shows trigger bodies up to {MAX_DEFINITION} bytes.",
                body.len()
            ),
        }
    } else {
        MetadataProperty::available(
            "Definition",
            trigger_definition(&description, when.as_deref(), body),
        )
    };
    item.properties = vec![
        MetadataProperty::available("Timing", trigger_timing(&trigger_type)),
        MetadataProperty::available("Event", event),
        MetadataProperty::available("Status", status),
        definition,
    ];
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_types_become_declared_type_text() {
        let text = |data_type, length, chars, used, precision, scale| {
            column_type(data_type, length, chars, used, precision, scale)
        };
        assert_eq!(
            text("VARCHAR2", Some(20), Some(20), Some("B"), None, None).0,
            "VARCHAR2(20)"
        );
        assert_eq!(
            text("VARCHAR2", Some(80), Some(20), Some("C"), None, None).0,
            "VARCHAR2(20 CHAR)"
        );
        assert_eq!(
            text("NVARCHAR2", Some(40), Some(20), Some("C"), None, None).0,
            "NVARCHAR2(20)"
        );
        assert_eq!(
            text("NUMBER", Some(22), None, None, Some(10), Some(2)),
            ("NUMBER(10,2)".into(), Some(10), Some(2))
        );
        assert_eq!(
            text("NUMBER", Some(22), None, None, Some(10), Some(0)),
            ("NUMBER(10)".into(), Some(10), Some(0))
        );
        assert_eq!(
            text("NUMBER", Some(22), None, None, None, Some(0)).0,
            "INTEGER"
        );
        assert_eq!(
            text("NUMBER", Some(22), None, None, None, None),
            ("NUMBER".into(), None, None)
        );
        assert_eq!(text("RAW", Some(16), None, None, None, None).0, "RAW(16)");
        assert_eq!(
            text("FLOAT", Some(22), None, None, Some(126), None).0,
            "FLOAT(126)"
        );
        assert_eq!(
            text(
                "TIMESTAMP(6) WITH TIME ZONE",
                Some(13),
                None,
                None,
                None,
                Some(6)
            )
            .0,
            "TIMESTAMP(6) WITH TIME ZONE"
        );
    }

    #[test]
    fn constraint_rows_group_into_key_definitions() {
        let row = |name: &str, code: &str, column: &str, target: Option<(&str, &str, &str)>| {
            (
                name.to_owned(),
                code.to_owned(),
                column.to_owned(),
                target.map(|t| t.0.to_owned()),
                target.map(|t| t.1.to_owned()),
                target.map(|t| t.2.to_owned()),
            )
        };
        let grouped = keys(vec![
            row("FK_A", "R", "P_ID", Some(("S", "PARENT", "ID"))),
            row("FK_A", "R", "P_CODE", Some(("S", "PARENT", "CODE"))),
            row("PK", "P", "ID", None),
            row("SKIP", "C", "X", None),
            row("UK", "U", "LABEL", None),
        ]);
        let definitions: Vec<String> = grouped.iter().map(key_definition).collect();
        assert_eq!(
            definitions,
            [
                "FOREIGN KEY (\"P_ID\", \"P_CODE\") REFERENCES \"S\".\"PARENT\" (\"ID\", \"CODE\")",
                "PRIMARY KEY (\"ID\")",
                "UNIQUE (\"LABEL\")",
            ]
        );
    }

    #[test]
    fn trigger_rows_become_timing_and_create_statements() {
        assert_eq!(trigger_timing("BEFORE EACH ROW"), "BEFORE");
        assert_eq!(trigger_timing("AFTER STATEMENT"), "AFTER");
        assert_eq!(trigger_timing("INSTEAD OF"), "INSTEAD OF");
        assert_eq!(trigger_timing("COMPOUND"), "COMPOUND");
        assert_eq!(
            trigger_definition(
                "trg BEFORE INSERT ON t FOR EACH ROW\n",
                Some("new.id > 0"),
                "BEGIN NULL; END;\n"
            ),
            "CREATE OR REPLACE TRIGGER trg BEFORE INSERT ON t FOR EACH ROW\nWHEN (new.id > 0)\nBEGIN NULL; END;"
        );
        assert_eq!(
            trigger_definition("trg AFTER DELETE ON t", None, "BEGIN NULL; END;"),
            "CREATE OR REPLACE TRIGGER trg AFTER DELETE ON t\nBEGIN NULL; END;"
        );
    }

    #[test]
    fn every_group_has_a_paged_owner_query() {
        for group in Group::ALL {
            let catalog = catalog(group);
            assert!(catalog.sql.contains("=:1"), "{group:?}");
            assert!(
                catalog
                    .sql
                    .ends_with("OFFSET :2 ROWS FETCH NEXT :3 ROWS ONLY"),
                "{group:?}"
            );
            assert!(!catalog.sql.contains('?'), "{group:?}");
        }
        assert!(catalog(Group::Tables).sql.contains("all_mviews"));
        assert!(
            catalog(Group::Sequences)
                .sql
                .contains("all_tab_identity_cols")
        );
        assert!(
            catalog(Group::Packages)
                .sql
                .contains("object_type='PACKAGE'")
        );
        assert_eq!(
            member(Group::MaterializedViews, Name::new("S", "M")).1,
            ObjectKind::View
        );
        assert_eq!(
            member(Group::Packages, Name::new("S", "P")).0,
            OracleObject::Routine(Name::new("S", "P"), Routine::Package)
        );
    }

    #[test]
    fn windows_slice_and_report_the_next_offset() {
        assert_eq!(window(vec![1, 2, 3], 0, 2).unwrap(), (vec![1, 2], Some(2)));
        assert_eq!(window(vec![1, 2, 3], 2, 2).unwrap(), (vec![3], None));
        let rows = vec![vec![None]; 3];
        assert_eq!(paged(rows.clone(), 10, 2).1, Some(12));
        assert_eq!(paged(rows, 10, 3).1, None);
    }
}
