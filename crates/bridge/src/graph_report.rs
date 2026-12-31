use crate::ffi;
use choscordb_core::{
    graph_report::{GraphFacts, graph_report},
    panel_machine::PanelEvent,
};
use choscordb_driver_api::MetadataAvailability;

impl Default for ffi::PanelEventDto {
    fn default() -> Self {
        Self::LoadFailed
    }
}

pub fn object_graph_report(facts: &ffi::GraphFactsDto) -> ffi::GraphReportDto {
    let report = graph_report(&GraphFacts {
        label: &facts.label,
        whole_schema: facts.whole_schema,
        has_selected_table: facts.has_selected_table,
        availability: match facts.availability {
            ffi::GraphAvailabilityDto::Available => MetadataAvailability::Available,
            ffi::GraphAvailabilityDto::Unsupported => MetadataAvailability::Unsupported,
            _ => MetadataAvailability::Unavailable,
        },
        reason: &facts.reason,
        warnings: &facts.warnings,
        tables: facts.tables as usize,
        foreign_keys: facts.foreign_keys as usize,
    });
    ffi::GraphReportDto {
        drawn: report.drawn,
        event: match report.event {
            PanelEvent::LoadedRows => ffi::PanelEventDto::LoadedRows,
            PanelEvent::LoadedNone => ffi::PanelEventDto::LoadedNone,
            PanelEvent::LoadedPartial => ffi::PanelEventDto::LoadedPartial,
            PanelEvent::LoadUnsupported => ffi::PanelEventDto::LoadUnsupported,
            _ => ffi::PanelEventDto::LoadFailed,
        },
        message: report.message,
    }
}
