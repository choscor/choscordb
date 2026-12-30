#pragma once
#include "bridge/data_search.h"
#include <QAbstractTableModel>
#include <QStringList>

namespace choscordb {
class DataSearchModel final : public QAbstractTableModel {
    Q_OBJECT
  public:
    struct Row {
        QStringList cells;
        QString sql;
    };
    explicit DataSearchModel(QStringList headers, QObject* parent = nullptr);
    int rowCount(const QModelIndex& parent = {}) const override;
    int columnCount(const QModelIndex& parent = {}) const override;
    QVariant data(const QModelIndex& index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation, int role) const override;
    void clear();
    void append(const QList<Row>& rows);
    QString sql(int row) const;

  private:
    QStringList headers_;
    QList<Row> rows_;
};
}
