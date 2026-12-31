#include "bridge/cell_transport.h"
#include "bridge/engine_adapter_p.h"

namespace choscordb::engine_adapter_detail {
ObjectGraph objectGraph(const ObjectGraphDto& dto) {
    ObjectGraph graph;
    graph.availability =
        dto.availability == GraphAvailabilityDto::Unsupported   ? MetadataAvailability::Unsupported
        : dto.availability == GraphAvailabilityDto::Unavailable ? MetadataAvailability::Unavailable
                                                                : MetadataAvailability::Available;
    graph.reason = fromRust(dto.reason);
    for (const auto& warning : dto.warnings)
        graph.warnings.append(fromRust(warning));
    for (const auto& source : dto.tables) {
        ObjectGraphTable table;
        table.id = fromRust(source.id);
        table.qualifiedName = fromRust(source.qualified_name);
        table.column = int(source.column);
        table.row = int(source.row);
        table.group = int(source.group);
        for (const auto& column : source.columns)
            table.columns.append({fromRust(column.name), fromRust(column.database_type),
                                  column.primary_key, column.foreign_key});
        graph.tables.append(table);
    }
    for (const auto& source : dto.edges) {
        ObjectGraphEdge edge;
        edge.id = fromRust(source.id);
        edge.sourceId = fromRust(source.source_id);
        edge.targetId = fromRust(source.target_id);
        for (const auto& column : source.source_columns)
            edge.sourceColumns.append(fromRust(column));
        for (const auto& column : source.target_columns)
            edge.targetColumns.append(fromRust(column));
        graph.edges.append(edge);
    }
    for (const auto& source : dto.related) {
        graph.related.append(RelatedTable{
            fromRust(source.object), fromRust(source.qualified_name), fromRust(source.name),
            fromRustStrings(source.source_columns), fromRustStrings(source.target_columns)});
    }
    graph.relatedState = static_cast<PanelState>(dto.related_state);
    graph.relatedDetail = fromRust(dto.related_detail);
    return graph;
}
}

namespace choscordb {
QList<RelatedRows> EngineAdapter::relatedRows(const QList<RelatedTable>& tables,
                                              const SourceRow& row) {
    using engine_adapter_detail::fromRust;
    using engine_adapter_detail::toRust;
    using engine_adapter_detail::toRustStrings;
    rust::Vec<RelatedTableDto> tableDtos;
    for (const auto& table : tables) {
        RelatedTableDto dto;
        dto.object = toRust(table.object);
        dto.qualified_name = toRust(table.qualifiedName);
        dto.name = toRust(table.name);
        dto.source_columns = toRustStrings(table.sourceColumns);
        dto.target_columns = toRustStrings(table.targetColumns);
        tableDtos.push_back(std::move(dto));
    }
    rust::Vec<CellDto> cells;
    for (const auto& cell : row.cells)
        cells.push_back(bridge_detail::cellDto(cell, false));
    QList<RelatedRows> result;
    for (const auto& rows : related_rows_policy(std::move(tableDtos), row.stored,
                                                toRustStrings(row.columns), std::move(cells)))
        result.append(
            RelatedRows{fromRust(rows.filter), fromRust(rows.summary), fromRust(rows.gap)});
    return result;
}
void EngineAdapter::loadObjectGraph(quint64 connection, const QString& object,
                                    quint64 requestToken) {
    const auto token = d_->nextInspectionToken++;
    d_->graphs.insert(token, {connection, requestToken, object});
    const auto bytes = object.toUtf8();
    auto reply = object_graph_request(*d_->engine, connection,
                                      engine_adapter_detail::utf8View(bytes), token);
    if (!reply.accepted) {
        d_->graphs.remove(token);
        emit objectGraphFailed(connection, object, requestToken,
                               engine_adapter_detail::fromRust(reply.error));
    }
}
}

namespace choscordb {
ObjectGraphReport EngineAdapter::objectGraphReport(const ObjectGraph& graph, const QString& label,
                                                   const QString& selectedTable) {
    using bridge_detail::fromRust;
    using bridge_detail::toRust;
    GraphFactsDto facts;
    facts.label = toRust(label);
    facts.whole_schema = selectedTable.isEmpty();
    facts.has_selected_table =
        std::any_of(graph.tables.begin(), graph.tables.end(),
                    [&](const ObjectGraphTable& table) { return table.id == selectedTable; });
    facts.availability = graph.availability == MetadataAvailability::Unsupported
                             ? GraphAvailabilityDto::Unsupported
                         : graph.availability == MetadataAvailability::Unavailable
                             ? GraphAvailabilityDto::Unavailable
                             : GraphAvailabilityDto::Available;
    facts.reason = toRust(graph.reason);
    for (const auto& warning : graph.warnings)
        facts.warnings.push_back(toRust(warning));
    facts.tables = static_cast<quint64>(graph.tables.size());
    facts.foreign_keys = static_cast<quint64>(graph.edges.size());
    const auto report = object_graph_report(facts);
    return {report.drawn, static_cast<PanelEvent>(report.event), fromRust(report.message)};
}
}
