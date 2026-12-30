#pragma once

#include "bridge/text_filter.h"
#include <QAbstractTableModel>
#include <QPersistentModelIndex>
#include <QPointer>
#include <vector>

namespace choscordb {
class RowFieldModel final : public QAbstractTableModel {
    Q_OBJECT
  public:
    explicit RowFieldModel(QObject* parent = nullptr) : QAbstractTableModel(parent) {}
    void setSource(QAbstractItemModel* source);
    void setRow(const QModelIndex& index);
    [[nodiscard]] int sourceRow() const { return row_.isValid() ? row_.row() : -1; }
    [[nodiscard]] QString rowTitle() const;
    void setFilter(const QString& text);
    [[nodiscard]] QModelIndex sourceIndex(const QModelIndex& field) const;
    [[nodiscard]] QModelIndex fieldIndex(int sourceColumn) const;
    int rowCount(const QModelIndex& parent = {}) const override;
    int columnCount(const QModelIndex& parent = {}) const override;
    QVariant data(const QModelIndex& index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation,
                        int role = Qt::DisplayRole) const override;
    Qt::ItemFlags flags(const QModelIndex& index) const override;
    bool setData(const QModelIndex& index, const QVariant& value, int role = Qt::EditRole) override;

  signals:
    void rowLost();

  private:
    void rebuildFields();
    void dropRow();
    void forwardChange(const QModelIndex& first, const QModelIndex& last, const QList<int>& roles);
    QPointer<QAbstractItemModel> source_;
    QPersistentModelIndex row_;
    TextFilter filter_;
    std::vector<int> fields_;
};
}
