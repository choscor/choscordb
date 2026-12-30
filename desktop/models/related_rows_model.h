#pragma once

#include "bridge/engine_adapter.h"
#include <QAbstractTableModel>

namespace choscordb {
class RelatedRowsModel final : public QAbstractTableModel {
    Q_OBJECT
  public:
    explicit RelatedRowsModel(QObject* parent = nullptr) : QAbstractTableModel(parent) {}
    void setTables(const QList<RelatedTable>& tables);
    void setRows(const QList<RelatedRows>& rows);
    [[nodiscard]] const QList<RelatedTable>& tables() const { return tables_; }
    [[nodiscard]] QString filter(const QModelIndex& index) const;
    int rowCount(const QModelIndex& parent = {}) const override;
    int columnCount(const QModelIndex& parent = {}) const override;
    QVariant data(const QModelIndex& index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation,
                        int role = Qt::DisplayRole) const override;
    Qt::ItemFlags flags(const QModelIndex& index) const override;

  private:
    QList<RelatedTable> tables_;
    QList<RelatedRows> rows_;
};
}
