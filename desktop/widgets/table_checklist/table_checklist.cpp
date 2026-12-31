#include "widgets/table_checklist/table_checklist.h"
#include "bridge/engine_adapter.h"
#include "design_system/metrics/metrics.h"
#include <algorithm>

namespace choscordb {
TableChecklist::TableChecklist(const QList<TableExportObject>& tables,
                               const QString& accessibleName, QWidget* parent)
    : QListWidget(parent), tables_(tables) {
    setAccessibleName(accessibleName);
    const auto rowHeight = design::dimension(design::Dimension::Row);
    setMinimumHeight(rowHeight * std::clamp(int(tables_.size()), 1, 3));
    setMaximumHeight(rowHeight * std::clamp(int(tables_.size()), 1, 8) + 2 * frameWidth());
    setSizeAdjustPolicy(QAbstractScrollArea::AdjustToContents);
    setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Maximum);
    for (const auto& table : tables_) {
        auto* item =
            new QListWidgetItem(EngineAdapter::objectDisplayName(table.qualifiedName), this);
        item->setFlags(Qt::ItemIsEnabled | Qt::ItemIsUserCheckable);
        item->setCheckState(Qt::Checked);
        item->setSizeHint({0, rowHeight});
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
