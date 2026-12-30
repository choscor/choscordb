#pragma once

#include "bridge/engine_adapter.h"
#include "bridge/related_rows_state.h"
#include <QObject>
#include <QPersistentModelIndex>

namespace choscordb {

class RelatedRowsView;
class ResultTableModel;

class RelatedRowsController final : public QObject {
  public:
    RelatedRowsController(EngineAdapter* adapter, ResultTableModel* model, RelatedRowsView* view,
                          QObject* parent);
    void showRow(quint64 connection, quint64 result, const QModelIndex& current);
    void hide();

  private:
    void apply(RelatedRowsState::Effect effect, const ObjectGraph& graph = {},
               const QString& error = {});
    void showRows();
    EngineAdapter* adapter_;
    ResultTableModel* model_;
    RelatedRowsView* view_;
    RelatedRowsState state_;
    QPersistentModelIndex current_;
    quint64 connection_ = 0;
    QString object_;
};
}
