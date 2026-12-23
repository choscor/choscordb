use crate::catalog::{of_table, relation_exists, required, yes};
use crate::error::invalid;
use crate::object::{ClickHouseObject, Relation, qualified, table_id};
use crate::session::{Client, Texts};
use choscordb_driver_api::{
    MAX_SCHEMA_GRAPH_COLUMNS, MAX_SCHEMA_GRAPH_TABLES, ObjectGraph, ObjectId, Result,
    SchemaGraphBuilder, TableRef, clickhouse_literal as literal,
};

const COLUMNS: &str = "SELECT table, name, type, is_in_primary_key FROM system.columns";

fn add_columns(graph: &mut SchemaGraphBuilder, database: &str, rows: Vec<Texts>) -> Result<()> {
    for row in rows {
        let mut values = row.into_iter();
        let table = TableRef::new(database, required(values.next())?);
        let name = required(values.next())?;
        let database_type = required(values.next())?;
        graph.column(
            &table_id(&table).0,
            &name,
            &database_type,
            yes(values.next()),
        );
    }
    Ok(())
}

pub(crate) async fn load(client: &mut Client, object: &ObjectId) -> Result<ObjectGraph> {
    match ClickHouseObject::parse(object)? {
        ClickHouseObject::Schema(database) => database_graph(client, &database).await,
        ClickHouseObject::Relation(table, Relation::Table) => {
            relation_exists(client, &table).await?;
            let rows = client
                .rows(format!(
                    "{COLUMNS} WHERE {} ORDER BY position LIMIT {}",
                    of_table(&table),
                    MAX_SCHEMA_GRAPH_COLUMNS + 1
                ))
                .await?;
            let mut graph = SchemaGraphBuilder::default();
            graph.table(table_id(&table), qualified(&table));
            add_columns(&mut graph, &table.schema, rows)?;
            Ok(graph.finish())
        }
        _ => Err(invalid(
            "The ER diagram requires a ClickHouse database or table",
        )),
    }
}

async fn database_graph(client: &mut Client, database: &str) -> Result<ObjectGraph> {
    let tables = format!(
        "SELECT name FROM system.tables WHERE database = {0} AND NOT is_temporary AND NOT startsWith(name, '.inner') AND {1} ORDER BY name LIMIT",
        literal(database),
        Relation::Table.engines()
    );
    let names = client
        .rows(format!("{tables} {}", MAX_SCHEMA_GRAPH_TABLES + 1))
        .await?;
    let columns = client
        .rows(format!(
            "{COLUMNS} WHERE database = {} AND table IN ({tables} {MAX_SCHEMA_GRAPH_TABLES}) ORDER BY table, position LIMIT {}",
            literal(database),
            MAX_SCHEMA_GRAPH_COLUMNS + 1
        ))
        .await?;
    let mut graph = SchemaGraphBuilder::default();
    for row in names {
        let table = TableRef::new(database, required(row.into_iter().next())?);
        if !graph.table(table_id(&table), qualified(&table)) {
            break;
        }
    }
    add_columns(&mut graph, database, columns)?;
    Ok(graph.finish())
}
