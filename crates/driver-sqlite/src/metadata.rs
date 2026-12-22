use super::normalize;
use choscordb_driver_api::*;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
fn parts(id: &ObjectId) -> Result<Vec<String>> {
    serde_json::from_str(&id.0)
        .map_err(|_| DriverError::new(ErrorKind::InvalidInput, "Invalid SQLite object identifier"))
}
const MAX_GRAPH_TABLES: usize = 64;
const MAX_GRAPH_COLUMNS: usize = 256;
const MAX_GRAPH_TOTAL_COLUMNS: usize = 2048;
const MAX_GRAPH_EDGES: usize = 256;
const MAX_GRAPH_SCAN_TABLES: usize = 512;
const MAX_GRAPH_FK_ROWS: usize = 1024;
const MAX_GRAPH_PAYLOAD_BYTES: usize = 1024 * 1024;
const MAX_GRAPH_TEXT_BYTES: usize = 896 * 1024;

fn graph_payload_bytes(graph: &ObjectGraph) -> usize {
    serde_json::to_vec(graph)
        .expect("graph serialization")
        .len()
}

fn bound_graph_payload(graph: &mut ObjectGraph) -> Result<()> {
    let mut warned_tables = BTreeSet::new();
    let mut warned_edges = BTreeSet::new();
    let mut bytes = graph_payload_bytes(graph);
    while bytes > MAX_GRAPH_PAYLOAD_BYTES {
        if let Some(table) = graph
            .tables
            .iter_mut()
            .rev()
            .find(|table| !table.columns.is_empty())
        {
            let target_reduction = bytes - MAX_GRAPH_PAYLOAD_BYTES + 256;
            let mut removed = 0usize;
            while removed < target_reduction {
                let Some(column) = table.columns.pop() else {
                    break;
                };
                removed += serde_json::to_vec(&column)
                    .expect("column serialization")
                    .len()
                    + 1;
            }
            let name = table.qualified_name.clone();
            if warned_tables.insert(name.clone()) {
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason =
                    "ER diagram is incomplete: metadata exceeds the display limit".into();
                graph.warnings.push(format!(
                    "Additional columns of {} exceed the ER diagram metadata limit",
                    name
                ));
            }
        } else if let Some(edge) = graph
            .edges
            .iter_mut()
            .rev()
            .find(|edge| !edge.source_columns.is_empty() || !edge.target_columns.is_empty())
        {
            edge.source_columns.clear();
            edge.target_columns.clear();
            let id = edge.id.clone();
            if warned_edges.insert(id.clone()) {
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason =
                    "ER diagram is incomplete: metadata exceeds the display limit".into();
                graph.warnings.push(format!("Relationship {} has unavailable column endpoints at the ER diagram metadata limit", id));
            }
        } else {
            return Err(limit());
        }
        bytes = graph_payload_bytes(graph);
    }
    Ok(())
}

fn graph_id(schema: &str, table: &str) -> ObjectId {
    ObjectId(serde_json::to_string(&[schema, table]).expect("object name serialization"))
}

fn canonical_graph_target(
    db: &Connection,
    schema: &str,
    selected: &str,
    table_names: &[String],
    target: String,
) -> Result<String> {
    if target.eq_ignore_ascii_case(selected) {
        return Ok(selected.to_owned());
    }
    if let Some(name) = table_names
        .iter()
        .find(|name| name.eq_ignore_ascii_case(&target))
    {
        return Ok(name.clone());
    }
    Ok(db
        .query_row(
            &format!(
                "SELECT name FROM {}.sqlite_schema WHERE type='table' AND name=?1 COLLATE NOCASE",
                quote(schema)
            ),
            [&target],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(normalize)?
        .unwrap_or(target))
}

fn graph_table(
    db: &Connection,
    schema: &str,
    table: &str,
    retained_text: &mut usize,
) -> Result<(ObjectGraphTable, bool)> {
    let mut columns = Vec::new();
    let mut truncated = false;
    let mut foreign_columns = BTreeSet::new();
    let mut fk = db
        .prepare("SELECT DISTINCT \"from\" FROM pragma_foreign_key_list(?1,?2) LIMIT 257")
        .map_err(normalize)?;
    let fk_rows = fk
        .query_map(params![table, schema], |r| r.get::<_, String>(0))
        .map_err(normalize)?;
    for row in fk_rows {
        foreign_columns.insert(row.map_err(normalize)?);
    }
    let mut q = db.prepare("SELECT name,type,pk FROM pragma_table_xinfo(?1,?2) WHERE hidden != 1 ORDER BY cid LIMIT 257").map_err(normalize)?;
    let mut rows = q.query(params![table, schema]).map_err(normalize)?;
    while let Some(row) = rows.next().map_err(normalize)? {
        let name_ref = row.get_ref(0).map_err(normalize)?;
        let name = name_ref.as_str().map_err(|_| limit())?;
        let type_ref = row.get_ref(1).map_err(normalize)?;
        let database_type = type_ref.as_str().map_err(|_| limit())?;
        if columns.len() >= MAX_GRAPH_COLUMNS {
            truncated = true;
            break;
        }
        let bytes = name
            .len()
            .saturating_add(database_type.len())
            .saturating_add(128);
        if retained_text.saturating_add(bytes) > MAX_GRAPH_TEXT_BYTES {
            truncated = true;
            break;
        }
        *retained_text += bytes;
        let foreign_key = foreign_columns
            .iter()
            .any(|foreign| foreign.eq_ignore_ascii_case(name));
        columns.push(ObjectGraphColumn {
            name: name.to_owned(),
            database_type: database_type.to_owned(),
            primary_key: row.get::<_, i64>(2).map_err(normalize)? > 0,
            foreign_key,
        });
    }
    Ok((
        ObjectGraphTable {
            id: graph_id(schema, table),
            qualified_name: format!("{}.{}", quote(schema), quote(table)),
            columns,
        },
        truncated,
    ))
}

fn schema_graph(db: &Connection, schema: &str) -> Result<ObjectGraph> {
    let mut graph = SchemaGraphBuilder::default();
    let mut q = db
        .prepare(&format!(
            "SELECT name FROM {}.sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name LIMIT {}",
            quote(schema),
            MAX_SCHEMA_GRAPH_TABLES + 1
        ))
        .map_err(normalize)?;
    let names = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(normalize)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(normalize)?;
    let mut kept = Vec::new();
    for name in names {
        if !graph.table(
            graph_id(schema, &name),
            format!("{}.{}", quote(schema), quote(&name)),
        ) {
            break;
        }
        kept.push(name);
    }
    let primary_keys = |table: &str| -> Result<Vec<String>> {
        let mut q = db
            .prepare("SELECT name FROM pragma_table_info(?1,?2) WHERE pk>0 ORDER BY pk")
            .map_err(normalize)?;
        q.query_map(params![table, schema], |r| r.get::<_, String>(0))
            .map_err(normalize)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(normalize)
    };
    for table in &kept {
        let id = graph_id(schema, table).0;
        let mut q = db
            .prepare("SELECT name,type,pk FROM pragma_table_info(?1,?2) ORDER BY cid")
            .map_err(normalize)?;
        let mut rows = q.query(params![table, schema]).map_err(normalize)?;
        while let Some(r) = rows.next().map_err(normalize)? {
            let name: String = r.get(0).map_err(normalize)?;
            let database_type: String = r.get(1).map_err(normalize)?;
            graph.column(
                &id,
                &name,
                &database_type,
                r.get::<_, i64>(2).map_err(normalize)? > 0,
            );
        }
        let mut q = db
            .prepare("SELECT id,seq,\"table\",\"from\",\"to\" FROM pragma_foreign_key_list(?1,?2) ORDER BY id,seq")
            .map_err(normalize)?;
        let mut rows = q.query(params![table, schema]).map_err(normalize)?;
        while let Some(r) = rows.next().map_err(normalize)? {
            let key: i64 = r.get(0).map_err(normalize)?;
            let seq = usize::try_from(r.get::<_, i64>(1).map_err(normalize)?).map_err(|_| {
                DriverError::new(ErrorKind::InvalidInput, "Invalid foreign key position")
            })?;
            let target: String = r.get(2).map_err(normalize)?;
            let target = kept
                .iter()
                .find(|name| name.eq_ignore_ascii_case(&target))
                .cloned()
                .unwrap_or(target);
            let source_column: String = r.get(3).map_err(normalize)?;
            let target_column = match r.get::<_, Option<String>>(4).map_err(normalize)? {
                Some(column) => column,
                None => primary_keys(&target)?.get(seq).cloned().ok_or_else(|| {
                    DriverError::new(
                        ErrorKind::InvalidInput,
                        format!("The foreign key of {} has no target column", quote(table)),
                    )
                })?,
            };
            graph.foreign_key(
                &format!("{schema}:{table}:{key}"),
                &id,
                &source_column,
                &graph_id(schema, &target).0,
                &target_column,
            );
        }
    }
    Ok(graph.finish())
}
pub(crate) fn object_graph(db: &Connection, object: &ObjectId) -> Result<ObjectGraph> {
    let p = parts(object)?;
    if let [schema] = p.as_slice() {
        return schema_graph(db, schema);
    }
    let [schema, selected] = p.as_slice() else {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "A table identifier is required",
        ));
    };
    let kind: Option<String> = db
        .query_row(
            &format!(
                "SELECT type FROM {}.sqlite_schema WHERE name=?1",
                quote(schema)
            ),
            [selected],
            |r| r.get(0),
        )
        .optional()
        .map_err(normalize)?;
    if kind.as_deref() != Some("table") {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "ER diagram requires a table",
        ));
    }
    let mut graph = ObjectGraph::default();
    let mut table_names = Vec::new();
    let mut q = db.prepare(&format!("SELECT name FROM {}.sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name LIMIT 513", quote(schema))).map_err(normalize)?;
    let rows = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(normalize)?;
    for row in rows {
        if table_names.len() >= MAX_GRAPH_SCAN_TABLES {
            let omitted = row.map_err(normalize)?;
            graph.availability = MetadataAvailability::Unavailable;
            graph.reason =
                "ER diagram is incomplete: too many tables to scan for incoming foreign keys"
                    .into();
            graph.warnings.push(format!(
                "Incoming relationships from {}.{} and later tables may be omitted after the table scan limit",
                quote(schema), quote(&omitted)
            ));
            break;
        }
        table_names.push(row.map_err(normalize)?);
    }
    if !table_names.contains(selected) {
        table_names.push(selected.clone());
    }
    let mut edges = BTreeMap::<(String, i64), ObjectGraphEdge>::new();
    let mut neighbors = BTreeSet::new();
    let mut cut_edges = BTreeSet::new();
    let mut retained_text = 0usize;
    for table in &table_names {
        let mut q = db.prepare("SELECT id,seq,\"table\",\"from\",\"to\" FROM pragma_foreign_key_list(?1,?2) ORDER BY id,seq LIMIT 1025").map_err(normalize)?;
        let rows = q
            .query_map(params![table, schema], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(normalize)?;
        for (index, row) in rows.enumerate() {
            if index >= MAX_GRAPH_FK_ROWS {
                let (id, _, target, _, _) = row.map_err(normalize)?;
                let edge_id = format!("{}:{}:{}", schema, table, id);
                let key = (table.clone(), id);
                if let Some(edge) = edges.get_mut(&key) {
                    edge.source_columns.clear();
                    edge.target_columns.clear();
                    cut_edges.insert(edge_id.clone());
                } else if (table == selected || target.eq_ignore_ascii_case(selected))
                    && edges.len() < MAX_GRAPH_EDGES
                {
                    let target =
                        canonical_graph_target(db, schema, selected, &table_names, target)?;
                    neighbors.insert(if table == selected {
                        target.clone()
                    } else {
                        table.clone()
                    });
                    edges.insert(
                        key,
                        ObjectGraphEdge {
                            id: edge_id.clone(),
                            source_id: graph_id(schema, table),
                            target_id: graph_id(schema, &target),
                            source_columns: Vec::new(),
                            target_columns: Vec::new(),
                        },
                    );
                    cut_edges.insert(edge_id.clone());
                }
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason = "ER diagram is incomplete: foreign-key row limit reached".into();
                graph.warnings.push(format!(
                    "Relationship {} from {} is incomplete at the foreign-key row limit",
                    edge_id,
                    quote(table)
                ));
                break;
            }
            let (id, _seq, target, source_column, target_column) = row.map_err(normalize)?;
            if table != selected && !target.eq_ignore_ascii_case(selected) {
                continue;
            }
            let target = canonical_graph_target(db, schema, selected, &table_names, target)?;
            if edges.len() >= MAX_GRAPH_EDGES && !edges.contains_key(&(table.clone(), id)) {
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason = "ER diagram is incomplete: foreign-key limit reached".into();
                graph.warnings.push(format!(
                    "Additional relationship from {} is unavailable",
                    quote(table)
                ));
                continue;
            }
            neighbors.insert(if table == selected {
                target.clone()
            } else {
                table.clone()
            });
            let edge = edges
                .entry((table.clone(), id))
                .or_insert_with(|| ObjectGraphEdge {
                    id: format!("{}:{}:{}", schema, table, id),
                    source_id: graph_id(schema, table),
                    target_id: graph_id(schema, &target),
                    source_columns: Vec::new(),
                    target_columns: Vec::new(),
                });
            if cut_edges.contains(&edge.id) {
                continue;
            }
            let row_bytes = source_column
                .len()
                .saturating_add(target_column.as_ref().map_or(0, String::len))
                .saturating_add(64);
            if retained_text.saturating_add(row_bytes) > MAX_GRAPH_TEXT_BYTES {
                edge.source_columns.clear();
                edge.target_columns.clear();
                cut_edges.insert(edge.id.clone());
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason =
                    "ER diagram is incomplete: metadata exceeds the display limit".into();
                graph.warnings.push(format!("Relationship {} from {} has unavailable column endpoints at the ER diagram metadata limit", edge.id, quote(table)));
                continue;
            }
            retained_text += row_bytes;
            edge.source_columns.push(source_column);
            edge.target_columns.push(target_column.unwrap_or_default());
        }
    }
    neighbors.remove(selected);
    let (selected_table, truncated) = graph_table(db, schema, selected, &mut retained_text)?;
    if truncated {
        graph.availability = MetadataAvailability::Unavailable;
        graph.reason = "ER diagram is incomplete: table metadata limit reached".into();
        graph.warnings.push(format!(
            "Additional columns of {}.{} are unavailable",
            quote(schema),
            quote(selected)
        ));
    }
    graph.tables.push(selected_table);
    for name in neighbors {
        if graph.tables.len() >= MAX_GRAPH_TABLES {
            graph.availability = MetadataAvailability::Unavailable;
            graph.reason = "ER diagram is incomplete: related-table limit reached".into();
            graph.warnings.push(format!(
                "Columns of related table {}.{} are beyond the diagram limit",
                quote(schema),
                quote(&name)
            ));
            graph.tables.push(ObjectGraphTable {
                id: graph_id(schema, &name),
                qualified_name: format!("{}.{}", quote(schema), quote(&name)),
                columns: Vec::new(),
            });
            continue;
        }
        let exists: bool = db
            .query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM {}.sqlite_schema WHERE type='table' AND name=?1)",
                    quote(schema)
                ),
                [&name],
                |r| r.get(0),
            )
            .map_err(normalize)?;
        if !exists {
            graph.availability = MetadataAvailability::Unavailable;
            graph.reason = "ER diagram is incomplete: a related table is unavailable".into();
            graph.warnings.push(format!(
                "Related table {}.{} is unavailable",
                quote(schema),
                quote(&name)
            ));
            graph.tables.push(ObjectGraphTable {
                id: graph_id(schema, &name),
                qualified_name: format!("{}.{}", quote(schema), quote(&name)),
                columns: Vec::new(),
            });
        } else {
            let (table, truncated) = graph_table(db, schema, &name, &mut retained_text)?;
            if truncated {
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason = "ER diagram is incomplete: table metadata limit reached".into();
                graph.warnings.push(format!(
                    "Additional columns of {}.{} are unavailable",
                    quote(schema),
                    quote(&name)
                ));
            }
            graph.tables.push(table);
        }
    }
    let mut remaining_columns = MAX_GRAPH_TOTAL_COLUMNS;
    for table in &mut graph.tables {
        if table.columns.len() > remaining_columns {
            table.columns.truncate(remaining_columns);
            graph.availability = MetadataAvailability::Unavailable;
            graph.reason = "ER diagram is incomplete: total column limit reached".into();
            graph.warnings.push(format!(
                "Additional columns of {} are unavailable",
                table.qualified_name
            ));
        }
        remaining_columns -= table.columns.len();
    }
    for mut edge in edges.into_values() {
        if cut_edges.contains(&edge.id) {
            graph.edges.push(edge);
            continue;
        }
        if let Some(source) = graph.tables.iter().find(|t| t.id == edge.source_id) {
            for name in &mut edge.source_columns {
                if let Some(column) = source
                    .columns
                    .iter()
                    .find(|column| column.name.eq_ignore_ascii_case(name))
                {
                    *name = column.name.clone();
                }
            }
        }
        if edge.target_columns.iter().any(String::is_empty) {
            if let Some(table) = graph.tables.iter().find(|t| t.id == edge.target_id) {
                let target_parts = parts(&table.id)?;
                let mut q = db
                    .prepare("SELECT name FROM pragma_table_xinfo(?1,?2) WHERE pk>0 ORDER BY pk")
                    .map_err(normalize)?;
                let target: Vec<String> = q
                    .query_map(params![target_parts[1], schema], |r| r.get::<_, String>(0))
                    .map_err(normalize)?
                    .collect::<std::result::Result<_, _>>()
                    .map_err(normalize)?;
                if target.len() == edge.source_columns.len() {
                    edge.target_columns = target;
                }
            }
            if edge.target_columns.iter().any(String::is_empty) {
                edge.target_columns.clear();
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason =
                    "ER diagram is incomplete: a foreign-key target column is unknown".into();
                graph.warnings.push(format!(
                    "Relationship {} has an unresolved target column",
                    edge.id
                ));
            }
        }
        if let Some(target) = graph.tables.iter().find(|t| t.id == edge.target_id)
            && !target.columns.is_empty()
        {
            for name in &mut edge.target_columns {
                if let Some(column) = target
                    .columns
                    .iter()
                    .find(|column| column.name.eq_ignore_ascii_case(name))
                {
                    *name = column.name.clone();
                }
            }
            let missing = edge
                .target_columns
                .iter()
                .find(|name| !target.columns.iter().any(|column| &column.name == *name))
                .cloned();
            if let Some(missing) = missing {
                edge.target_columns.clear();
                graph.availability = MetadataAvailability::Unavailable;
                graph.reason =
                    "ER diagram is incomplete: a foreign-key target column is unavailable".into();
                graph.warnings.push(format!(
                    "Relationship {} references missing column {} of {}",
                    edge.id,
                    quote(&missing),
                    target.qualified_name
                ));
            }
        }
        if let Some(source) = graph.tables.iter_mut().find(|t| t.id == edge.source_id) {
            for column in &mut source.columns {
                if edge.source_columns.contains(&column.name) {
                    column.foreign_key = true;
                }
            }
        }
        graph.edges.push(edge);
    }
    bound_graph_payload(&mut graph)?;
    Ok(graph)
}
pub(crate) fn edit_target(db: &Connection, id: &ObjectId) -> Result<EditTarget> {
    let p = parts(id)?;
    let [schema, table] = p.as_slice() else {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "A table identifier is required",
        ));
    };
    let kind: String = db
        .query_row(
            &format!(
                "SELECT type FROM {}.sqlite_schema WHERE name=?1",
                quote(schema)
            ),
            [table],
            |r| r.get(0),
        )
        .map_err(normalize)?;
    let mut target = EditTarget {
        qualified_name: format!("{}.{}", quote(schema), quote(table)),
        parameter_style: "?".into(),
        ..Default::default()
    };
    if kind != "table" {
        target.reason = "Only base tables can be edited".into();
        return Ok(target);
    }
    let (without_rowid, strict): (bool, bool) = db
        .query_row(
            "SELECT wr,strict FROM pragma_table_list WHERE schema=?1 AND name=?2",
            params![schema, table],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(normalize)?;
    let has_primary_index: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_index_list(?1,?2) WHERE origin='pk')",
            params![table, schema],
            |r| r.get(0),
        )
        .map_err(normalize)?;
    let mut keys = Vec::<(i64, String)>::new();
    let mut statement = db
        .prepare(
            "SELECT name,type,\"notnull\",pk,hidden FROM pragma_table_xinfo(?1,?2) ORDER BY cid",
        )
        .map_err(normalize)?;
    let rows = statement
        .query_map(params![table, schema], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })
        .map_err(normalize)?;
    for row in rows {
        let (name, database_type, notnull, pk, hidden) = row.map_err(normalize)?;
        if hidden == 1 {
            continue;
        }
        let rowid_alias =
            pk > 0 && database_type.eq_ignore_ascii_case("INTEGER") && !has_primary_index;
        let nullable = notnull == 0 && !(pk > 0 && (without_rowid || strict || rowid_alias));
        if pk > 0 {
            keys.push((pk, name.clone()));
        }
        target.columns.push(EditColumn {
            name,
            database_type,
            nullable,
            generated: hidden != 0,
            key: false,
        });
    }
    keys.sort_by_key(|(position, _)| *position);
    target.key_columns = keys.into_iter().map(|(_, name)| name).collect();
    if target.key_columns.iter().any(|name| {
        target
            .columns
            .iter()
            .any(|column| column.name == *name && column.nullable)
    }) {
        target.key_columns.clear();
    }
    if target.key_columns.is_empty() {
        let mut indexes = db.prepare("SELECT name FROM pragma_index_list(?1,?2) WHERE \"unique\"=1 AND partial=0 ORDER BY seq").map_err(normalize)?;
        let names = indexes
            .query_map(params![table, schema], |r| r.get::<_, String>(0))
            .map_err(normalize)?;
        for name in names {
            let name = name.map_err(normalize)?;
            let mut columns = Vec::new();
            let mut valid = true;
            let mut info = db
                .prepare("SELECT name FROM pragma_index_xinfo(?1,?2) WHERE key=1 ORDER BY seqno")
                .map_err(normalize)?;
            let rows = info
                .query_map(params![name, schema], |r| r.get::<_, Option<String>>(0))
                .map_err(normalize)?;
            for row in rows {
                let Some(column) = row.map_err(normalize)? else {
                    valid = false;
                    break;
                };
                if !target
                    .columns
                    .iter()
                    .any(|c| c.name == column && !c.nullable && !c.generated)
                {
                    valid = false;
                    break;
                }
                columns.push(column);
            }
            if valid && !columns.is_empty() {
                target.key_columns = columns;
                break;
            }
        }
    }
    for column in &mut target.columns {
        column.key = target.key_columns.contains(&column.name);
    }
    if target.key_columns.is_empty() {
        target.reason = "No stable primary or nonnullable unique key; inserts only".into();
    }
    Ok(target)
}
pub(crate) fn edit_query(
    db: &Connection,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<EditQueryTarget> {
    let mut output = EditQueryTarget {
        reason: "Query shape cannot be proven editable".into(),
        ..Default::default()
    };
    let Some(shape) = simple_select(sql, &result_columns) else {
        return Ok(output);
    };
    if shape.schema.is_none() {
        let shadowed: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM temp.sqlite_schema WHERE name=?1)",
                [&shape.table],
                |r| r.get(0),
            )
            .map_err(normalize)?;
        if shadowed {
            return Ok(output);
        }
    }
    let schema = shape.schema.unwrap_or_else(|| "main".into());
    let id = ObjectId(
        serde_json::to_string(&[&schema, &shape.table])
            .map_err(|_| DriverError::new(ErrorKind::Internal, "Cannot identify table"))?,
    );
    let target = match edit_target(db, &id) {
        Ok(target) => target,
        Err(_) => return Ok(output),
    };
    if target.columns.is_empty() {
        return Ok(output);
    }
    let sources = shape.source_columns;
    if sources.len() != result_columns.len()
        || sources.iter().any(|source| {
            !source.is_empty() && !target.columns.iter().any(|column| column.name == *source)
        })
    {
        return Ok(output);
    }
    if sources
        .iter()
        .filter(|source| !source.is_empty())
        .any(|source| sources.iter().filter(|other| *other == source).count() > 1)
    {
        output.reason = "Duplicate source columns are ambiguous".into();
        return Ok(output);
    }
    if target.key_columns.is_empty() || target.key_columns.iter().any(|key| !sources.contains(key))
    {
        output.reason = "All stable key columns must be present".into();
        return Ok(output);
    }
    output.target = target;
    output.source_columns = sources;
    output.reason.clear();
    Ok(output)
}
pub(crate) fn result_cells(
    db: &Connection,
    object: Option<&ObjectId>,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<Vec<ResultCellMetadata>> {
    let mut output = vec![ResultCellMetadata::default(); result_columns.len()];
    let (schema, table, sources) = if let Some(object) = object {
        let p = parts(object)?;
        let [schema, table] = p.as_slice() else {
            return Ok(output);
        };
        (schema.clone(), table.clone(), result_columns)
    } else {
        let Some(shape) = simple_select(sql, &result_columns) else {
            return Ok(output);
        };
        if shape.schema.is_none() {
            let shadowed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM temp.sqlite_schema WHERE name=?1)",
                    [&shape.table],
                    |r| r.get(0),
                )
                .map_err(normalize)?;
            if shadowed {
                return Ok(output);
            }
        }
        (
            shape.schema.unwrap_or_else(|| "main".into()),
            shape.table,
            shape.source_columns,
        )
    };
    let kind: Option<String> = db
        .query_row(
            &format!(
                "SELECT type FROM {}.sqlite_schema WHERE name=?1",
                quote(&schema)
            ),
            [&table],
            |r| r.get(0),
        )
        .optional()
        .map_err(normalize)?;
    if kind.as_deref() != Some("table") {
        return Ok(output);
    }
    let source_object = serde_json::to_string(&[&schema, &table])
        .map_err(|_| DriverError::new(ErrorKind::Internal, "Cannot identify table"))?;
    let qualified = format!("{}.{}", quote(&schema), quote(&table));
    let source_id = ObjectId(source_object.clone());
    let columns = edit_target(db, &source_id)?
        .columns
        .into_iter()
        .map(|column| (column.name, column.nullable))
        .collect::<std::collections::HashMap<_, _>>();
    let mut foreign =
        std::collections::HashMap::<String, Vec<(i64, i64, String, Option<String>)>>::new();
    let mut stmt = db
        .prepare("SELECT id, seq, \"table\", \"from\", \"to\" FROM pragma_foreign_key_list(?1,?2)")
        .map_err(normalize)?;
    let rows = stmt
        .query_map(params![table, schema], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(normalize)?;
    let mut groups =
        std::collections::HashMap::<i64, Vec<(i64, String, String, Option<String>)>>::new();
    let mut row_count = 0usize;
    for row in rows {
        row_count += 1;
        if row_count > 10_000 {
            return Err(limit());
        }
        let (id, seq, target, from, to) = row.map_err(normalize)?;
        groups.entry(id).or_default().push((seq, from, target, to));
    }
    for (id, rows) in groups {
        if rows.len() == 1 {
            let (seq, from, target, to) = rows.into_iter().next().unwrap();
            foreign.entry(from).or_default().push((id, seq, target, to));
        } else {
            for (_, from, _, _) in rows {
                foreign
                    .entry(from)
                    .or_default()
                    .push((id, -1, String::new(), None));
            }
        }
    }
    for (meta, source) in output.iter_mut().zip(&sources) {
        if source.is_empty() || sources_ambiguous(&sources, source) {
            continue;
        }
        let Some(nullable) = columns.get(source) else {
            continue;
        };
        meta.source_column = source.clone();
        meta.source_object = source_object.clone();
        meta.source_qualified_name = qualified.clone();
        meta.nullable = Some(*nullable);
        let Some(entries) = foreign.get(source) else {
            continue;
        };
        if entries.len() != 1 {
            continue;
        }
        let (_, _, target, target_column) = &entries[0];
        if target.is_empty() {
            continue;
        }
        let target_kind: Option<String> = db
            .query_row(
                &format!(
                    "SELECT type FROM {}.sqlite_schema WHERE name=?1",
                    quote(&schema)
                ),
                [target],
                |r| r.get(0),
            )
            .optional()
            .map_err(normalize)?;
        if target_kind.as_deref() != Some("table") {
            continue;
        }
        let target_column =
            if let Some(name) = target_column.as_ref().filter(|name| !name.is_empty()) {
                name.clone()
            } else {
                let mut stmt = db
                    .prepare(
                        "SELECT name FROM pragma_table_xinfo(?1,?2) WHERE pk>0 ORDER BY pk LIMIT 2",
                    )
                    .map_err(normalize)?;
                let keys = stmt
                    .query_map(params![target, schema], |r| r.get::<_, String>(0))
                    .map_err(normalize)?
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .map_err(normalize)?;
                let [name] = keys.as_slice() else { continue };
                name.clone()
            };
        let target_exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo(?1,?2) WHERE name=?3 AND hidden!=1)",
            params![target, schema, target_column], |r| r.get(0)).map_err(normalize)?;
        if !target_exists {
            continue;
        }
        meta.fk_target_object = serde_json::to_string(&[&schema, target])
            .map_err(|_| DriverError::new(ErrorKind::Internal, "Cannot identify table"))?;
        meta.fk_target_qualified_name = format!("{}.{}", quote(&schema), quote(target));
        meta.fk_target_column = target_column;
    }
    Ok(output)
}
fn sources_ambiguous(columns: &[String], source: &str) -> bool {
    columns.iter().filter(|name| *name == source).count() > 1
}
const MAX_METADATA_BYTES: usize = 1024 * 1024;
fn limit() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "SQLite metadata exceeds the display limit",
    )
}
fn quoted_bytes(name: &str) -> usize {
    name.len()
        .saturating_add(name.bytes().filter(|b| *b == b'"').count())
        .saturating_add(2)
}
fn append_quoted(output: &mut String, name: &str) {
    output.push('"');
    for c in name.chars() {
        if c == '"' {
            output.push('"');
        }
        output.push(c);
    }
    output.push('"');
}
#[derive(Default)]
struct ByteCounter(usize);
impl std::io::Write for ByteCounter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl std::fmt::Write for ByteCounter {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0 = self.0.saturating_add(text.len());
        Ok(())
    }
}
struct Budget {
    bytes: usize,
    objects: usize,
}
impl Budget {
    fn new() -> Self {
        Self {
            bytes: std::mem::size_of::<Vec<SchemaObject>>(),
            objects: 0,
        }
    }
    fn reserve(&mut self, bytes: usize) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(bytes)
            .filter(|n| *n <= MAX_METADATA_BYTES)
            .ok_or_else(limit)?;
        Ok(())
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "the worker passes each piece of connection state separately"
    )]
    fn object(
        &mut self,
        parts: &[&str],
        parent: Option<&ObjectId>,
        name: &str,
        qualified: &[&str],
        kind: ObjectKind,
        has_children: bool,
    ) -> Result<SchemaObject> {
        if self.objects == 10_000 {
            return Err(limit());
        }
        let mut encoded = ByteCounter::default();
        serde_json::to_writer(&mut encoded, parts).expect("strings serialize");
        let qualified_bytes = qualified.iter().map(|s| quoted_bytes(s)).sum::<usize>()
            + qualified.len().saturating_sub(1);
        self.reserve(
            std::mem::size_of::<SchemaObject>()
                + encoded.0
                + parent.map_or(0, |p| p.0.len())
                + name.len()
                + qualified_bytes,
        )?;
        self.objects += 1;
        let mut id = Vec::with_capacity(encoded.0);
        serde_json::to_writer(&mut id, parts).expect("strings serialize");
        let mut qualified_name = String::with_capacity(qualified_bytes);
        for (i, part) in qualified.iter().enumerate() {
            if i > 0 {
                qualified_name.push('.');
            }
            append_quoted(&mut qualified_name, part);
        }
        Ok(SchemaObject {
            id: ObjectId(String::from_utf8(id).expect("JSON is UTF-8")),
            parent: parent.cloned(),
            name: name.to_owned(),
            qualified_name,
            kind,
            has_children,
            column: None,
            properties: Vec::new(),
        })
    }
    fn available(
        &mut self,
        object: &mut SchemaObject,
        name: &str,
        value: impl std::fmt::Display,
    ) -> Result<()> {
        let mut length = ByteCounter::default();
        std::fmt::write(&mut length, format_args!("{value}")).expect("metadata formats");
        self.reserve(std::mem::size_of::<MetadataProperty>() + name.len() + length.0)?;
        let mut text = String::with_capacity(length.0);
        std::fmt::write(&mut text, format_args!("{value}")).expect("metadata formats");
        object.properties.reserve_exact(1);
        object.properties.push(MetadataProperty {
            name: name.into(),
            value: text,
            availability: MetadataAvailability::Available,
            reason: String::new(),
        });
        Ok(())
    }
    fn property(&mut self, object: &mut SchemaObject, property: MetadataProperty) -> Result<()> {
        self.reserve(
            std::mem::size_of::<MetadataProperty>()
                + property.name.capacity()
                + property.value.capacity()
                + property.reason.capacity(),
        )?;
        object.properties.reserve_exact(1);
        object.properties.push(property);
        Ok(())
    }
}
fn push(output: &mut Vec<SchemaObject>, object: SchemaObject) {
    output.reserve_exact(1);
    output.push(object);
}
fn load_inner(db: &Connection, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
    let mut budget = Budget::new();
    let mut output = Vec::new();
    let Some(parent) = parent else {
        let mut q = db.prepare("PRAGMA database_list").map_err(normalize)?;
        let mut rows = q.query([]).map_err(normalize)?;
        while let Some(row) = rows.next().map_err(normalize)? {
            let name: &str = row
                .get_ref(1)
                .map_err(normalize)?
                .as_str()
                .map_err(|_| limit())?;
            push(
                &mut output,
                budget.object(&[name], None, name, &[name], ObjectKind::Database, true)?,
            );
        }
        return Ok(output);
    };
    let names = parts(&parent)?;
    match names.as_slice() {
        [schema] => {
            for (label, key) in [("Tables", "table"), ("Views", "view"), ("Indexes", "index")] {
                push(
                    &mut output,
                    budget.object(
                        &[schema, "group", key],
                        Some(&parent),
                        label,
                        &[schema],
                        ObjectKind::Group,
                        true,
                    )?,
                );
            }
            Ok(output)
        }
        [schema, marker, requested]
            if marker == "group" && matches!(requested.as_str(), "table" | "view" | "index") =>
        {
            if requested == "index" {
                let sql = format!(
                    "SELECT name,tbl_name,sql FROM {}.sqlite_schema WHERE type='index' ORDER BY name LIMIT 10001",
                    quote(schema)
                );
                let mut q = db.prepare(&sql).map_err(normalize)?;
                let mut rows = q.query([]).map_err(normalize)?;
                while let Some(row) = rows.next().map_err(normalize)? {
                    let name: String = row.get(0).map_err(normalize)?;
                    let table: String = row.get(1).map_err(normalize)?;
                    let definition: Option<String> = row.get(2).map_err(normalize)?;
                    let mut index = budget.object(
                        &[schema, &table, "index", &name],
                        Some(&parent),
                        &name,
                        &[schema, &name],
                        ObjectKind::Index,
                        false,
                    )?;
                    budget.available(
                        &mut index,
                        "Table",
                        format!("{}.{}", quote(schema), quote(&table)),
                    )?;
                    let (unique, partial): (bool, bool) = db
                        .query_row(
                            "SELECT \"unique\",partial FROM pragma_index_list(?1,?2) WHERE name=?3",
                            params![table, schema, name],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .map_err(normalize)?;
                    budget.available(&mut index, "Unique", MetadataProperty::flag_text(unique))?;
                    budget.available(
                        &mut index,
                        "Partial",
                        MetadataProperty::flag_text(partial),
                    )?;
                    budget.property(
                        &mut index,
                        match definition {
                            Some(ddl) => MetadataProperty::available("Definition", ddl),
                            None => MetadataProperty {
                                name: "Definition".into(),
                                value: String::new(),
                                availability: MetadataAvailability::Unavailable,
                                reason: "SQLite creates this index implicitly for a constraint"
                                    .into(),
                            },
                        },
                    )?;
                    push(&mut output, index);
                }
                return Ok(output);
            }
            let sql = format!(
                "SELECT name,type FROM {}.sqlite_schema WHERE type=?1 AND name NOT LIKE 'sqlite_%' ORDER BY name LIMIT 10001",
                quote(schema)
            );
            let mut q = db.prepare(&sql).map_err(normalize)?;
            let mut rows = q.query([requested]).map_err(normalize)?;
            while let Some(row) = rows.next().map_err(normalize)? {
                let name: &str = row
                    .get_ref(0)
                    .map_err(normalize)?
                    .as_str()
                    .map_err(|_| limit())?;
                let kind: &str = row
                    .get_ref(1)
                    .map_err(normalize)?
                    .as_str()
                    .map_err(|_| limit())?;
                push(
                    &mut output,
                    budget.object(
                        &[schema, name],
                        Some(&parent),
                        name,
                        &[schema, name],
                        if kind == "view" {
                            ObjectKind::View
                        } else {
                            ObjectKind::Table
                        },
                        true,
                    )?,
                );
            }
            Ok(output)
        }
        [schema, table] => {
            let (without_rowid, strict): (bool, bool) = db
                .query_row(
                    "SELECT wr,strict FROM pragma_table_list WHERE schema=?1 AND name=?2",
                    params![schema, table],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(normalize)?;
            let has_primary_index: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_index_list(?1,?2) WHERE origin='pk')",
                    params![table, schema],
                    |row| row.get(0),
                )
                .map_err(normalize)?;
            let mut q = db
                .prepare("SELECT name,type,\"notnull\",pk,dflt_value,hidden FROM pragma_table_xinfo(?1,?2) LIMIT 10001")
                .map_err(normalize)?;
            let mut rows = q.query(params![table, schema]).map_err(normalize)?;
            while let Some(r) = rows.next().map_err(normalize)? {
                let name: String = r.get(0).map_err(normalize)?;
                let ty: String = r.get(1).map_err(normalize)?;
                let pk: i64 = r.get(3).map_err(normalize)?;
                let mut obj = budget.object(
                    &[schema, table, "column", &name],
                    Some(&parent),
                    &name,
                    &[schema, table, &name],
                    ObjectKind::Column,
                    false,
                )?;
                let rowid_alias =
                    pk > 0 && ty.eq_ignore_ascii_case("INTEGER") && !has_primary_index;
                let required_primary_key = pk > 0 && (without_rowid || strict || rowid_alias);
                budget.reserve(name.len() + ty.capacity())?;
                obj.column = Some(Column {
                    name: name.clone(),
                    database_type: ty,
                    precision: None,
                    scale: None,
                    timezone: None,
                    nullable: Some(
                        r.get::<_, i64>(2).map_err(normalize)? == 0 && !required_primary_key,
                    ),
                });
                budget.available(
                    &mut obj,
                    "Default",
                    r.get::<_, Option<String>>(4)
                        .map_err(normalize)?
                        .unwrap_or_else(|| "No default".into()),
                )?;
                budget.available(&mut obj, choscordb_driver_api::PRIMARY_KEY_POSITION, pk)?;
                budget.available(
                    &mut obj,
                    "Generated",
                    match r.get::<_, i64>(5).map_err(normalize)? {
                        2 => "Virtual",
                        3 => "Stored",
                        1 => "Hidden",
                        _ => "No",
                    },
                )?;
                push(&mut output, obj);
                if pk > 0 {
                    push(
                        &mut output,
                        budget.object(
                            &[schema, table, "pk", &name],
                            Some(&parent),
                            &name,
                            &[&name],
                            ObjectKind::PrimaryKey,
                            false,
                        )?,
                    );
                }
            }
            let mut q = db
                .prepare("SELECT name,\"unique\" FROM pragma_index_list(?1,?2)")
                .map_err(normalize)?;
            let mut rows = q.query(params![table, schema]).map_err(normalize)?;
            while let Some(r) = rows.next().map_err(normalize)? {
                let name: String = r.get(0).map_err(normalize)?;
                push(
                    &mut output,
                    budget.object(
                        &[schema, table, "index", &name],
                        Some(&parent),
                        &name,
                        &[schema, &name],
                        ObjectKind::Index,
                        false,
                    )?,
                );
                if r.get::<_, i64>(1).map_err(normalize)? != 0 {
                    push(
                        &mut output,
                        budget.object(
                            &[schema, table, "unique", &name],
                            Some(&parent),
                            &name,
                            &[&name],
                            ObjectKind::UniqueKey,
                            false,
                        )?,
                    );
                }
            }
            let mut q = db
                .prepare("SELECT id,\"from\" FROM pragma_foreign_key_list(?1,?2)")
                .map_err(normalize)?;
            let mut rows = q.query(params![table, schema]).map_err(normalize)?;
            while let Some(r) = rows.next().map_err(normalize)? {
                let key = r.get::<_, i64>(0).map_err(normalize)?.to_string();
                let name: String = r.get(1).map_err(normalize)?;
                push(
                    &mut output,
                    budget.object(
                        &[schema, table, "fk", &key, &name],
                        Some(&parent),
                        &name,
                        &[&name],
                        ObjectKind::ForeignKey,
                        false,
                    )?,
                );
            }
            let mut q = db
                .prepare(&format!(
                    "SELECT name,sql FROM {}.sqlite_schema WHERE type='trigger' AND tbl_name=?1 ORDER BY name",
                    quote(schema)
                ))
                .map_err(normalize)?;
            let mut rows = q.query([table]).map_err(normalize)?;
            while let Some(r) = rows.next().map_err(normalize)? {
                let name: String = r.get(0).map_err(normalize)?;
                let stored: String = r.get(1).map_err(normalize)?;
                let definition = schema_trigger_sql(schema, &name, &stored).unwrap_or(stored);
                let (timing, event) = trigger_timing_and_event(&definition);
                let mut obj = budget.object(
                    &[schema, table, "trigger", &name],
                    Some(&parent),
                    &name,
                    &[schema, &name],
                    ObjectKind::Trigger,
                    false,
                )?;
                budget.available(&mut obj, "Timing", timing)?;
                budget.available(&mut obj, "Event", event)?;
                budget.available(&mut obj, "Definition", definition)?;
                push(&mut output, obj);
            }
            for obj in &mut output {
                let p = parts(&obj.id)?;
                match obj.kind {
                    ObjectKind::Index | ObjectKind::UniqueKey => {
                        let name = &p[3];
                        let (unique, partial): (bool, bool) = db.query_row("SELECT \"unique\",partial FROM pragma_index_list(?1,?2) WHERE name=?3", params![table, schema, name], |r| Ok((r.get(0)?, r.get(1)?))).map_err(normalize)?;
                        budget.available(obj, "Unique", MetadataProperty::flag_text(unique))?;
                        budget.available(obj, "Partial", MetadataProperty::flag_text(partial))?;
                        let mut q = db.prepare("SELECT name,cid FROM pragma_index_xinfo(?1,?2) WHERE key=1 ORDER BY seqno LIMIT 10001").map_err(normalize)?;
                        let mut rows = q.query(params![name, schema]).map_err(normalize)?;
                        let mut columns = String::new();
                        while let Some(row) = rows.next().map_err(normalize)? {
                            let borrowed = row.get_ref(0).map_err(normalize)?;
                            let text = match borrowed {
                                rusqlite::types::ValueRef::Null => None,
                                _ => Some(borrowed.as_str().map_err(|_| limit())?),
                            };
                            let fallback = if row.get::<_, i64>(1).map_err(normalize)? == -1 {
                                "rowid"
                            } else {
                                "Expression (see definition)"
                            };
                            let additional = text.map_or(fallback.len(), quoted_bytes)
                                + if columns.is_empty() { 0 } else { 2 };
                            let needed = budget
                                .bytes
                                .saturating_add(std::mem::size_of::<MetadataProperty>())
                                .saturating_add("Columns".len())
                                .saturating_add(columns.len())
                                .saturating_add(additional);
                            if needed > MAX_METADATA_BYTES {
                                return Err(limit());
                            }
                            columns.reserve_exact(additional);
                            if !columns.is_empty() {
                                columns.push_str(", ");
                            }
                            if let Some(text) = text {
                                append_quoted(&mut columns, text);
                            } else {
                                columns.push_str(fallback);
                            }
                        }
                        budget.available(obj, "Columns", columns)?;
                        let ddl: Option<String> = db
                            .query_row(
                                &format!(
                                    "SELECT sql FROM {}.sqlite_schema WHERE name=?1",
                                    quote(schema)
                                ),
                                [name],
                                |r| r.get::<_, Option<String>>(0),
                            )
                            .optional()
                            .map_err(normalize)?
                            .flatten();
                        budget.property(
                            obj,
                            match ddl {
                                Some(ddl) => MetadataProperty::available("Definition", ddl),
                                None => MetadataProperty {
                                    name: "Definition".into(),
                                    value: String::new(),
                                    availability: MetadataAvailability::Unavailable,
                                    reason: "SQLite creates this index implicitly for a constraint"
                                        .into(),
                                },
                            },
                        )?;
                    }
                    ObjectKind::ForeignKey => {
                        let (target, column, update, delete): (String, Option<String>, String, String) = db.query_row("SELECT \"table\",\"to\",on_update,on_delete FROM pragma_foreign_key_list(?1,?2) WHERE id=?3 AND \"from\"=?4", params![table,schema,p[3].parse::<i64>().map_err(|_| DriverError::new(ErrorKind::InvalidInput,"Invalid foreign key identifier"))?,p[4]], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(normalize)?;
                        budget.available(obj, "Columns", quote(&obj.name))?;
                        budget.available(
                            obj,
                            "References",
                            format!(
                                "{}.{} ({})",
                                quote(schema),
                                quote(&target),
                                column
                                    .map(|v| quote(&v))
                                    .unwrap_or_else(|| "Primary key".into())
                            ),
                        )?;
                        budget.available(obj, "On update", update)?;
                        budget.available(obj, "On delete", delete)?;
                    }
                    ObjectKind::PrimaryKey => budget.available(obj, "Columns", quote(&obj.name))?,
                    _ => {}
                }
            }
            Ok(output)
        }
        _ => Ok(vec![]),
    }
}
fn keyword<'a>(text: &'a str, words: &[&str]) -> Option<&'a str> {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    words
        .iter()
        .any(|word| text[..end].eq_ignore_ascii_case(word))
        .then(|| text[end..].trim_start())
}

fn trigger_name_end(text: &str, name: &str) -> Option<usize> {
    let close = match text.chars().next()? {
        '"' => '"',
        '`' => '`',
        '\'' => '\'',
        '[' => ']',
        _ => {
            let end = text
                .find(|c: char| c.is_whitespace() || c == '(')
                .unwrap_or(text.len());
            return text[..end].eq_ignore_ascii_case(name).then_some(end);
        }
    };
    let mut unquoted = String::new();
    let mut characters = text.char_indices().skip(1).peekable();
    while let Some((index, character)) = characters.next() {
        if character != close {
            unquoted.push(character);
        } else if close != ']' && characters.peek().is_some_and(|(_, next)| *next == close) {
            unquoted.push(close);
            characters.next();
        } else {
            return (unquoted == name).then_some(index + 1);
        }
    }
    None
}

fn schema_trigger_sql(schema: &str, name: &str, sql: &str) -> Option<String> {
    let rest = keyword(sql.trim_start(), &["CREATE"])?;
    let rest = keyword(rest, &["TEMP", "TEMPORARY"]).unwrap_or(rest);
    let rest = keyword(rest, &["TRIGGER"])?;
    let rest = keyword(rest, &["IF"])
        .and_then(|rest| keyword(rest, &["NOT"]))
        .and_then(|rest| keyword(rest, &["EXISTS"]))
        .unwrap_or(rest);
    let end = trigger_name_end(rest, name)?;
    Some(format!(
        "CREATE TRIGGER {}.{}{}",
        quote(schema),
        quote(name),
        &rest[end..]
    ))
}

fn trigger_timing_and_event(definition: &str) -> (&'static str, &'static str) {
    let mut timing = "BEFORE";
    let mut quote: Option<char> = None;
    let mut word = String::new();
    for character in definition.chars().chain(std::iter::once(' ')) {
        if let Some(close) = quote {
            if character == close {
                quote = None;
            }
            continue;
        }
        if character.is_ascii_alphanumeric() || character == '_' {
            word.push(character.to_ascii_uppercase());
            continue;
        }
        match word.as_str() {
            "BEFORE" => timing = "BEFORE",
            "AFTER" => timing = "AFTER",
            "INSTEAD" => timing = "INSTEAD OF",
            "INSERT" => return (timing, "INSERT"),
            "UPDATE" => return (timing, "UPDATE"),
            "DELETE" => return (timing, "DELETE"),
            _ => {}
        }
        word.clear();
        quote = match character {
            '"' | '\'' | '`' => Some(character),
            '[' => Some(']'),
            _ => None,
        };
    }
    (timing, "")
}
pub fn ddl(db: &Connection, object: ObjectId) -> Result<String> {
    let p = parts(&object)?;
    let (schema, name) = match p.as_slice() {
        [schema, name] => (schema, name),
        [schema, _, marker, name] if marker == "index" => (schema, name),
        _ => {
            return Err(DriverError::new(
                ErrorKind::Unsupported,
                "DDL requires a table, view, or explicit index",
            ));
        }
    };
    let mut statement = db
        .prepare(&format!(
            "SELECT sql FROM {}.sqlite_schema WHERE name=?1",
            quote(schema)
        ))
        .map_err(normalize)?;
    let mut rows = statement.query([name]).map_err(normalize)?;
    let row = rows.next().map_err(normalize)?.ok_or_else(|| {
        DriverError::new(ErrorKind::StaleHandle, "SQLite object no longer exists")
    })?;
    let text = row.get_ref(0).map_err(normalize)?.as_str().map_err(|_| {
        DriverError::new(
            ErrorKind::Unsupported,
            "SQLite does not expose a definition for this object",
        )
    })?;
    if text.len() > 1024 * 1024 {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "SQLite DDL exceeds the display limit",
        ));
    }
    Ok(text.to_owned())
}

pub fn load(db: &Connection, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
    if let Some(ref parent) = parent {
        let names = parts(parent)?;
        if let Some(schema) = names.first() {
            let sql = if names.len() == 1 || names.get(1).is_some_and(|name| name == "group") {
                format!(
                    "SELECT COALESCE(SUM(length(CAST(name AS BLOB))),0) FROM {}.sqlite_schema",
                    quote(schema)
                )
            } else {
                format!(
                    "SELECT COALESCE(SUM(length(CAST(name AS BLOB)) + COALESCE(length(CAST(sql AS BLOB)),0)),0) FROM {}.sqlite_schema WHERE tbl_name=?1",
                    quote(schema)
                )
            };
            let size: i64 = if names.len() == 1 || names.get(1).is_some_and(|name| name == "group")
            {
                db.query_row(&sql, [], |r| r.get(0))
            } else {
                db.query_row(&sql, [&names[1]], |r| r.get(0))
            }
            .map_err(normalize)?;
            if size > 1024 * 1024 {
                return Err(DriverError::new(
                    ErrorKind::ResourceLimit,
                    "SQLite metadata exceeds the display limit",
                ));
            }
        }
    }
    load_inner(db, parent)
}
