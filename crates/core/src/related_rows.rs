use crate::object_display_identity;
use crate::panel_machine::{PanelEvent, PanelState, step};
use choscordb_driver_api::{
    MetadataAvailability, ObjectGraph, ObjectId, Value, foreign_key_predicate,
};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedTable {
    pub object: ObjectId,
    pub qualified_name: String,
    pub name: String,
    pub source_columns: Vec<String>,
    pub target_columns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedTables {
    pub tables: Vec<RelatedTable>,
    pub state: PanelState,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedRows {
    pub filter: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelatedRowsGap {
    RowNotStored,
    UnknownKey,
    ColumnNotShown(String),
    NullKey(String),
    NotFilterable(String),
}

impl fmt::Display for RelatedRowsGap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RowNotStored => write!(formatter, "Apply the new row first"),
            Self::UnknownKey => write!(formatter, "The key columns are unknown"),
            Self::ColumnNotShown(column) => write!(formatter, "{column} is not in the result"),
            Self::NullKey(column) => write!(formatter, "{column} is NULL"),
            Self::NotFilterable(column) => write!(formatter, "{column} cannot be used in a filter"),
        }
    }
}

impl std::error::Error for RelatedRowsGap {}

fn qualified_name(graph: &ObjectGraph, object: &ObjectId) -> String {
    graph
        .tables
        .iter()
        .find(|table| table.id == *object)
        .map_or_else(|| object.0.clone(), |table| table.qualified_name.clone())
}

fn short_name(graph: &ObjectGraph, object: &ObjectId, home: &ObjectId) -> String {
    let identity =
        |object: &ObjectId| object_display_identity(&object.0, &qualified_name(graph, object));
    match (identity(object), identity(home).0) {
        ((Some(schema), name), home) if home.as_ref() != Some(&schema) => {
            format!("{schema}.{name}")
        }
        ((_, name), _) => name,
    }
}

pub fn related_tables(graph: &ObjectGraph, object: &ObjectId) -> RelatedTables {
    let mut tables: Vec<RelatedTable> = graph
        .edges
        .iter()
        .filter(|edge| edge.target_id == *object)
        .map(|edge| RelatedTable {
            object: edge.source_id.clone(),
            qualified_name: qualified_name(graph, &edge.source_id),
            name: short_name(graph, &edge.source_id, object),
            source_columns: edge.source_columns.clone(),
            target_columns: edge.target_columns.clone(),
        })
        .collect();
    tables.sort_by(|left, right| {
        (&left.qualified_name, &left.source_columns)
            .cmp(&(&right.qualified_name, &right.source_columns))
    });
    let (event, detail) = match graph.availability {
        MetadataAvailability::Unsupported => (PanelEvent::LoadUnsupported, graph.reason.clone()),
        MetadataAvailability::Unavailable => (
            PanelEvent::LoadedPartial,
            "Some tables that point to this row can be missing.".into(),
        ),
        MetadataAvailability::Available if tables.is_empty() => {
            (PanelEvent::LoadedNone, String::new())
        }
        MetadataAvailability::Available => (PanelEvent::LoadedRows, String::new()),
    };
    RelatedTables {
        tables,
        state: step(&PanelState::Loading, &event).unwrap_or(PanelState::Failed),
        detail,
    }
}

pub fn related_rows(
    table: &RelatedTable,
    stored: bool,
    row: &[(String, Value)],
) -> Result<RelatedRows, RelatedRowsGap> {
    if !stored {
        return Err(RelatedRowsGap::RowNotStored);
    }
    if table.source_columns.is_empty() || table.source_columns.len() != table.target_columns.len() {
        return Err(RelatedRowsGap::UnknownKey);
    }
    let mut filters = Vec::new();
    let mut summaries = Vec::new();
    for (source, target) in table.source_columns.iter().zip(&table.target_columns) {
        let (_, value) = row
            .iter()
            .find(|(column, _)| column == target)
            .ok_or_else(|| RelatedRowsGap::ColumnNotShown(target.clone()))?;
        if *value == Value::Null {
            return Err(RelatedRowsGap::NullKey(target.clone()));
        }
        let filter = foreign_key_predicate(source, value)
            .ok_or_else(|| RelatedRowsGap::NotFilterable(target.clone()))?;
        let quoted = format!("\"{}\"", source.replace('"', "\"\""));
        summaries.push(format!(
            "{source}{}",
            filter.strip_prefix(&quoted).unwrap_or(&filter)
        ));
        filters.push(filter);
    }
    Ok(RelatedRows {
        filter: filters.join(" AND "),
        summary: summaries.join(", "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::{ObjectGraphEdge, ObjectGraphTable};

    fn edge(source: &str, target: &str, columns: &[(&str, &str)]) -> ObjectGraphEdge {
        ObjectGraphEdge {
            id: format!("{source}:{target}"),
            source_id: ObjectId(source.into()),
            target_id: ObjectId(target.into()),
            source_columns: columns.iter().map(|(from, _)| (*from).into()).collect(),
            target_columns: columns.iter().map(|(_, to)| (*to).into()).collect(),
        }
    }

    fn graph(edges: Vec<ObjectGraphEdge>) -> ObjectGraph {
        ObjectGraph {
            tables: ["orders", "tickets", "customers"]
                .map(|name| ObjectGraphTable {
                    id: ObjectId(name.into()),
                    qualified_name: format!("shop.{name}"),
                    columns: Vec::new(),
                })
                .to_vec(),
            edges,
            ..ObjectGraph::default()
        }
    }

    fn table(columns: &[(&str, &str)]) -> RelatedTable {
        related_tables(
            &graph(vec![edge("orders", "customers", columns)]),
            &ObjectId("customers".into()),
        )
        .tables
        .remove(0)
    }

    fn row(values: &[(&str, Value)]) -> Vec<(String, Value)> {
        values
            .iter()
            .map(|(name, value)| ((*name).into(), value.clone()))
            .collect()
    }

    #[test]
    fn only_the_keys_that_point_to_the_table_are_related() {
        let found = related_tables(
            &graph(vec![
                edge("tickets", "customers", &[("buyer", "id")]),
                edge("customers", "cities", &[("city", "id")]),
                edge("orders", "customers", &[("payer_id", "id")]),
                edge("orders", "customers", &[("customer_id", "id")]),
                edge("customers", "customers", &[("parent", "id")]),
            ]),
            &ObjectId("customers".into()),
        );
        let named: Vec<_> = found
            .tables
            .iter()
            .map(|table| format!("{}.{}", table.qualified_name, table.source_columns[0]))
            .collect();
        assert_eq!(
            named,
            [
                "shop.customers.parent",
                "shop.orders.customer_id",
                "shop.orders.payer_id",
                "shop.tickets.buyer"
            ]
        );
        assert_eq!(found.state, PanelState::Ready);
    }

    #[test]
    fn a_table_of_another_schema_keeps_its_schema_in_the_name() {
        let id = |schema: &str, name: &str| format!("[\"{schema}\",\"{name}\"]");
        let customers = id("shop", "customers");
        let found = related_tables(
            &graph(vec![
                edge(&id("audit", "log"), &customers, &[("customer", "id")]),
                edge(&id("shop", "orders"), &customers, &[("customer", "id")]),
            ]),
            &ObjectId(customers.clone()),
        );
        let names: Vec<_> = found
            .tables
            .iter()
            .map(|table| table.name.as_str())
            .collect();
        assert_eq!(names, ["audit.log", "orders"]);
    }

    #[test]
    fn each_kind_of_answer_has_its_own_state() {
        let object = ObjectId("customers".into());
        assert_eq!(
            related_tables(&graph(vec![]), &object).state,
            PanelState::Empty
        );
        let mut partial = graph(vec![edge("orders", "customers", &[("customer_id", "id")])]);
        partial.availability = MetadataAvailability::Unavailable;
        let partial = related_tables(&partial, &object);
        assert_eq!(partial.state, PanelState::Incomplete);
        assert_eq!(partial.tables.len(), 1);
        assert!(!partial.detail.is_empty());
        let unsupported = ObjectGraph {
            availability: MetadataAvailability::Unsupported,
            reason: "No keys here".into(),
            ..ObjectGraph::default()
        };
        let unsupported = related_tables(&unsupported, &object);
        assert_eq!(unsupported.state, PanelState::Unsupported);
        assert_eq!(unsupported.detail, "No keys here");
    }

    #[test]
    fn a_key_becomes_a_filter_with_every_column() {
        let found = related_rows(
            &table(&[("region", "area"), ("cust\"no", "no")]),
            true,
            &row(&[
                ("no", Value::Integer(7)),
                ("area", Value::Text("O'Neil".into())),
            ]),
        )
        .unwrap();
        assert_eq!(
            found.filter,
            "\"region\" = 'O''Neil' AND \"cust\"\"no\" = 7"
        );
        assert_eq!(found.summary, "region = 'O''Neil', cust\"no = 7");
    }

    #[test]
    fn a_row_without_a_usable_key_gives_the_reason() {
        let single = table(&[("customer_id", "id")]);
        let gap = |table: &RelatedTable, stored, values: &[(&str, Value)]| {
            related_rows(table, stored, &row(values)).unwrap_err()
        };
        assert_eq!(
            gap(&single, false, &[("id", Value::Integer(1))]),
            RelatedRowsGap::RowNotStored
        );
        assert_eq!(
            gap(&single, true, &[("name", Value::Integer(1))]),
            RelatedRowsGap::ColumnNotShown("id".into())
        );
        assert_eq!(
            gap(&single, true, &[("id", Value::Null)]),
            RelatedRowsGap::NullKey("id".into())
        );
        assert_eq!(
            gap(&single, true, &[("id", Value::Binary(vec![1]))]),
            RelatedRowsGap::NotFilterable("id".into())
        );
        assert_eq!(
            gap(&table(&[]), true, &[("id", Value::Integer(1))]),
            RelatedRowsGap::UnknownKey
        );
        assert_eq!(
            RelatedRowsGap::NullKey("id".into()).to_string(),
            "id is NULL"
        );
    }
}
