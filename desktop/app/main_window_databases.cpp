#include "app/connection_tone.h"
#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "bridge/quick_search.h"
#include "bridge/request_token.h"
#include "bridge/text_filter.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "design_system/tabs/tabs_style.h"
#include "widgets/database_action_dialog/database_action_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QTabWidget>

namespace choscordb {

void MainWindow::syncDocumentTabTones() {
    auto& bar = static_cast<design::DocumentTabBar&>(*editors_->tabBar());
    for (int index = 0; index < editors_->count(); ++index) {
        auto* page = editors_->widget(index);
        std::optional<quint64> target;
        if (const auto* editor = qobject_cast<SqlEditor*>(page))
            target = editor->connectionTarget();
        else if (const auto* object = qobject_cast<ObjectExplorer*>(page))
            target = object->connection();
        const auto tone =
            target ? connectionTone(workspace_->connectionToneCode(*target)) : std::nullopt;
        bar.setTabTag(index, tone, tone ? workspace_->connectionTagLabel(*target) : QString());
    }
}

void MainWindow::requestDatabases(bool forActions) {
    if (!databasePicker_) {
        databasePicker_ = new design::QuickSearchDialog(this, maxQuickSearchCharacters());
        databasePicker_->setObjectName("databasePicker");
        databasePicker_->setPurpose(tr("Switch database"), tr("Search databases…"));
        connect(databasePicker_, &design::QuickSearchDialog::queryChanged, this,
                [this] { showDatabasePicker(databaseChoices_); });
        connect(databasePicker_, &design::QuickSearchDialog::activated, this,
                &MainWindow::openDatabase);
        connect(workspace_->adapter(), &EngineAdapter::databasesReady, this,
                [this](quint64 connection, quint64 token, const DatabaseList& list) {
                    if (token != databaseListToken_ || connection != databaseListConnection_)
                        return;
                    databaseListToken_ = 0;
                    databaseChoices_ = list;
                    if (databaseListForActions_) {
                        openDatabaseActions(list);
                        return;
                    }
                    showDatabasePicker(list);
                    databasePicker_->openSearch();
                });
        connect(workspace_->adapter(), &EngineAdapter::databasesFailed, this,
                [this](quint64 connection, quint64 token, const QString& error) {
                    if (token != databaseListToken_ || connection != databaseListConnection_)
                        return;
                    databaseListToken_ = 0;
                    reportFailure(tr("Could not list the databases"), error,
                                  RecoveryHint::CheckConnection);
                });
    }
    const auto connection = forActions ? currentConnection() : tabConnection();
    if (!connection || !workspace_->connectionSource(*connection)) {
        reportNotice(tr("Connect this tab to a saved connection or a SQLite file before you "
                        "switch or manage databases."));
        return;
    }
    if (forActions) {
        const auto reason =
            EngineAdapter::databaseActionsUnavailable(workspace_->driverForConnection(*connection));
        if (!reason.isEmpty()) {
            reportNotice(reason);
            return;
        }
    }
    databaseListForActions_ = forActions;
    databaseListConnection_ = *connection;
    databaseListToken_ = nextRequestToken();
    if (!workspace_->adapter()->listDatabases(*connection, databaseListToken_))
        databaseListToken_ = 0;
}

void MainWindow::openDatabaseActions(const DatabaseList& list) {
    auto* dialog = new DatabaseActionDialog(
        workspace_->adapter(), databaseListConnection_,
        workspace_->driverForConnection(databaseListConnection_), list, this);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->open();
}

void MainWindow::showDatabasePicker(const DatabaseList& list) {
    const TextFilter filter(databasePicker_->query().trimmed());
    QList<design::QuickSearchResult> rows;
    for (const auto& choice : list.choices)
        if (filter.matches(choice.label))
            rows.append({tr("Database"), choice.label,
                         choice.code == list.current ? tr("Current") : QString{}, choice.code,
                         design::Icon::Database});
    databasePicker_->setResults(rows);
    using Kind = design::PanelStateKind;
    if (!rows.isEmpty())
        databasePicker_->setSearchState(Kind::Hidden, {}, false);
    else if (list.choices.isEmpty())
        databasePicker_->setSearchState(Kind::Empty, tr("No databases."), false);
    else
        databasePicker_->setSearchState(Kind::NoMatch, tr("No matching databases."), false);
}

void MainWindow::openDatabase(const QString& target) {
    databasePicker_->close();
    const auto source = workspace_->connectionSource(databaseListConnection_);
    if (!source) {
        reportFailure(tr("Could not switch the database"), tr("The connection closed."),
                      RecoveryHint::ReconnectManually);
        return;
    }
    if (target == databaseChoices_.current)
        return;
    const auto switched = EngineAdapter::profileWithDatabase(*source, target);
    if (!switched.valid) {
        reportFailure(tr("Could not switch the database"), switched.error, RecoveryHint::Retry);
        return;
    }
    workspace_->switchDatabase(databaseListConnection_, switched.profile);
}

}
