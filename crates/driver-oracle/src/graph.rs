use crate::metadata::{column_type, table_filter};
use crate::object::{Key, Name, OracleObject, Relation, table_id};
use crate::session::{Guard, call};
use choscordb_driver_api::{
    DriverError, ErrorKind, ForeignKeyPair, MAX_SCHEMA_GRAPH_COLUMNS, MAX_SCHEMA_GRAPH_TABLES,
    ObjectGraph, ObjectId, Result, SchemaGraphBuilder, TableRef, first_foreign_keys,
    graph_neighbours,
};
use std::sync::Arc;

type ColumnRow = (
    String,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    i64,
);

pub(crate) type EdgeRow = (String, String, String, String, String, String, String);

const COLUMN_SELECT: &str = "c.column_name, c.data_type, c.data_length, c.char_length, c.char_used, c.data_precision, c.data_scale, (SELECT COUNT(*) FROM all_constraints k JOIN all_cons_columns kc ON kc.owner=k.owner AND kc.constraint_name=k.constraint_name AND kc.table_name=k.table_name WHERE k.owner=c.owner AND k.table_name=c.table_name AND k.constraint_type='P' AND kc.column_name=c.column_name)";

const EDGE_SELECT: &str = "SELECT k.owner, k.constraint_name, k.table_name, kc.column_name, rc.owner, rc.table_name, rc.column_name FROM all_constraints k JOIN all_cons_columns kc ON kc.owner=k.owner AND kc.constraint_name=k.constraint_name AND kc.table_name=k.table_name JOIN all_cons_columns rc ON rc.owner=k.r_owner AND rc.constraint_name=k.r_constraint_name AND rc.position=kc.position WHERE k.constraint_type='R' AND ";

pub(crate) fn source_edges(
    conn: &oracle::Connection,
    owner: &str,
    table: &str,
) -> oracle::Result<Vec<EdgeRow>> {
    conn.query_as::<EdgeRow>(
        &format!(
            "{EDGE_SELECT}k.owner=:1 AND k.table_name=:2 ORDER BY k.constraint_name, kc.position"
        ),
        &[&owner, &table],
    )?
    .collect()
}

fn add_column(graph: &mut SchemaGraphBuilder, table: &ObjectId, row: ColumnRow) {
    let (name, data_type, data_length, char_length, char_used, precision, scale, primary) = row;
    let (database_type, _, _) = column_type(
        &data_type,
        data_length,
        char_length,
        char_used.as_deref(),
        precision,
        scale,
    );
    graph.column(&table.0, &name, &database_type, primary > 0);
}

pub(crate) fn pair(row: EdgeRow) -> ForeignKeyPair {
    let (owner, constraint, source, source_column, target_owner, target, target_column) = row;
    ForeignKeyPair {
        constraint,
        source: TableRef::new(owner, source),
        source_column,
        target: TableRef::new(target_owner, target),
        target_column,
    }
}

fn add_edge(graph: &mut SchemaGraphBuilder, pair: ForeignKeyPair) {
    graph.foreign_key(
        &OracleObject::Key(
            Name::new(pair.source.schema.clone(), pair.constraint),
            Key::Foreign,
        )
        .id()
        .0,
        &table_id(&pair.source.schema, &pair.source.name).0,
        &pair.source_column,
        &table_id(&pair.target.schema, &pair.target.name).0,
        &pair.target_column,
    );
}

pub(crate) async fn load_object_graph(
    conn: &Arc<oracle::Connection>,
    object: &ObjectId,
) -> Result<ObjectGraph> {
    match OracleObject::parse(object)? {
        OracleObject::Schema(owner) => schema_graph(conn, owner).await,
        OracleObject::Relation(table, Relation::Table) => table_graph(conn, table).await,
        _ => Err(DriverError::new(
            ErrorKind::InvalidInput,
            "The ER diagram requires an Oracle schema or table",
        )),
    }
}

struct SchemaRows {
    tables: Vec<String>,
    columns: Vec<(String, ColumnRow)>,
    edges: Vec<EdgeRow>,
}

async fn schema_graph(conn: &Arc<oracle::Connection>, owner: String) -> Result<ObjectGraph> {
    let table_rows = i64::try_from(MAX_SCHEMA_GRAPH_TABLES + 1).map_err(|_| too_large())?;
    let kept_rows = i64::try_from(MAX_SCHEMA_GRAPH_TABLES).map_err(|_| too_large())?;
    let column_rows = i64::try_from(MAX_SCHEMA_GRAPH_COLUMNS + 1).map_err(|_| too_large())?;
    let rows = call(conn, Guard::NONE, {
        let owner = owner.clone();
        move |conn| {
            let tables = conn
                .query_as::<String>(
                    concat!(
                        "SELECT t.table_name FROM all_tables t WHERE t.owner=:1 AND ",
                        table_filter!(),
                        " ORDER BY t.table_name FETCH FIRST :2 ROWS ONLY"
                    ),
                    &[&owner, &table_rows],
                )?
                .collect::<oracle::Result<Vec<_>>>()?;
            let kept = concat!(
                "WITH kept AS (SELECT t.owner, t.table_name FROM all_tables t WHERE t.owner=:1 AND ",
                table_filter!(),
                " ORDER BY t.table_name FETCH FIRST :2 ROWS ONLY) "
            );
            let columns = conn
                .query_as::<(String, String, Option<i64>, Option<i64>, Option<String>, Option<i64>, Option<i64>, i64, String)>(
                    &format!(
                        "{kept}SELECT {COLUMN_SELECT}, c.table_name FROM all_tab_cols c JOIN kept ON kept.owner=c.owner AND kept.table_name=c.table_name WHERE c.hidden_column='NO' ORDER BY c.table_name, c.column_id FETCH FIRST :3 ROWS ONLY"
                    ),
                    &[&owner, &kept_rows, &column_rows],
                )?
                .map(|row| {
                    row.map(|(name, data_type, length, chars, used, precision, scale, primary, table)| {
                        (table, (name, data_type, length, chars, used, precision, scale, primary))
                    })
                })
                .collect::<oracle::Result<Vec<_>>>()?;
            let edges = conn
                .query_as::<EdgeRow>(
                    &format!(
                        "{kept}{EDGE_SELECT}EXISTS (SELECT 1 FROM kept WHERE kept.owner=k.owner AND kept.table_name=k.table_name) ORDER BY k.constraint_name, kc.position"
                    ),
                    &[&owner, &kept_rows],
                )?
                .collect::<oracle::Result<Vec<_>>>()?;
            Ok(SchemaRows {
                tables,
                columns,
                edges,
            })
        }
    })
    .await?;
    let mut graph = SchemaGraphBuilder::default();
    for table in &rows.tables {
        let name = Name::new(owner.clone(), table.clone());
        if !graph.table(table_id(&owner, table), name.qualified()) {
            break;
        }
    }
    for (table, column) in rows.columns {
        add_column(&mut graph, &table_id(&owner, &table), column);
    }
    for edge in rows.edges {
        add_edge(&mut graph, pair(edge));
    }
    Ok(graph.finish())
}

fn too_large() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "The diagram table limit is too large",
    )
}

struct TableRows {
    pairs: Vec<ForeignKeyPair>,
    columns: Vec<(TableRef, Vec<ColumnRow>)>,
}

async fn table_graph(conn: &Arc<oracle::Connection>, focus: Name) -> Result<ObjectGraph> {
    let rows = call(conn, Guard::NONE, {
        let focus = focus.clone();
        move |conn| {
            let found = conn.query_row_as::<i64>(
                concat!(
                    "SELECT COUNT(*) FROM all_tables t WHERE t.owner=:1 AND t.table_name=:2 AND ",
                    table_filter!()
                ),
                &[&focus.owner, &focus.name],
            )?;
            if found == 0 {
                return Ok(None);
            }
            let pairs = conn
                .query_as::<EdgeRow>(
                    &format!(
                        "{EDGE_SELECT}((k.owner=:1 AND k.table_name=:2) OR (rc.owner=:3 AND rc.table_name=:4)) ORDER BY k.owner, k.constraint_name, kc.position"
                    ),
                    &[&focus.owner, &focus.name, &focus.owner, &focus.name],
                )?
                .map(|row| row.map(pair))
                .collect::<oracle::Result<Vec<_>>>()?;
            let mut columns = Vec::new();
            for table in graph_neighbours(&focus.table(), &pairs) {
                let rows = conn
                    .query_as::<ColumnRow>(
                        &format!(
                            "SELECT {COLUMN_SELECT} FROM all_tab_cols c WHERE c.owner=:1 AND c.table_name=:2 AND c.hidden_column='NO' ORDER BY c.column_id"
                        ),
                        &[&table.schema, &table.name],
                    )?
                    .collect::<oracle::Result<Vec<_>>>()?;
                columns.push((table, rows));
            }
            Ok(Some(TableRows { pairs, columns }))
        }
    })
    .await?
    .ok_or_else(|| {
        DriverError::new(
            ErrorKind::InvalidInput,
            "The ER diagram requires an available Oracle table",
        )
    })?;
    let (pairs, cut) = first_foreign_keys(rows.pairs);
    let kept = graph_neighbours(&focus.table(), &pairs);
    let mut graph = SchemaGraphBuilder::default();
    for (table, columns) in rows.columns {
        if !kept.contains(&table) {
            continue;
        }
        let id = table_id(&table.schema, &table.name);
        if !graph.table(id.clone(), Name::new(table.schema, table.name).qualified()) {
            break;
        }
        for column in columns {
            add_column(&mut graph, &id, column);
        }
    }
    for pair in pairs {
        add_edge(&mut graph, pair);
    }
    Ok(graph.finish_table(cut))
}
