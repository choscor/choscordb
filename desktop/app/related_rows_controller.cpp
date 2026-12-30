#include "app/related_rows_controller.h"
#include "bridge/engine_adapter.h"
#include "models/result_table_model.h"
#include "widgets/row_panel/related_rows_view.h"

namespace choscordb {
RelatedRowsController::RelatedRowsController(EngineAdapter* adapter, ResultTableModel* model,
                                             RelatedRowsView* view, QObject* parent)
    : QObject(parent), adapter_(adapter), model_(model), view_(view) {
    connect(
        adapter_, &EngineAdapter::objectGraphReady, this,
        [this](quint64 connection, const QString& object, quint64 token, const ObjectGraph& graph) {
            if (connection == connection_ && object == object_)
                apply(state_.reply(token, true), graph);
        });
    connect(adapter_, &EngineAdapter::objectGraphFailed, this,
            [this](quint64 connection, const QString& object, quint64 token, const QString& error) {
                if (connection == connection_ && object == object_)
                    apply(state_.reply(token, false), {}, error);
            });
}
void RelatedRowsController::showRow(quint64 connection, quint64 result,
                                    const QModelIndex& current) {
    current_ = current;
    connection_ = connection;
    object_ = current.isValid() ? model_->sourceObject(current.column()) : QString();
    apply(state_.choose(connection, object_, result));
}
void RelatedRowsController::hide() {
    current_ = QPersistentModelIndex();
    object_.clear();
    apply(state_.choose(connection_, {}, 0));
}
void RelatedRowsController::apply(RelatedRowsState::Effect effect, const ObjectGraph& graph,
                                  const QString& error) {
    using Effect = RelatedRowsState::Effect;
    switch (effect) {
    case Effect::Request:
        view_->showTables({}, PanelState::Loading, {});
        adapter_->loadObjectGraph(connection_, object_, state_.token());
        break;
    case Effect::ShowTables:
        view_->showTables(graph.related, graph.relatedState, graph.relatedDetail);
        showRows();
        break;
    case Effect::ShowRow:
        showRows();
        break;
    case Effect::ShowFailure:
        view_->showTables({}, PanelState::Failed, error);
        break;
    case Effect::Hide:
        view_->hide();
        break;
    case Effect::None:
        break;
    }
}
void RelatedRowsController::showRows() {
    QStringList keys;
    for (const auto& table : view_->tables())
        keys += table.targetColumns;
    view_->showRows(EngineAdapter::relatedRows(view_->tables(),
                                               model_->sourceRow(current_.row(), object_, keys)));
}
}
