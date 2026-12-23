use crate::error::stale;
use crate::object::{DuckDbObject, Entity, Member, qualified, quote};
use crate::session::{Db, Texts};
use choscordb_driver_api::{
    CatalogWindow, Column, DriverError, ErrorKind, MAX_CATALOG_OBJECTS, MetadataPage,
    MetadataProperty, ObjectId, ObjectKind, PRIMARY_KEY_POSITION, Result, SchemaObject, TableRef,
    catalog_limit, catalog_page, labelled_properties,
};

pub(crate) const HERE: &str = "database_name = current_database()";

pub(crate) fn required(value: Option<Option<String>>) -> Result<String> {
    value.flatten().ok_or_else(|| {
        DriverError::new(
            ErrorKind::Internal,
            "The DuckDB catalog returned an empty value",
        )
    })
}

pub(crate) fn yes(value: Option<Option<String>>) -> bool {
    value.flatten().as_deref() == Some("true")
}

pub(crate) fn bounded(rows: Vec<Texts>) -> Result<Vec<Texts>> {
    if rows.len() > MAX_CATALOG_OBJECTS {
        return Err(catalog_limit());
    }
    Ok(rows)
}

fn entity_sql(entity: Entity) -> (String, &'static [&'static str]) {
    let yes_no = |flag: &str| format!("if({flag}, 'Yes', 'No')");
    let (columns, source, properties): (String, &str, &'static [&'static str]) = match entity {
        Entity::Table => (
            "table_name, estimated_size, comment".into(),
            "duckdb_tables()",
            &["Estimated rows", "Comment"],
        ),
        Entity::View => (
            "view_name, comment".into(),
            "duckdb_views()",
            &["Comment"],
        ),
        Entity::Index => (
            format!("index_name, table_name, {}, expressions", yes_no("is_unique")),
            "duckdb_indexes()",
            &["Table", "Unique", "Columns"],
        ),
        Entity::Sequence => (
            format!(
                "sequence_name, min_value, max_value, increment_by, {}, last_value",
                yes_no("\"cycle\"")
            ),
            "duckdb_sequences()",
            &["Minimum", "Maximum", "Increment", "Cycle", "Last value"],
        ),
        Entity::Type => (
            "type_name, logical_type, array_to_string(labels, ', ')".into(),
            "duckdb_types()",
            &["Type", "Labels"],
        ),
        Entity::Macro => (
            "function_name, if(function_type = 'table_macro', 'Table macro', 'Macro'), string_agg('(' || array_to_string(parameters, ', ') || ')', ', ')".into(),
            "duckdb_functions()",
            &["Type", "Parameters"],
        ),
    };
    let name = columns.split(',').next().unwrap_or_default();
    let filter = match entity {
        Entity::Index | Entity::Sequence => "",
        Entity::Table | Entity::View | Entity::Type => " AND NOT internal",
        Entity::Macro => {
            " AND NOT internal AND function_type IN ('macro', 'table_macro') GROUP BY function_name, function_type"
        }
    };
    (
        format!(
            "SELECT {columns} FROM {source} WHERE {HERE} AND schema_name = $1{filter} ORDER BY {name}"
        ),
        properties,
    )
}

fn paged(sql: &str, window: CatalogWindow) -> String {
    format!("{sql} LIMIT {} OFFSET {}", window.probe(), window.skip())
}

pub(crate) fn load(db: &Db, parent: Option<&ObjectId>) -> Result<Vec<SchemaObject>> {
    let window = CatalogWindow::new(0, MAX_CATALOG_OBJECTS as u32)?;
    let page = load_page(db, parent, window)?;
    if page.next_offset.is_some() {
        return Err(catalog_limit());
    }
    Ok(page.objects)
}

pub(crate) fn load_page(
    db: &Db,
    parent: Option<&ObjectId>,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    let Some(parent) = parent else {
        return schemas(db, window);
    };
    let (objects, next) = match DuckDbObject::parse(parent)? {
        DuckDbObject::Schema(schema) => {
            schema_exists(db, &schema)?;
            window.slice(
                Entity::ALL
                    .into_iter()
                    .map(|entity| {
                        SchemaObject::node(
                            DuckDbObject::Group(schema.clone(), entity).id(),
                            Some(parent),
                            entity.group_label(),
                            "",
                            ObjectKind::Group,
                            true,
                        )
                    })
                    .collect(),
            )
        }
        DuckDbObject::Group(schema, entity) => {
            return group_page(db, parent, &schema, entity, window);
        }
        DuckDbObject::Entity(entity, table) if entity.is_relation() => {
            window.slice(relation_children(db, parent, &table)?)
        }
        _ => (Vec::new(), None),
    };
    catalog_page(objects, next)
}

fn schema_exists(db: &Db, schema: &str) -> Result<()> {
    db.first(
        &format!("SELECT 1 FROM duckdb_schemas() WHERE {HERE} AND schema_name = $1"),
        &[schema],
    )?
    .map(drop)
    .ok_or_else(|| stale("schema"))
}

fn schemas(db: &Db, window: CatalogWindow) -> Result<MetadataPage> {
    let rows = db.rows(
        &paged(
            &format!(
                "SELECT schema_name, comment FROM duckdb_schemas() WHERE {HERE} ORDER BY schema_name IN ('information_schema', 'pg_catalog'), schema_name <> 'main', schema_name"
            ),
            window,
        ),
        &[],
    )?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next())?;
            let quoted = quote(&name);
            Ok(SchemaObject::node(
                DuckDbObject::Schema(name.clone()).id(),
                None,
                name,
                quoted,
                ObjectKind::Schema,
                true,
            )
            .with_properties(labelled_properties(&["Comment"], values)))
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

fn group_page(
    db: &Db,
    parent: &ObjectId,
    schema: &str,
    entity: Entity,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    schema_exists(db, schema)?;
    let (sql, properties) = entity_sql(entity);
    let rows = db.rows(&paged(&sql, window), &[schema])?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| entity_node(parent, schema, entity, row, properties))
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

fn entity_node(
    parent: &ObjectId,
    schema: &str,
    entity: Entity,
    row: Texts,
    properties: &[&str],
) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let name = TableRef::new(schema, required(values.next())?);
    Ok(SchemaObject::node(
        DuckDbObject::Entity(entity, name.clone()).id(),
        Some(parent),
        &name.name,
        qualified(&name),
        entity.kind(),
        entity.is_relation(),
    )
    .with_properties(labelled_properties(properties, values)))
}

pub(crate) fn relation_exists(db: &Db, table: &TableRef) -> Result<()> {
    db.first(
        &format!(
            "SELECT 1 FROM duckdb_columns() WHERE {HERE} AND schema_name = $1 AND table_name = $2 LIMIT 1"
        ),
        &[&table.schema, &table.name],
    )?
    .map(drop)
    .ok_or_else(|| stale("table or view"))
}

fn column_node(parent: &ObjectId, table: &TableRef, row: Texts) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let name = required(values.next())?;
    let database_type = required(values.next())?;
    let nullable = yes(values.next());
    let decimal = database_type.starts_with("DECIMAL(");
    let mut number = || values.next().flatten().filter(|_| decimal);
    let precision = number().and_then(|text| text.parse().ok());
    let scale = number().and_then(|text| text.parse().ok());
    let default = values.next().flatten();
    let position = values.next().flatten();
    let mut properties = vec![
        MetadataProperty::available("Default", default.as_deref().unwrap_or("No default")),
        MetadataProperty::available(PRIMARY_KEY_POSITION, position.as_deref().unwrap_or("0")),
    ];
    properties.extend(labelled_properties(&["Generated", "Comment"], values));
    Ok(SchemaObject::node(
        DuckDbObject::Member(Member::Column, table.clone(), name.clone()).id(),
        Some(parent),
        &name,
        format!("{}.{}", qualified(table), quote(&name)),
        ObjectKind::Column,
        false,
    )
    .with_column(Column {
        name,
        timezone: database_type
            .ends_with("WITH TIME ZONE")
            .then(|| "with time zone".into()),
        database_type,
        precision,
        scale,
        nullable: Some(nullable),
    })
    .with_properties(properties))
}

fn relation_children(db: &Db, parent: &ObjectId, table: &TableRef) -> Result<Vec<SchemaObject>> {
    relation_exists(db, table)?;
    let of_table = format!("{HERE} AND schema_name = $1 AND table_name = $2");
    let names = [table.schema.as_str(), table.name.as_str()];
    let mut children = Vec::new();
    let columns = db.rows(
        &format!(
            "WITH pk AS (SELECT constraint_column_names AS names FROM duckdb_constraints() WHERE {of_table} AND constraint_type = 'PRIMARY KEY') SELECT column_name, data_type, is_nullable, numeric_precision, numeric_scale, if(is_generated, NULL, column_default), (SELECT list_position(names, column_name) FROM pk), generation_expression, comment FROM duckdb_columns() WHERE {of_table} ORDER BY column_index"
        ),
        &names,
    )?;
    for row in bounded(columns)? {
        children.push(column_node(parent, table, row)?);
    }
    let constraints = db.rows(
        &format!(
            "SELECT constraint_type, constraint_name, constraint_text FROM duckdb_constraints() WHERE {of_table} AND constraint_type <> 'NOT NULL' ORDER BY constraint_type = 'CHECK', constraint_type <> 'PRIMARY KEY', constraint_index"
        ),
        &names,
    )?;
    for row in bounded(constraints)? {
        let mut values = row.into_iter();
        let Some(member) = Member::from_constraint(&required(values.next())?) else {
            continue;
        };
        let name = required(values.next())?;
        children.push(
            member_node(parent, table, member, name)
                .with_properties(labelled_properties(&["Definition"], values)),
        );
    }
    let indexes = db.rows(
        &format!(
            "SELECT index_name, table_name, if(is_unique, 'Yes', 'No'), expressions FROM duckdb_indexes() WHERE {of_table} ORDER BY index_name"
        ),
        &names,
    )?;
    for row in bounded(indexes)? {
        children.push(entity_node(
            parent,
            &table.schema,
            Entity::Index,
            row,
            &["Table", "Unique", "Columns"],
        )?);
    }
    let triggers = db.rows(
        &format!(
            "SELECT trigger_name, action_timing, event_manipulation, sql FROM duckdb_triggers() WHERE {of_table} ORDER BY trigger_name"
        ),
        &names,
    )?;
    for row in bounded(triggers)? {
        let mut values = row.into_iter();
        let name = required(values.next())?;
        children.push(
            member_node(parent, table, Member::Trigger, name).with_properties(labelled_properties(
                &["Timing", "Event", "Definition"],
                values,
            )),
        );
    }
    if children.len() > MAX_CATALOG_OBJECTS {
        return Err(catalog_limit());
    }
    Ok(children)
}

fn member_node(parent: &ObjectId, table: &TableRef, member: Member, name: String) -> SchemaObject {
    let quoted = quote(&name);
    SchemaObject::node(
        DuckDbObject::Member(member, table.clone(), name.clone()).id(),
        Some(parent),
        name,
        quoted,
        member.kind(),
        false,
    )
}
