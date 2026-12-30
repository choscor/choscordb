#include "models/result_table_model.h"
#include <algorithm>

namespace choscordb {
std::optional<ResultCellMetadata> ResultTableModel::linkedColumn(const QModelIndex& index) const {
    if (!index.isValid() || index.model() != this || !linkable(index.row(), index.column()))
        return std::nullopt;
    return cellMetadata_[index.column()];
}

QString ResultTableModel::sourceObject(int column) const {
    if (column >= 0 && column < int(cellMetadata_.size()) &&
        !cellMetadata_[std::size_t(column)].sourceObject.isEmpty())
        return cellMetadata_[std::size_t(column)].sourceObject;
    const auto known = std::ranges::find_if(
        cellMetadata_, [](const auto& item) { return !item.sourceObject.isEmpty(); });
    return known == cellMetadata_.end() ? QString() : known->sourceObject;
}
SourceRow ResultTableModel::sourceRow(int row, const QString& object,
                                      const QStringList& columns) const {
    SourceRow source;
    if (row < 0 || row >= rowCount())
        return source;
    source.stored = !inserted_[std::size_t(row)];
    const auto& cells = source.stored ? originalRow(std::size_t(row)) : rows_[std::size_t(row)];
    for (std::size_t column = 0; column < cellMetadata_.size(); ++column) {
        const auto& item = cellMetadata_[column];
        if (item.sourceObject != object || !columns.contains(item.sourceColumn))
            continue;
        source.columns.append(item.sourceColumn);
        source.cells.push_back(cells[column]);
    }
    return source;
}
}
