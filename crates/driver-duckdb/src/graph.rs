use crate::catalog::{HERE, bounded, required, yes};
use crate::error::invalid;
use crate::object::{DuckDbObject, Entity, Member, qualified, table_id};
use crate::session::{Db, Texts};
use choscordb_driver_api::{
    ForeignKeyPair, MAX_SCHEMA_GRAPH_COLUMNS, MAX_SCHEMA_GRAPH_TABLES, ObjectGraph, ObjectId,
    Result, SchemaGraphBuilder, TableRef, first_foreign_keys, graph_neighbours,
};

const COLUMNS: &str = "SELECT c.table_name, c.column_name, c.data_type, coalesce(list_contains((SELECT first(k.constraint_column_names) FROM duckdb_constraints() k WHERE k.table_oid = c.table_oid AND k.database_oid = c.database_oid AND k.constraint_type = 'PRIMARY KEY'), c.column_name), false) FROM duckdb_columns() c";

pub(crate) fn edges_sql(filter: &str) -> String {
    format!(
        "SELECT constraint_name, schema_name, table_name, unnest(constraint_column_names), schema_name, referenced_table, unnest(referenced_column_names) FROM duckdb_constraints() WHERE {HERE} AND constraint_type = 'FOREIGN KEY' AND {filter} ORDER BY schema_name, table_name, constraint_index"
    )
}

pub(crate) fn pair(row: Texts) -> Result<ForeignKeyPair> {
    let mut values = row.into_iter();
    let mut next = || required(values.next());
    Ok(ForeignKeyPair {
        constraint: next()?,
        source: TableRef::new(next()?, next()?),
        source_column: next()?,
        target: TableRef::new(next()?, next()?),
        target_column: next()?,
    })
}

fn add_edge(graph: &mut SchemaGraphBuilder, pair: ForeignKeyPair) {
    graph.foreign_key(
        &DuckDbObject::Member(Member::ForeignKey, pair.source.clone(), pair.constraint)
            .id()
            .0,
        &table_id(&pair.source).0,
        &pair.source_column,
        &table_id(&pair.target).0,
        &pair.target_column,
    );
}

fn add_columns(graph: &mut SchemaGraphBuilder, schema: &str, rows: Vec<Texts>) -> Result<()> {
    for row in rows {
        let mut values = row.into_iter();
        let table = TableRef::new(schema, required(values.next())?);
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

pub(crate) fn load(db: &Db, object: &ObjectId) -> Result<ObjectGraph> {
    match DuckDbObject::parse(object)? {
        DuckDbObject::Schema(schema) => schema_graph(db, &schema),
        DuckDbObject::Entity(Entity::Table, table) => table_graph(db, &table),
        _ => Err(invalid("The ER diagram requires a DuckDB schema or table")),
    }
}

fn schema_graph(db: &Db, schema: &str) -> Result<ObjectGraph> {
    let tables = db.rows(
        &format!(
            "SELECT table_name FROM duckdb_tables() WHERE {HERE} AND schema_name = $1 ORDER BY table_name LIMIT {}",
            MAX_SCHEMA_GRAPH_TABLES + 1
        ),
        &[schema],
    )?;
    let kept = format!(
        "table_name IN (SELECT table_name FROM duckdb_tables() WHERE {HERE} AND schema_name = $1 ORDER BY table_name LIMIT {MAX_SCHEMA_GRAPH_TABLES})"
    );
    let columns = db.rows(
        &format!(
            "{COLUMNS} WHERE c.{HERE} AND c.schema_name = $1 AND c.{kept} ORDER BY c.table_name, c.column_index LIMIT {}",
            MAX_SCHEMA_GRAPH_COLUMNS + 1
        ),
        &[schema],
    )?;
    let edges = db.rows(
        &edges_sql(&format!("schema_name = $1 AND {kept}")),
        &[schema],
    )?;
    let mut graph = SchemaGraphBuilder::default();
    for row in tables {
        let table = TableRef::new(schema, required(row.into_iter().next())?);
        if !graph.table(table_id(&table), qualified(&table)) {
            break;
        }
    }
    add_columns(&mut graph, schema, columns)?;
    for row in edges {
        add_edge(&mut graph, pair(row)?);
    }
    Ok(graph.finish())
}

fn table_graph(db: &Db, focus: &TableRef) -> Result<ObjectGraph> {
    let names = [focus.schema.as_str(), focus.name.as_str()];
    db.first(
        &format!(
            "SELECT 1 FROM duckdb_tables() WHERE {HERE} AND schema_name = $1 AND table_name = $2"
        ),
        &names,
    )?
    .ok_or_else(|| invalid("The ER diagram requires an available DuckDB table"))?;
    let pairs = db
        .rows(
            &edges_sql("schema_name = $1 AND (table_name = $2 OR referenced_table = $2)"),
            &names,
        )?
        .into_iter()
        .map(pair)
        .collect::<Result<Vec<_>>>()?;
    let (pairs, cut) = first_foreign_keys(pairs);
    let mut graph = SchemaGraphBuilder::default();
    for table in graph_neighbours(focus, &pairs) {
        if !graph.table(table_id(&table), qualified(&table)) {
            break;
        }
        let columns = db.rows(
            &format!(
                "{COLUMNS} WHERE c.{HERE} AND c.schema_name = $1 AND c.table_name = $2 ORDER BY c.column_index"
            ),
            &[&table.schema, &table.name],
        )?;
        add_columns(&mut graph, &table.schema, bounded(columns)?)?;
    }
    for pair in pairs {
        add_edge(&mut graph, pair);
    }
    Ok(graph.finish_table(cut))
}
