use crate::panel_machine::PanelEvent;
use choscordb_driver_api::{MetadataAvailability, counted};

#[derive(Clone, Debug)]
pub struct GraphFacts<'a> {
    pub label: &'a str,
    pub whole_schema: bool,
    pub has_selected_table: bool,
    pub availability: MetadataAvailability,
    pub reason: &'a str,
    pub warnings: &'a [String],
    pub tables: usize,
    pub foreign_keys: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphReport {
    pub drawn: bool,
    pub event: PanelEvent,
    pub message: String,
}

pub fn graph_report(facts: &GraphFacts<'_>) -> GraphReport {
    let label = facts.label;
    let hidden = |event, message| GraphReport {
        drawn: false,
        event,
        message,
    };
    if facts.availability == MetadataAvailability::Unsupported {
        return hidden(
            PanelEvent::LoadUnsupported,
            format!("Unsupported: {}", facts.reason),
        );
    }
    if !facts.whole_schema && !facts.has_selected_table {
        return hidden(
            PanelEvent::LoadedPartial,
            format!("{label} · ERD incomplete: selected table metadata is unavailable"),
        );
    }
    let drawn = |event, message| GraphReport {
        drawn: true,
        event,
        message,
    };
    let foreign_keys = counted(facts.foreign_keys as u64, "foreign key");
    if facts.availability == MetadataAvailability::Unavailable || !facts.warnings.is_empty() {
        let details: Vec<_> = Some(facts.reason)
            .filter(|reason| !reason.is_empty())
            .into_iter()
            .chain(facts.warnings.iter().map(String::as_str))
            .collect();
        drawn(
            PanelEvent::LoadedPartial,
            format!("{label} · ERD incomplete: {}", details.join("; ")),
        )
    } else if facts.whole_schema && facts.tables == 0 {
        drawn(PanelEvent::LoadedNone, format!("{label} · No tables"))
    } else if facts.whole_schema {
        drawn(
            PanelEvent::LoadedRows,
            format!(
                "{label} · {}, {foreign_keys}",
                counted(facts.tables as u64, "table")
            ),
        )
    } else if facts.foreign_keys == 0 {
        drawn(
            PanelEvent::LoadedNone,
            format!("{label} · No foreign-key relationships"),
        )
    } else {
        drawn(
            PanelEvent::LoadedRows,
            format!(
                "{label} · {}, {foreign_keys}",
                counted(facts.tables.saturating_sub(1) as u64, "related table")
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: GraphFacts<'_> = GraphFacts {
        label: "main",
        whole_schema: true,
        has_selected_table: false,
        availability: MetadataAvailability::Available,
        reason: "",
        warnings: &[],
        tables: 3,
        foreign_keys: 2,
    };
    const TABLE: GraphFacts<'_> = GraphFacts {
        label: "orders",
        whole_schema: false,
        has_selected_table: true,
        ..SCHEMA
    };

    fn check(facts: GraphFacts<'_>, drawn: bool, event: PanelEvent, message: &str) {
        assert_eq!(
            graph_report(&facts),
            GraphReport {
                drawn,
                event,
                message: message.into()
            }
        );
    }

    #[test]
    fn a_complete_diagram_counts_its_tables_and_keys() {
        use PanelEvent::{LoadedNone, LoadedRows};
        check(SCHEMA, true, LoadedRows, "main · 3 tables, 2 foreign keys");
        check(
            TABLE,
            true,
            LoadedRows,
            "orders · 2 related tables, 2 foreign keys",
        );
        let pair = GraphFacts {
            tables: 2,
            foreign_keys: 1,
            ..TABLE
        };
        check(
            pair,
            true,
            LoadedRows,
            "orders · 1 related table, 1 foreign key",
        );
        let alone = GraphFacts {
            tables: 1,
            foreign_keys: 0,
            ..TABLE
        };
        check(
            alone,
            true,
            LoadedNone,
            "orders · No foreign-key relationships",
        );
        let empty = GraphFacts {
            tables: 0,
            foreign_keys: 0,
            ..SCHEMA
        };
        check(empty, true, LoadedNone, "main · No tables");
    }

    #[test]
    fn missing_metadata_is_never_reported_as_an_empty_schema() {
        let warnings = ["one".to_owned(), "two".to_owned()];
        let partial = GraphFacts {
            availability: MetadataAvailability::Unavailable,
            reason: "no access",
            warnings: &warnings,
            tables: 0,
            foreign_keys: 0,
            ..SCHEMA
        };
        check(
            partial,
            true,
            PanelEvent::LoadedPartial,
            "main · ERD incomplete: no access; one; two",
        );
    }

    #[test]
    fn a_diagram_without_its_subject_is_not_drawn() {
        let lost = GraphFacts {
            has_selected_table: false,
            ..TABLE
        };
        check(
            lost.clone(),
            false,
            PanelEvent::LoadedPartial,
            "orders · ERD incomplete: selected table metadata is unavailable",
        );
        let unsupported = GraphFacts {
            availability: MetadataAvailability::Unsupported,
            reason: "Redis has no tables",
            ..lost
        };
        check(
            unsupported,
            false,
            PanelEvent::LoadUnsupported,
            "Unsupported: Redis has no tables",
        );
    }
}
