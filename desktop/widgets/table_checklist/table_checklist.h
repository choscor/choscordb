#pragma once
#include "bridge/table_transfer.h"
#include <QListWidget>

namespace choscordb {
class TableChecklist final : public QListWidget {
    Q_OBJECT
  public:
    TableChecklist(const QList<TableExportObject>& tables, const QString& accessibleName,
                   QWidget* parent = nullptr);
    [[nodiscard]] QList<TableExportObject> checked() const;

  private:
    QList<TableExportObject> tables_;
};
}
