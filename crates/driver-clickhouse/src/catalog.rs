use crate::error::{stale, unreadable};
use crate::object::{ClickHouseObject, Group, Relation, qualified, quote};
use crate::session::{Client, Texts};
use crate::value::column;
use choscordb_driver_api::{
    CatalogWindow, MAX_CATALOG_OBJECTS, MetadataPage, MetadataProperty, ObjectId, ObjectKind,
    PRIMARY_KEY_POSITION, Result, SchemaObject, TableRef, catalog_limit, catalog_page,
    clickhouse_literal as literal, labelled_properties,
};

const LOW_PRIORITY: &str = "name IN ('system', 'information_schema', 'INFORMATION_SCHEMA')";
const RELATION_PROPERTIES: [&str; 7] = [
    "Engine",
    "Rows",
    "Size on disk",
    "Sorting key",
    "Partition key",
    "Comment",
    "Target table",
];

pub(crate) fn required(value: Option<Option<String>>) -> Result<String> {
    value.flatten().ok_or_else(|| unreadable("a catalog value"))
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

pub(crate) fn of_table(table: &TableRef) -> String {
    format!(
        "database = {} AND table = {}",
        literal(&table.schema),
        literal(&table.name)
    )
}

fn paged(sql: &str, window: CatalogWindow) -> String {
    format!("{sql} LIMIT {} OFFSET {}", window.probe(), window.skip())
}

pub(crate) async fn load(
    client: &mut Client,
    parent: Option<&ObjectId>,
) -> Result<Vec<SchemaObject>> {
    let window = CatalogWindow::new(0, MAX_CATALOG_OBJECTS as u32)?;
    let page = load_page(client, parent, window).await?;
    if page.next_offset.is_some() {
        return Err(catalog_limit());
    }
    Ok(page.objects)
}

pub(crate) async fn load_page(
    client: &mut Client,
    parent: Option<&ObjectId>,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    let Some(parent) = parent else {
        return databases(client, window).await;
    };
    let (objects, next) = match ClickHouseObject::parse(parent)? {
        ClickHouseObject::Schema(database) => {
            database_exists(client, &database).await?;
            window.slice(
                Group::ALL
                    .into_iter()
                    .map(|group| {
                        SchemaObject::node(
                            ClickHouseObject::Group(database.clone(), group).id(),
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
        ClickHouseObject::Group(database, Group::Relations(relation)) => {
            database_exists(client, &database).await?;
            return relations(client, parent, &database, relation, window).await;
        }
        ClickHouseObject::Group(_, Group::Functions) => {
            return functions(client, parent, window).await;
        }
        ClickHouseObject::Relation(table, _) => {
            window.slice(relation_children(client, parent, &table).await?)
        }
        _ => (Vec::new(), None),
    };
    catalog_page(objects, next)
}

async fn database_exists(client: &mut Client, database: &str) -> Result<()> {
    client
        .first(format!(
            "SELECT 1 FROM system.databases WHERE name = {}",
            literal(database)
        ))
        .await?
        .map(drop)
        .ok_or_else(|| stale("database"))
}

async fn databases(client: &mut Client, window: CatalogWindow) -> Result<MetadataPage> {
    let sql = format!(
        "SELECT name, engine, nullIf(comment, '') FROM system.databases ORDER BY {LOW_PRIORITY}, name"
    );
    let rows = client.rows(paged(&sql, window)).await?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next())?;
            let quoted = quote(&name);
            Ok(SchemaObject::node(
                ClickHouseObject::Schema(name.clone()).id(),
                None,
                name,
                quoted,
                ObjectKind::Schema,
                true,
            )
            .with_properties(labelled_properties(&["Engine", "Comment"], values)))
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

async fn relations(
    client: &mut Client,
    parent: &ObjectId,
    database: &str,
    relation: Relation,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    let sql = format!(
        "SELECT name, engine, toString(total_rows), formatReadableSize(total_bytes), nullIf(sorting_key, ''), nullIf(partition_key, ''), nullIf(comment, ''), nullIf(extract(create_table_query, '^CREATE MATERIALIZED VIEW .+? TO ([^ ]+)'), '') FROM system.tables WHERE database = {} AND NOT is_temporary AND NOT startsWith(name, '.inner') AND {} ORDER BY name",
        literal(database),
        relation.engines()
    );
    let rows = client.rows(paged(&sql, window)).await?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let table = TableRef::new(database, required(values.next())?);
            let mut properties = labelled_properties(&RELATION_PROPERTIES, values);
            properties.extend(
                relation
                    .subtype()
                    .map(|subtype| MetadataProperty::available("Relation subtype", subtype)),
            );
            Ok(SchemaObject::node(
                ClickHouseObject::Relation(table.clone(), relation).id(),
                Some(parent),
                &table.name,
                qualified(&table),
                relation.kind(),
                true,
            )
            .with_properties(properties))
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

async fn functions(
    client: &mut Client,
    parent: &ObjectId,
    window: CatalogWindow,
) -> Result<MetadataPage> {
    let sql = "SELECT name, toString(origin), 'All databases' FROM system.functions WHERE origin != 'System' ORDER BY name";
    let rows = client.rows(paged(sql, window)).await?;
    let (rows, next) = window.split(rows);
    let objects = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next())?;
            let quoted = quote(&name);
            Ok(SchemaObject::node(
                ClickHouseObject::Function(name.clone()).id(),
                Some(parent),
                name,
                quoted,
                ObjectKind::Function,
                false,
            )
            .with_properties(labelled_properties(&["Origin", "Available in"], values)))
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_page(objects, next)
}

pub(crate) async fn relation_exists(client: &mut Client, table: &TableRef) -> Result<()> {
    client
        .first(format!(
            "SELECT 1 FROM system.tables WHERE {}",
            of_table(table)
        ))
        .await?
        .map(drop)
        .ok_or_else(|| stale("table or view"))
}

fn column_node(
    parent: &ObjectId,
    table: &TableRef,
    row: Texts,
    key_position: &mut u32,
) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let name = required(values.next())?;
    let database_type = required(values.next())?;
    let default_kind = values.next().flatten().unwrap_or_default();
    let expression = values.next().flatten().unwrap_or_default();
    let position = if yes(values.next()) {
        *key_position += 1;
        *key_position
    } else {
        0
    };
    let default = match default_kind.as_str() {
        "DEFAULT" | "EPHEMERAL" => expression.as_str(),
        _ => "No default",
    };
    let mut properties = vec![
        MetadataProperty::available("Default", default),
        MetadataProperty::available(PRIMARY_KEY_POSITION, position),
    ];
    if matches!(default_kind.as_str(), "MATERIALIZED" | "ALIAS") {
        properties.push(MetadataProperty::available(
            "Generated",
            format!("{default_kind} {expression}"),
        ));
    }
    properties.extend(labelled_properties(
        &["Compression codec", "Comment"],
        values,
    ));
    Ok(SchemaObject::node(
        ClickHouseObject::Column(table.clone(), name.clone()).id(),
        Some(parent),
        &name,
        format!("{}.{}", qualified(table), quote(&name)),
        ObjectKind::Column,
        false,
    )
    .with_column(column(name, database_type))
    .with_properties(properties))
}

fn primary_key_node(parent: &ObjectId, table: &TableRef, key: &str) -> SchemaObject {
    SchemaObject::node(
        ClickHouseObject::PrimaryKey(table.clone()).id(),
        Some(parent),
        "PRIMARY",
        "",
        ObjectKind::PrimaryKey,
        false,
    )
    .with_properties(vec![
        MetadataProperty::available("Definition", format!("PRIMARY KEY ({key})")),
        MetadataProperty::flag("Unique", false),
    ])
}

fn index_node(parent: &ObjectId, table: &TableRef, row: Texts) -> Result<SchemaObject> {
    let mut values = row.into_iter();
    let name = required(values.next())?;
    let quoted = quote(&name);
    Ok(SchemaObject::node(
        ClickHouseObject::Index(table.clone(), name.clone()).id(),
        Some(parent),
        name,
        quoted,
        ObjectKind::Index,
        false,
    )
    .with_properties(labelled_properties(
        &["Type", "Expression", "Granularity"],
        values,
    )))
}

async fn relation_children(
    client: &mut Client,
    parent: &ObjectId,
    table: &TableRef,
) -> Result<Vec<SchemaObject>> {
    relation_exists(client, table).await?;
    let filter = of_table(table);
    let columns = client
        .rows(format!(
            "SELECT name, type, default_kind, default_expression, is_in_primary_key, nullIf(compression_codec, ''), nullIf(comment, '') FROM system.columns WHERE {filter} ORDER BY position"
        ))
        .await?;
    let key = client
        .first(format!(
            "SELECT nullIf(primary_key, '') FROM system.tables WHERE {filter}"
        ))
        .await?
        .and_then(|row| row.into_iter().next().flatten());
    let indexes = client
        .rows(format!(
            "SELECT name, type_full, expr, toString(granularity) FROM system.data_skipping_indices WHERE {filter} ORDER BY name"
        ))
        .await?;
    let mut children = Vec::new();
    let mut key_position = 0;
    for row in bounded(columns)? {
        children.push(column_node(parent, table, row, &mut key_position)?);
    }
    if let Some(key) = key {
        children.push(primary_key_node(parent, table, &key));
    }
    for row in bounded(indexes)? {
        children.push(index_node(parent, table, row)?);
    }
    if children.len() > MAX_CATALOG_OBJECTS {
        return Err(catalog_limit());
    }
    Ok(children)
}
