#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "design_system/toast_region/toast_region.h"
#include "screens/screen_catalog.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemModel>
#include <QListWidget>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>
#include <QtTest>

namespace choscordb::test {
namespace {
constexpr auto customersSql = "-- Our newest customers\n"
                              "SELECT id, name, email, plan, created_at, total_spent\n"
                              "FROM customers\n"
                              "WHERE plan <> 'Free'\n"
                              "ORDER BY created_at DESC, id;";

QString firstError(std::initializer_list<QString> errors) {
    for (const auto& error : errors)
        if (!error.isEmpty())
            return error;
    return {};
}

QString openTableData(ScreenStage& stage) {
    if (auto error = stage.openTable(5); !error.isEmpty())
        return error;
    auto* grid = stage.explorer()->findChild<QTableView*>("objectDataResults");
    if (!waitUntil([grid] { return grid->model() && grid->model()->rowCount() == 3; }))
        return "The table rows did not load";
    return {};
}

QString stageTableChange(ScreenStage& stage) {
    if (auto error = openTableData(stage); !error.isEmpty())
        return error;
    auto* grid = stage.explorer()->findChild<QTableView*>("objectDataResults");
    if (!waitUntil([grid] {
            return grid->model()->flags(grid->model()->index(0, 2)).testFlag(Qt::ItemIsEditable);
        }))
        return "The table rows cannot be edited";
    if (!grid->model()->setData(grid->model()->index(0, 2), "paid"))
        return "The change was not accepted";
    return {};
}

QString openFailedConnection(ScreenStage& stage) {
    SavedProfile profile;
    profile.id = "unreachable";
    profile.name = "Unreachable";
    profile.driver = "postgres";
    profile.host = "127.0.0.1";
    profile.port = 1;
    profile.user = "ada";
    stage.workspace().adapter()->saveProfile(profile, 703);
    auto* profiles = stage.window().findChild<ConnectionTree*>("savedConnections");
    if (!waitUntil([profiles] { return profiles->count() == 3; }))
        return "The saved connection did not appear";
    for (int row = 0; row < profiles->count(); ++row)
        if (profiles->connectionItem(row)->text(0).contains("Unreachable"))
            QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                              profiles->visualItemRect(profiles->connectionItem(row)).center());
    auto* toast = stage.window().findChild<ToastRegion*>();
    return waitUntil([toast] { return toast->text().contains("Unreachable"); })
               ? QString()
               : QString("The failure did not appear");
}

QString showSidebar(ScreenStage& stage, const QString& command) {
    return stage.trigger(command);
}
}

const QList<Screen>& mainScreens() {
    static const QList<Screen> screens{
        {"start",
         [](ScreenStage& stage) {
             stage.editor()->setModified(false);
             return stage.trigger("closeWorkspaceTab");
         }},
        {"sql-results", [](ScreenStage& stage) { return stage.runSql(customersSql); }},
        {"sql-error",
         [](ScreenStage& stage) { return stage.runSql("SELECT missing_column FROM customers"); }},
        {"connection-failed", openFailedConnection},
        {"sql-find",
         [](ScreenStage& stage) {
             return firstError({stage.runSql(customersSql), stage.trigger("command_replace")});
         }},
        {"sql-explain",
         [](ScreenStage& stage) {
             if (auto error = stage.runSql(customersSql); !error.isEmpty())
                 return error;
             if (auto error = stage.trigger("explainStatement"); !error.isEmpty())
                 return error;
             return stage.adoptDialog();
         }},
        {"table-data", openTableData},
        {"table-data-changes", stageTableChange},
        {"table-columns", [](ScreenStage& stage) { return stage.openTable(0); }},
        {"table-indexes", [](ScreenStage& stage) { return stage.openTable(1); }},
        {"table-keys", [](ScreenStage& stage) { return stage.openTable(2); }},
        {"table-ddl", [](ScreenStage& stage) { return stage.openTable(3); }},
        {"table-diagram", [](ScreenStage& stage) { return stage.openTable(4); }},
        {"sidebar-saved", [](ScreenStage& stage) { return showSidebar(stage, "showSaved"); }},
        {"sidebar-history",
         [](ScreenStage& stage) {
             if (auto error = showSidebar(stage, "showHistory"); !error.isEmpty())
                 return error;
             auto* items = stage.window().findChild<QListWidget*>("sidebarHistoryItems");
             return waitUntil([items] { return items->count() > 0; })
                        ? QString()
                        : QString("The query history did not load");
         }},
    };
    return screens;
}

QList<Screen> firstDialogScreens() {
    return dialogScreens().first(dialogScreens().size() / 2);
}
QList<Screen> lastDialogScreens() {
    return dialogScreens().sliced(dialogScreens().size() / 2);
}
QList<Screen> allScreens() {
    return mainScreens() + dialogScreens();
}
}
