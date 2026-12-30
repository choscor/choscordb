#include "widgets/table_checklist/table_checklist.h"

namespace choscordb {
TableChecklist::TableChecklist(const QList<TableExportObject>& tables,
                               const QString& accessibleName, QWidget* parent)
    : QListWidget(parent), tables_(tables) {
    setAccessibleName(accessibleName);
    for (const auto& table : tables_) {
        auto* item = new QListWidgetItem(table.qualifiedName, this);
        item->setFlags(Qt::ItemIsEnabled | Qt::ItemIsUserCheckable);
        item->setCheckState(Qt::Checked);
    }
}
QList<TableExportObject> TableChecklist::checked() const {
    QList<TableExportObject> result;
    for (int row = 0; row < count(); ++row)
        if (item(row)->checkState() == Qt::Checked)
            result.push_back(tables_[row]);
    return result;
}
}
