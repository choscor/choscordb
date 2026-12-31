#include "models/result_table_model.h"
#include <utility>

namespace choscordb {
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
}
