#include "bridge/cell_transport.h"
#include "bridge/rust_text.h"
#include "models/result_table_model.h"
#include <algorithm>
#include <cstdint>

namespace choscordb {
std::size_t ResultTableModel::defaultBytes() {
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

JsonViewRowDto transportRow(const ResultTableModel::Row& row, const std::vector<bool>& touched,
                            bool inserted, bool& validUnicode) {
    JsonViewRowDto result;
    result.inserted = inserted;
    for (const auto& cell : row)
        result.cells.push_back(transportCell(cell, validUnicode));
    for (bool touchedCell : touched)
        result.touched.push_back(touchedCell ? 1 : 0);
    return result;
}

rust::Vec<JsonViewRowDto> transportRows(const std::vector<ResultTableModel::Row>& rows,
                                        const std::vector<std::vector<bool>>& touched,
                                        const std::vector<bool>& inserted, bool& validUnicode) {
    rust::Vec<JsonViewRowDto> result;
    for (size_t row = 0; row < rows.size(); ++row)
        result.push_back(transportRow(rows[row], touched[row], inserted[row], validUnicode));
    return result;
}

rust::Vec<JsonResolvedCellDto> transportResolved(const ResultTableModel::ResolvedCells& resolved,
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

std::optional<ResultTableModel::JsonViewSnapshot>
ResultTableModel::jsonViewSnapshot(JsonViewScope scope, int row, int column,
                                   const ResolvedCells& resolved) const {
    if (rows_.empty() || (scope != JsonViewScope::Page && (row < 0 || row >= rowCount())) ||
        (scope == JsonViewScope::Cell && (column < 0 || column >= columnCount())))
        return std::nullopt;
    JsonViewSnapshot snapshot;
    snapshot.scope = scope;
    snapshot.columns = columns_;
    snapshot.byteBudget = byteBudget_;
    snapshot.column = column;
    if (scope == JsonViewScope::Page) {
        snapshot.rows = rows_;
        snapshot.touched.reserve(rows_.size());
        for (std::size_t index = 0; index < rows_.size(); ++index)
            snapshot.touched.push_back(touchedRow(index));
        snapshot.inserted = inserted_;
        snapshot.resolved = resolved;
    } else {
        snapshot.rows.push_back(rows_[row]);
        snapshot.touched.push_back(touchedRow(row));
        snapshot.inserted.push_back(inserted_[row]);
        for (const auto& [position, value] : resolved)
            if (position.first == row &&
                (scope != JsonViewScope::Cell || position.second == column))
                snapshot.resolved.emplace(std::pair{0, position.second}, value);
    }
    return snapshot;
}

ResultTableModel::JsonViewEvaluation ResultTableModel::evaluateJsonView(JsonViewSnapshot snapshot) {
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
}
