#include "models/row_field_model.h"
#include "models/result_table_model.h"
#include <algorithm>

namespace choscordb {
void RowFieldModel::setSource(QAbstractItemModel* source) {
    beginResetModel();
    if (source_)
        disconnect(source_, nullptr, this, nullptr);
    source_ = source;
    row_ = QPersistentModelIndex();
    rebuildFields();
    endResetModel();
    if (!source_)
        return;
    connect(source_, &QAbstractItemModel::dataChanged, this, &RowFieldModel::forwardChange);
    connect(source_, &QAbstractItemModel::headerDataChanged, this,
            [this](Qt::Orientation orientation) {
                if (orientation == Qt::Horizontal && rowCount() > 0)
                    emit headerDataChanged(Qt::Vertical, 0, rowCount() - 1);
            });
    connect(source_, &QAbstractItemModel::modelAboutToBeReset, this, &RowFieldModel::dropRow);
    connect(source_, &QAbstractItemModel::modelReset, this, [this] {
        beginResetModel();
        rebuildFields();
        endResetModel();
    });
    connect(source_, &QAbstractItemModel::rowsAboutToBeRemoved, this,
            [this](const QModelIndex&, int first, int last) {
                if (sourceRow() >= first && sourceRow() <= last)
                    dropRow();
            });
    connect(source_, &QObject::destroyed, this, [this] {
        beginResetModel();
        source_.clear();
        fields_.clear();
        endResetModel();
    });
}
void RowFieldModel::dropRow() {
    if (!row_.isValid())
        return;
    beginResetModel();
    row_ = QPersistentModelIndex();
    endResetModel();
    emit rowLost();
}
void RowFieldModel::setRow(const QModelIndex& index) {
    const QModelIndex next =
        source_ && index.model() == source_ ? index.siblingAtColumn(0) : QModelIndex();
    if (row_ == next)
        return;
    if (!row_.isValid() || !next.isValid()) {
        beginResetModel();
        row_ = next;
        endResetModel();
        return;
    }
    row_ = next;
    if (rowCount() > 0)
        emit dataChanged(this->index(0, 0), this->index(rowCount() - 1, 0));
}
QString RowFieldModel::rowTitle() const {
    return row_.isValid()
               ? tr("Row %1").arg(source_->headerData(row_.row(), Qt::Vertical).toString())
               : tr("Row");
}
void RowFieldModel::setFilter(const QString& text) {
    beginResetModel();
    filter_ = TextFilter(text);
    rebuildFields();
    endResetModel();
}
void RowFieldModel::rebuildFields() {
    fields_.clear();
    const int columns = source_ ? source_->columnCount() : 0;
    for (int column = 0; column < columns; ++column)
        if (filter_.blank() ||
            filter_.matches(
                source_->headerData(column, Qt::Horizontal, ResultTableModel::HeaderNameRole)
                    .toString()))
            fields_.push_back(column);
}
void RowFieldModel::forwardChange(const QModelIndex& first, const QModelIndex& last,
                                  const QList<int>& roles) {
    const int row = sourceRow();
    if (row < first.row() || row > last.row())
        return;
    const auto from = std::ranges::lower_bound(fields_, first.column());
    const auto to = std::ranges::upper_bound(fields_, last.column());
    if (from < to)
        emit dataChanged(index(int(from - fields_.begin()), 0),
                         index(int(to - fields_.begin()) - 1, 0), roles);
}
QModelIndex RowFieldModel::sourceIndex(const QModelIndex& field) const {
    return field.isValid() && field.model() == this && row_.isValid()
               ? row_.sibling(row_.row(), fields_[std::size_t(field.row())])
               : QModelIndex();
}
QModelIndex RowFieldModel::fieldIndex(int sourceColumn) const {
    const auto found = std::ranges::lower_bound(fields_, sourceColumn);
    return row_.isValid() && found != fields_.end() && *found == sourceColumn
               ? index(int(found - fields_.begin()), 0)
               : QModelIndex();
}
int RowFieldModel::rowCount(const QModelIndex& parent) const {
    return parent.isValid() || !row_.isValid() ? 0 : int(fields_.size());
}
int RowFieldModel::columnCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : 1;
}
QVariant RowFieldModel::data(const QModelIndex& index, int role) const {
    if (role == Qt::TextAlignmentRole)
        return int(Qt::AlignLeft | Qt::AlignVCenter);
    return sourceIndex(index).data(role);
}
QVariant RowFieldModel::headerData(int section, Qt::Orientation orientation, int role) const {
    if (orientation != Qt::Vertical || !source_ || section < 0 || section >= rowCount() ||
        role == ResultTableModel::HeaderSortRole)
        return {};
    return source_->headerData(fields_[std::size_t(section)], Qt::Horizontal, role);
}
Qt::ItemFlags RowFieldModel::flags(const QModelIndex& index) const {
    return sourceIndex(index).flags();
}
bool RowFieldModel::setData(const QModelIndex& index, const QVariant& value, int role) {
    const auto target = sourceIndex(index);
    return target.isValid() && source_->setData(target, value, role);
}
}
