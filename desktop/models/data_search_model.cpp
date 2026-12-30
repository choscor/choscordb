#include "models/data_search_model.h"
#include <utility>

namespace choscordb {
DataSearchModel::DataSearchModel(QStringList headers, QObject* parent)
    : QAbstractTableModel(parent), headers_(std::move(headers)) {}
int DataSearchModel::rowCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : int(rows_.size());
}
int DataSearchModel::columnCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : int(headers_.size());
}
QVariant DataSearchModel::data(const QModelIndex& index, int role) const {
    if (!index.isValid() || (role != Qt::DisplayRole && role != Qt::ToolTipRole))
        return {};
    return rows_[index.row()].cells.value(index.column());
}
QVariant DataSearchModel::headerData(int section, Qt::Orientation orientation, int role) const {
    if (role != Qt::DisplayRole)
        return {};
    return orientation == Qt::Horizontal ? QVariant(headers_.value(section))
                                         : QVariant(section + 1);
}
void DataSearchModel::clear() {
    beginResetModel();
    rows_.clear();
    endResetModel();
}
void DataSearchModel::append(const QList<Row>& rows) {
    if (rows.isEmpty())
        return;
    beginInsertRows({}, int(rows_.size()), int(rows_.size() + rows.size()) - 1);
    rows_.append(rows);
    endInsertRows();
}
QString DataSearchModel::sql(int row) const {
    return row >= 0 && row < rows_.size() ? rows_[row].sql : QString{};
}
}
