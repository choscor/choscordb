use crate::metadata::{column_type, table_filter};
use crate::object::{Key, Name, OracleObject, Relation};
use crate::session::{Guard, call};
use choscordb_driver_api::{
    DriverError, ErrorKind, MAX_SCHEMA_GRAPH_COLUMNS, MAX_SCHEMA_GRAPH_TABLES,
    MetadataAvailability, ObjectGraph, ObjectId, Result, SchemaGraphBuilder,
};
use std::sync::Arc;

const MAX_EDGES: usize = 128;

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

type EdgeRow = (String, String, String, String, String, String, String);

const COLUMN_SELECT: &str = "c.column_name, c.data_type, c.data_length, c.char_length, c.char_used, c.data_precision, c.data_scale, (SELECT COUNT(*) FROM all_constraints k JOIN all_cons_columns kc ON kc.owner=k.owner AND kc.constraint_name=k.constraint_name AND kc.table_name=k.table_name WHERE k.owner=c.owner AND k.table_name=c.table_name AND k.constraint_type='P' AND kc.column_name=c.column_name)";

const EDGE_SELECT: &str = "SELECT k.owner, k.constraint_name, k.table_name, kc.column_name, rc.owner, rc.table_name, rc.column_name FROM all_constraints k JOIN all_cons_columns kc ON kc.owner=k.owner AND kc.constraint_name=k.constraint_name AND kc.table_name=k.table_name JOIN all_cons_columns rc ON rc.owner=k.r_owner AND rc.constraint_name=k.r_constraint_name AND rc.position=kc.position WHERE k.constraint_type='R' AND ";

fn table_id(owner: &str, table: &str) -> ObjectId {
    OracleObject::Relation(Name::new(owner, table), Relation::Table).id()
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

fn add_edge(graph: &mut SchemaGraphBuilder, row: EdgeRow) {
    let (owner, constraint, source, source_column, target_owner, target, target_column) = row;
    graph.foreign_key(
        &OracleObject::Key(Name::new(owner.clone(), constraint), Key::Foreign)
            .id()
            .0,
        &table_id(&owner, &source).0,
        &source_column,
        &table_id(&target_owner, &target).0,
        &target_column,
    );
}

fn incomplete(graph: &mut ObjectGraph, reason: String) {
    graph.availability = MetadataAvailability::Unavailable;
    if graph.reason.is_empty() {
        graph.reason = reason.clone();
    }
    graph.warnings.push(reason);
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
        add_edge(&mut graph, edge);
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
    edges: Vec<EdgeRow>,
    columns: Vec<(Name, Vec<ColumnRow>)>,
}

pub(crate) fn neighbours(focus: &Name, edges: &[EdgeRow]) -> Vec<Name> {
    let mut tables = vec![focus.clone()];
    for (owner, _, source, _, target_owner, target, _) in edges {
        for name in [Name::new(owner, source), Name::new(target_owner, target)] {
            if !tables.contains(&name) {
                tables.push(name);
            }
        }
    }
    tables
}

pub(crate) fn first_constraints(edges: Vec<EdgeRow>, limit: usize) -> (Vec<EdgeRow>, bool) {
    let mut kept = Vec::new();
    let mut constraints = 0usize;
    let mut last: Option<(String, String)> = None;
    for edge in edges {
        let key = (edge.0.clone(), edge.1.clone());
        if last.as_ref() != Some(&key) {
            constraints += 1;
            if constraints > limit {
                return (kept, true);
            }
            last = Some(key);
        }
        kept.push(edge);
    }
    (kept, false)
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
            let edges = conn
                .query_as::<EdgeRow>(
                    &format!(
                        "{EDGE_SELECT}((k.owner=:1 AND k.table_name=:2) OR (rc.owner=:3 AND rc.table_name=:4)) ORDER BY k.owner, k.constraint_name, kc.position"
                    ),
                    &[&focus.owner, &focus.name, &focus.owner, &focus.name],
                )?
                .collect::<oracle::Result<Vec<_>>>()?;
            let mut columns = Vec::new();
            for table in neighbours(&focus, &edges) {
                let rows = conn
                    .query_as::<ColumnRow>(
                        &format!(
                            "SELECT {COLUMN_SELECT} FROM all_tab_cols c WHERE c.owner=:1 AND c.table_name=:2 AND c.hidden_column='NO' ORDER BY c.column_id"
                        ),
                        &[&table.owner, &table.name],
                    )?
                    .collect::<oracle::Result<Vec<_>>>()?;
                columns.push((table, rows));
            }
            Ok(Some(TableRows { edges, columns }))
        }
    })
    .await?
    .ok_or_else(|| {
        DriverError::new(
            ErrorKind::InvalidInput,
            "The ER diagram requires an available Oracle table",
        )
    })?;
    let (edges, cut) = first_constraints(rows.edges, MAX_EDGES);
    let kept = neighbours(&focus, &edges);
    let mut graph = SchemaGraphBuilder::default();
    for (table, columns) in rows.columns {
        if !kept.contains(&table) {
            continue;
        }
        let id = table_id(&table.owner, &table.name);
        if !graph.table(id.clone(), table.qualified()) {
            break;
        }
        for column in columns {
            add_column(&mut graph, &id, column);
        }
    }
    for edge in edges {
        add_edge(&mut graph, edge);
    }
    let mut graph = graph.finish();
    if cut {
        incomplete(
            &mut graph,
            format!(
                "The table has more than {MAX_EDGES} direct foreign keys. The diagram shows the first {MAX_EDGES}."
            ),
        );
    }
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(constraint: &str, source: &str, target: &str) -> EdgeRow {
        (
            "S".into(),
            constraint.into(),
            source.into(),
            "X".into(),
            "S".into(),
            target.into(),
            "ID".into(),
        )
    }

    #[test]
    fn one_hop_tables_start_at_the_focus_and_stay_unique() {
        let focus = Name::new("S", "ORDERS");
        let tables = neighbours(
            &focus,
            &[
                edge("FK1", "ORDERS", "CUSTOMERS"),
                edge("FK2", "LINES", "ORDERS"),
                edge("FK3", "ORDERS", "ORDERS"),
            ],
        );
        assert_eq!(
            tables,
            [
                Name::new("S", "ORDERS"),
                Name::new("S", "CUSTOMERS"),
                Name::new("S", "LINES")
            ]
        );
    }

    #[test]
    fn edge_limit_counts_constraints_not_column_pairs() {
        let rows = vec![
            edge("FK1", "A", "B"),
            edge("FK1", "A", "B"),
            edge("FK2", "A", "C"),
            edge("FK3", "A", "D"),
        ];
        let (kept, cut) = first_constraints(rows.clone(), 2);
        assert_eq!(kept, rows[..3]);
        assert!(cut);
        assert_eq!(first_constraints(rows.clone(), 3), (rows, false));
    }
}
