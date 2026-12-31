#pragma once
#include "bridge/engine_adapter.h"
#include <QAbstractTableModel>
#include <QHash>
namespace choscordb {
class HistoryModel final : public QAbstractTableModel {
    Q_OBJECT
  public:
    static constexpr int StatusRole = Qt::UserRole + 1;
    explicit HistoryModel(QObject* parent = nullptr);
    int rowCount(const QModelIndex& parent = {}) const override;
    int columnCount(const QModelIndex& parent = {}) const override;
    QVariant data(const QModelIndex& index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation, int role) const override;
    void setEntries(QList<SavedHistoryEntry> entries);
    void setProfileNames(QHash<QString, QString> names);
    const SavedHistoryEntry* entry(int row) const;
    static QString connectionLabel(const SavedHistoryEntry& entry,
                                   const QHash<QString, QString>& profileNames);

  private:
    QString displayText(const SavedHistoryEntry& value, int column) const;
    QList<SavedHistoryEntry> entries_;
    QHash<QString, QString> profileNames_;
    QHash<QString, QString> statusLabels_;
};
}
