#include "models/related_rows_model.h"
#include "design_system/table/table_style.h"
#include "models/result_table_model.h"

namespace choscordb {
void RelatedRowsModel::setTables(const QList<RelatedTable>& tables) {
    beginResetModel();
    tables_ = tables;
    rows_.clear();
    endResetModel();
}
void RelatedRowsModel::setRows(const QList<RelatedRows>& rows) {
    rows_ = rows;
    if (!tables_.isEmpty())
        emit dataChanged(index(0, 0), index(rowCount() - 1, 0));
}
QString RelatedRowsModel::filter(const QModelIndex& index) const {
    return index.isValid() ? rows_.value(index.row()).filter : QString();
}
int RelatedRowsModel::rowCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : int(tables_.size());
}
int RelatedRowsModel::columnCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : 1;
}
QVariant RelatedRowsModel::data(const QModelIndex& index, int role) const {
    if (!index.isValid())
        return {};
    const auto rows = rows_.value(index.row());
    const auto& name = tables_[index.row()].name;
    switch (role) {
    case Qt::DisplayRole:
        return rows.filter.isEmpty() ? rows.gap : rows.summary;
    case Qt::AccessibleTextRole:
        return name + QStringLiteral(": ") + (rows.filter.isEmpty() ? rows.gap : rows.summary);
    case Qt::FontRole:
        return rows.filter.isEmpty() ? QVariant(design::nullValueFont()) : QVariant();
    case design::ForeignKeyLinkRole:
        return !rows.filter.isEmpty();
    case design::ForeignKeyLinkLabelRole:
        return rows.filter.isEmpty() ? QString() : tr("Open the related rows in %1").arg(name);
    default:
        return {};
    }
}
QVariant RelatedRowsModel::headerData(int section, Qt::Orientation orientation, int role) const {
    if (orientation != Qt::Vertical || section < 0 || section >= rowCount())
        return {};
    return role == Qt::DisplayRole || role == ResultTableModel::HeaderNameRole
               ? QVariant(tables_[section].name)
               : QVariant();
}
Qt::ItemFlags RelatedRowsModel::flags(const QModelIndex& index) const {
    const Qt::ItemFlags shown = Qt::ItemIsEnabled | Qt::ItemNeverHasChildren;
    return filter(index).isEmpty() ? shown : shown | Qt::ItemIsSelectable;
}
}
