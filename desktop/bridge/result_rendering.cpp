#include "bridge/result_rendering.h"
#include "bridge/cell_transport.h"
#include "bridge/rust_text.h"
#include <QObject>
#include <cstdint>

namespace choscordb {
std::size_t resultViewBytes() {
    static const auto bytes = static_cast<std::size_t>(result_view_byte_budget());
    return bytes;
}
namespace {
rust::String transportString(const QString& value, bool& validUnicode) {
    validUnicode &= value.isValidUtf16();
    return bridge_detail::toRust(value);
}

using bridge_detail::fromRust;

ColumnDto transportColumn(const ResultColumn& value, bool& validUnicode) {
    ColumnDto result;
    result.name = transportString(value.name, validUnicode);
    result.database_type = transportString(value.databaseType, validUnicode);
    result.has_precision = value.precision.has_value();
    result.precision = value.precision.value_or(0);
    result.has_scale = value.scale.has_value();
    result.scale = value.scale.value_or(0);
    result.timezone = transportString(value.timezone, validUnicode);
    result.nullability = std::int8_t(value.nullable ? (*value.nullable ? 1 : 0) : -1);
    return result;
}

CellDto transportCell(const Cell& value, bool& validUnicode) {
    return bridge_detail::cellDto(value, false, &validUnicode);
}

rust::Vec<ColumnDto> transportColumns(const std::vector<ResultColumn>& columns,
                                      bool& validUnicode) {
    rust::Vec<ColumnDto> result;
    for (const auto& column : columns)
        result.push_back(transportColumn(column, validUnicode));
    return result;
}

JsonViewRowDto transportRow(const ResultRow& row, const std::vector<bool>& touched, bool inserted,
                            bool& validUnicode) {
    JsonViewRowDto result;
    result.inserted = inserted;
    for (const auto& cell : row)
        result.cells.push_back(transportCell(cell, validUnicode));
    for (bool touchedCell : touched)
        result.touched.push_back(touchedCell ? 1 : 0);
    return result;
}

rust::Vec<JsonViewRowDto> transportRows(const std::vector<ResultRow>& rows,
                                        const std::vector<std::vector<bool>>& touched,
                                        const std::vector<bool>& inserted, bool& validUnicode) {
    rust::Vec<JsonViewRowDto> result;
    for (size_t row = 0; row < rows.size(); ++row)
        result.push_back(transportRow(rows[row], touched[row], inserted[row], validUnicode));
    return result;
}

rust::Vec<JsonResolvedCellDto> transportResolved(const ResolvedCells& resolved,
                                                 bool& validUnicode) {
    rust::Vec<JsonResolvedCellDto> result;
    for (const auto& [position, value] : resolved) {
        JsonResolvedCellDto entry;
        entry.row = static_cast<uint32_t>(position.first);
        entry.column = static_cast<uint32_t>(position.second);
        entry.value = transportCell(value, validUnicode);
        result.push_back(std::move(entry));
    }
    return result;
}
}

JsonViewEvaluation renderJsonView(const JsonViewSnapshot& snapshot) {
    JsonViewEvaluation evaluation;
    if (snapshot.rows.empty() || snapshot.touched.size() != snapshot.rows.size() ||
        snapshot.inserted.size() != snapshot.rows.size()) {
        evaluation.error = QObject::tr("This result is no longer available.");
        return evaluation;
    }
    bool validUnicode = true;
    JsonViewResultDto result;
    const auto budget = snapshot.byteBudget;
    if (snapshot.scope == JsonViewScope::Cell) {
        const auto column = static_cast<size_t>(snapshot.column);
        if (column >= snapshot.columns.size() || column >= snapshot.rows[0].size()) {
            evaluation.state = JsonViewState::Unavailable;
            return evaluation;
        }
        auto columnDto = transportColumn(snapshot.columns[column], validUnicode);
        auto original = transportCell(snapshot.rows[0][column], validUnicode);
        rust::Vec<CellDto> loaded;
        if (const auto found = snapshot.resolved.find({0, snapshot.column});
            found != snapshot.resolved.end())
            loaded.push_back(transportCell(found->second, validUnicode));
        result = render_json_cell_policy(std::move(columnDto), std::move(original),
                                         std::move(loaded), budget, validUnicode);
    } else {
        auto columns = transportColumns(snapshot.columns, validUnicode);
        auto rows = transportRows(snapshot.rows, snapshot.touched, snapshot.inserted, validUnicode);
        auto resolved = transportResolved(snapshot.resolved, validUnicode);
        result = snapshot.scope == JsonViewScope::Row
                     ? render_json_row_policy(std::move(columns), std::move(rows[0]),
                                              std::move(resolved), budget, validUnicode)
                     : render_json_page_policy(std::move(columns), std::move(rows),
                                               std::move(resolved), budget, validUnicode);
    }
    evaluation.state = static_cast<JsonViewState>(result.state);
    evaluation.json = fromRust(result.json);
    evaluation.error = fromRust(result.error);
    return evaluation;
}

CopyEvaluation renderCopy(const CopySnapshot& snapshot) {
    CopyRequestDto request;
    request.byte_budget = snapshot.byteBudget;
    request.valid_unicode = true;
    request.format = bridge_detail::toRust(snapshot.format);
    request.driver = bridge_detail::toRust(snapshot.driver);
    for (const auto& column : snapshot.columns)
        request.columns.push_back(bridge_detail::toRust(column));
    for (const auto& source : snapshot.sourceTables)
        request.source_tables.push_back(bridge_detail::toRust(source));
    for (const auto& row : snapshot.rows) {
        CopyRowDto rowDto;
        for (const auto& selected : row) {
            CopyCellDto cellDto;
            cellDto.selected = selected.has_value();
            if (selected) {
                cellDto.original =
                    bridge_detail::cellDto(selected->original, false, &request.valid_unicode);
                cellDto.has_resolved = selected->resolved.has_value();
                if (selected->resolved)
                    cellDto.resolved =
                        bridge_detail::cellDto(*selected->resolved, false, &request.valid_unicode);
                cellDto.inserted_omitted = selected->insertedOmitted;
            }
            rowDto.cells.push_back(std::move(cellDto));
        }
        request.rows.push_back(std::move(rowDto));
    }
    for (const auto& resolution : snapshot.resolutions) {
        CopyResolutionDto resolutionDto;
        resolutionDto.has_original = resolution.original.has_value();
        if (resolution.original)
            resolutionDto.original =
                bridge_detail::cellDto(*resolution.original, false, &request.valid_unicode);
        resolutionDto.resolved =
            bridge_detail::cellDto(resolution.resolved, false, &request.valid_unicode);
        request.resolutions.push_back(std::move(resolutionDto));
    }
    const auto result = render_copy_policy(std::move(request));
    return {.text = bridge_detail::fromRust(result.text),
            .error = bridge_detail::fromRust(result.error)};
}
}
