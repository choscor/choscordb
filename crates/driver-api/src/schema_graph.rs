use crate::{
    MetadataAvailability, ObjectGraph, ObjectGraphColumn, ObjectGraphEdge, ObjectGraphTable,
    ObjectId,
};
use std::collections::{BTreeMap, HashMap};

pub const MAX_SCHEMA_GRAPH_TABLES: usize = 500;
pub const MAX_SCHEMA_GRAPH_COLUMNS: usize = 20_000;
pub const MAX_TABLE_GRAPH_KEYS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableRef {
    pub schema: String,
    pub name: String,
}

impl TableRef {
    pub fn new(schema: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            schema: schema.into(),
            name: name.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKeyPair {
    pub constraint: String,
    pub source: TableRef,
    pub source_column: String,
    pub target: TableRef,
    pub target_column: String,
}

pub fn graph_neighbours(focus: &TableRef, pairs: &[ForeignKeyPair]) -> Vec<TableRef> {
    let mut tables = vec![focus.clone()];
    for table in pairs.iter().flat_map(|pair| [&pair.source, &pair.target]) {
        if !tables.contains(table) {
            tables.push(table.clone());
        }
    }
    tables
}

pub fn first_foreign_keys(pairs: Vec<ForeignKeyPair>) -> (Vec<ForeignKeyPair>, bool) {
    let mut kept: Vec<ForeignKeyPair> = Vec::new();
    let mut keys = 0usize;
    for pair in pairs {
        if kept.last().is_none_or(|last| {
            last.constraint != pair.constraint || last.source.schema != pair.source.schema
        }) {
            keys += 1;
            if keys > MAX_TABLE_GRAPH_KEYS {
                return (kept, true);
            }
        }
        kept.push(pair);
    }
    (kept, false)
}

#[derive(Default)]
pub struct SchemaGraphBuilder {
    tables: Vec<ObjectGraphTable>,
    index: HashMap<String, usize>,
    edges: BTreeMap<String, ObjectGraphEdge>,
    columns: usize,
    tables_cut: bool,
    columns_cut: bool,
}

impl SchemaGraphBuilder {
    pub fn table(&mut self, id: ObjectId, qualified_name: String) -> bool {
        if self.tables.len() >= MAX_SCHEMA_GRAPH_TABLES {
            self.tables_cut = true;
            return false;
        }
        self.index.insert(id.0.clone(), self.tables.len());
        self.tables.push(ObjectGraphTable {
            id,
            qualified_name,
            columns: Vec::new(),
        });
        true
    }

    pub fn column(&mut self, table: &str, name: &str, database_type: &str, primary_key: bool) {
        let Some(&position) = self.index.get(table) else {
            return;
        };
        if self.columns >= MAX_SCHEMA_GRAPH_COLUMNS {
            self.columns_cut = true;
            return;
        }
        self.columns += 1;
        self.tables[position].columns.push(ObjectGraphColumn {
            name: name.into(),
            database_type: database_type.into(),
            primary_key,
            foreign_key: false,
        });
    }

    pub fn foreign_key(
        &mut self,
        constraint: &str,
        source_table: &str,
        source_column: &str,
        target_table: &str,
        target_column: &str,
    ) {
        let edge = self
            .edges
            .entry(format!("{source_table}\u{0}{constraint}"))
            .or_insert_with(|| ObjectGraphEdge {
                id: constraint.into(),
                source_id: ObjectId(source_table.into()),
                target_id: ObjectId(target_table.into()),
                source_columns: Vec::new(),
                target_columns: Vec::new(),
            });
        edge.source_columns.push(source_column.into());
        edge.target_columns.push(target_column.into());
    }

    pub fn finish_table(self, keys_cut: bool) -> ObjectGraph {
        let mut graph = self.finish();
        if keys_cut {
            let reason = format!(
                "The table has more than {MAX_TABLE_GRAPH_KEYS} direct foreign keys. The diagram shows the first {MAX_TABLE_GRAPH_KEYS}."
            );
            graph.availability = MetadataAvailability::Unavailable;
            if graph.reason.is_empty() {
                graph.reason = reason.clone();
            }
            graph.warnings.push(reason);
        }
        graph
    }

    pub fn finish(mut self) -> ObjectGraph {
        let mut graph = ObjectGraph::default();
        let mut outside = 0usize;
        for edge in std::mem::take(&mut self.edges).into_values() {
            let (Some(&source), true) = (
                self.index.get(&edge.source_id.0),
                self.index.contains_key(&edge.target_id.0),
            ) else {
                outside += 1;
                continue;
            };
            for column in &mut self.tables[source].columns {
                if edge.source_columns.contains(&column.name) {
                    column.foreign_key = true;
                }
            }
            graph.edges.push(edge);
        }
        if self.tables_cut {
            graph.availability = MetadataAvailability::Unavailable;
            graph.reason = format!("The diagram shows the first {MAX_SCHEMA_GRAPH_TABLES} tables.");
        }
        if self.columns_cut {
            graph.availability = MetadataAvailability::Unavailable;
            graph.warnings.push(format!(
                "The diagram shows the first {MAX_SCHEMA_GRAPH_COLUMNS} columns."
            ));
        }
        if outside > 0 {
            graph.warnings.push(if outside == 1 {
                "1 foreign key points to a table outside the diagram.".into()
            } else {
                format!("{outside} foreign keys point to tables outside the diagram.")
            });
        }
        graph.tables = self.tables;
        graph
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(constraint: &str, source: &str, target: &str) -> ForeignKeyPair {
        ForeignKeyPair {
            constraint: constraint.into(),
            source: TableRef::new("S", source),
            source_column: "X".into(),
            target: TableRef::new("S", target),
            target_column: "ID".into(),
        }
    }

    #[test]
    fn one_hop_tables_start_at_the_focus_and_stay_unique() {
        let tables = graph_neighbours(
            &TableRef::new("S", "ORDERS"),
            &[
                pair("FK1", "ORDERS", "CUSTOMERS"),
                pair("FK2", "LINES", "ORDERS"),
                pair("FK3", "ORDERS", "ORDERS"),
            ],
        );
        assert_eq!(
            tables,
            ["ORDERS", "CUSTOMERS", "LINES"].map(|name| TableRef::new("S", name))
        );
    }

    #[test]
    fn the_key_limit_counts_constraints_not_column_pairs() {
        let mut pairs: Vec<_> = (0..MAX_TABLE_GRAPH_KEYS)
            .flat_map(|key| {
                let name = format!("FK{key}");
                [pair(&name, "A", "B"), pair(&name, "A", "B")]
            })
            .collect();
        assert_eq!(first_foreign_keys(pairs.clone()), (pairs.clone(), false));
        let kept = pairs.clone();
        pairs.push(pair("FK_LAST", "A", "C"));
        assert_eq!(first_foreign_keys(pairs), (kept, true));
    }
}
