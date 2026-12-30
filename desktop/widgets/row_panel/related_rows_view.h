#pragma once

#include "bridge/engine_adapter.h"
#include <QWidget>

class QTableView;

namespace choscordb {
namespace design {
class Text;
}
class RelatedRowsModel;

class RelatedRowsView final : public QWidget {
    Q_OBJECT
  public:
    explicit RelatedRowsView(const QString& name, QWidget* parent = nullptr);
    void showTables(const QList<RelatedTable>& tables, PanelState state, const QString& detail);
    void showRows(const QList<RelatedRows>& rows);
    [[nodiscard]] int headerHint() const;
    void fit(int headerWidth, int listHeight);
    [[nodiscard]] const QList<RelatedTable>& tables() const;

  signals:
    void tablesChanged();
    void rowsRequested(const choscordb::RelatedTable& table, const QString& filter);

  private:
    void activate(const QModelIndex& index);
    RelatedRowsModel* model_;
    QTableView* list_;
    design::Text* status_;
};
}
