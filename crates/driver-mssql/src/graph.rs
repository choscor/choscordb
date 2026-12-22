use crate::catalog::{COLUMN_FROM, COLUMN_TYPE, column_type, required, yes};
use crate::error::invalid;
use crate::object::{Key, Relation, SqlServerObject, qualified, table_id};
use crate::session::{Db, Texts};
use choscordb_driver_api::{
    ForeignKeyPair, MAX_SCHEMA_GRAPH_COLUMNS, MAX_SCHEMA_GRAPH_TABLES, ObjectGraph, ObjectId,
    Result, SchemaGraphBuilder, TableRef, first_foreign_keys, graph_neighbours,
};

const EDGES: &str = "SELECT f.name, SCHEMA_NAME(p.schema_id), p.name, pc.name, SCHEMA_NAME(r.schema_id), r.name, rc.name FROM sys.foreign_keys f JOIN sys.foreign_key_columns fc ON fc.constraint_object_id = f.object_id JOIN sys.tables p ON p.object_id = f.parent_object_id JOIN sys.tables r ON r.object_id = f.referenced_object_id JOIN sys.columns pc ON pc.object_id = fc.parent_object_id AND pc.column_id = fc.parent_column_id JOIN sys.columns rc ON rc.object_id = fc.referenced_object_id AND rc.column_id = fc.referenced_column_id";
const IS_PRIMARY: &str = "CASE WHEN EXISTS (SELECT 1 FROM sys.indexes k JOIN sys.index_columns ic ON ic.object_id = k.object_id AND ic.index_id = k.index_id WHERE k.object_id = c.object_id AND k.is_primary_key = 1 AND ic.column_id = c.column_id) THEN 1 ELSE 0 END";

fn pair(row: Texts) -> Result<ForeignKeyPair> {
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
        &SqlServerObject::Key(
            TableRef::new(&pair.source.schema, &pair.constraint),
            Key::Foreign,
        )
        .id()
        .0,
        &table_id(&pair.source).0,
        &pair.source_column,
        &table_id(&pair.target).0,
        &pair.target_column,
    );
}

fn add_column(graph: &mut SchemaGraphBuilder, table: &ObjectId, row: Texts) -> Result<()> {
    let mut values = row.into_iter();
    let name = required(values.next())?;
    let database_type = column_type(&mut values)?.name;
    graph.column(&table.0, &name, &database_type, yes(values.next()));
    Ok(())
}

pub(crate) async fn load(db: &mut Db, object: &ObjectId) -> Result<ObjectGraph> {
    match SqlServerObject::parse(object)? {
        SqlServerObject::Schema(schema) => schema_graph(db, &schema).await,
        SqlServerObject::Relation(table, Relation::Table) => table_graph(db, &table).await,
        _ => Err(invalid(
            "The ER diagram requires a SQL Server schema or table",
        )),
    }
}

async fn schema_graph(db: &mut Db, schema: &str) -> Result<ObjectGraph> {
    let tables = db
        .rows(
            format!(
                "SELECT TOP ({}) t.name FROM sys.tables t WHERE t.schema_id = SCHEMA_ID(@P1) ORDER BY t.name",
                MAX_SCHEMA_GRAPH_TABLES + 1
            ),
            &[schema],
        )
        .await?;
    let kept = format!(
        "WITH kept AS (SELECT TOP ({MAX_SCHEMA_GRAPH_TABLES}) t.object_id, t.name FROM sys.tables t WHERE t.schema_id = SCHEMA_ID(@P1) ORDER BY t.name) "
    );
    let columns = db
        .rows(
            format!(
                "{kept}SELECT TOP ({}) kept.name, c.name, {COLUMN_TYPE}, {IS_PRIMARY} {COLUMN_FROM} JOIN kept ON kept.object_id = c.object_id ORDER BY kept.name, c.column_id",
                MAX_SCHEMA_GRAPH_COLUMNS + 1
            ),
            &[schema],
        )
        .await?;
    let edges = db
        .rows(
            format!(
                "{kept}{EDGES} WHERE f.parent_object_id IN (SELECT object_id FROM kept) ORDER BY f.name, fc.constraint_column_id"
            ),
            &[schema],
        )
        .await?;
    let mut graph = SchemaGraphBuilder::default();
    for row in tables {
        let table = TableRef::new(schema, required(row.into_iter().next())?);
        if !graph.table(table_id(&table), qualified(&table)) {
            break;
        }
    }
    for mut row in columns {
        let table = TableRef::new(schema, required(Some(row.remove(0)))?);
        add_column(&mut graph, &table_id(&table), row)?;
    }
    for row in edges {
        add_edge(&mut graph, pair(row)?);
    }
    Ok(graph.finish())
}

async fn table_graph(db: &mut Db, focus: &TableRef) -> Result<ObjectGraph> {
    db.first(
        "SELECT 1 FROM sys.tables WHERE object_id = OBJECT_ID(@P1)",
        &[&qualified(focus)],
    )
    .await?
    .ok_or_else(|| invalid("The ER diagram requires an available SQL Server table"))?;
    let pairs = db
        .rows(
            format!(
                "{EDGES} WHERE f.parent_object_id = OBJECT_ID(@P1) OR f.referenced_object_id = OBJECT_ID(@P1) ORDER BY SCHEMA_NAME(p.schema_id), f.name, fc.constraint_column_id"
            ),
            &[&qualified(focus)],
        )
        .await?
        .into_iter()
        .map(pair)
        .collect::<Result<Vec<_>>>()?;
    let (pairs, cut) = first_foreign_keys(pairs);
    let mut graph = SchemaGraphBuilder::default();
    for table in graph_neighbours(focus, &pairs) {
        let (id, name) = (table_id(&table), qualified(&table));
        if !graph.table(id.clone(), name.clone()) {
            break;
        }
        let columns = db
            .rows(
                format!(
                    "SELECT c.name, {COLUMN_TYPE}, {IS_PRIMARY} {COLUMN_FROM} WHERE c.object_id = OBJECT_ID(@P1) ORDER BY c.column_id"
                ),
                &[&name],
            )
            .await?;
        for row in columns {
            add_column(&mut graph, &id, row)?;
        }
    }
    for pair in pairs {
        add_edge(&mut graph, pair);
    }
    Ok(graph.finish_table(cut))
}
