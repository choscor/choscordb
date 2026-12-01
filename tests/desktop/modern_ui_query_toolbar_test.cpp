#include "app/main_window.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/button_group/button_group.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/metrics/metrics.h"
#include "main_window_ready.h"
#include "modern_ui_test.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QComboBox>
#include <QLabel>
#include <QMenu>
#include <QPushButton>
#include <QTabWidget>
#include <QTest>
#include <QToolBar>
#include <QtTest>
#include <algorithm>

namespace {
QStringList visibleToolbarControls(QToolBar* toolbar) {
    QStringList names;
    for (auto* action : toolbar->actions()) {
        auto* widget = toolbar->widgetForAction(action);
        if (!widget || !widget->isVisible())
            continue;
        if (!qobject_cast<choscordb::design::ButtonGroup*>(widget)) {
            names.append(widget->objectName());
            continue;
        }
        for (auto* child : widget->findChildren<QWidget*>(Qt::FindDirectChildrenOnly))
            if (child->isVisible())
                names.append(child->objectName());
    }
    return names;
}

void runQuery(choscordb::MainWindow& window, const QString& sql, QAction* action) {
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    QTRY_VERIFY(action->isEnabled());
    editor->setText(sql);
    action->trigger();
    QTRY_VERIFY(action->isEnabled());
}
}

void ModernUiTest::queryToolbarShowsOnlyQueryControlsAtOneHeight() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* toolbar = window.findChild<QToolBar*>("queryToolbar");
    QVERIFY(toolbar);
    const QStringList idle{"runStatementButton", "runModeButton", "rowLimit", "queryOptionsButton"};
    QTRY_COMPARE(visibleToolbarControls(toolbar), idle);
    for (const char* removed : {"saveSqlButton", "safetyLevel", "switchDatabaseButton",
                                "explainStatementButton", "toolbarQuerySettings"})
        QVERIFY2(!window.findChild<QWidget*>(removed), removed);
    for (const char* moved :
         {"queryResultAddRow", "queryResultDeleteRows", "queryResultRestoreRows",
          "queryResultSetNull", "queryResultDiscardEdits", "queryResultApplyEdits", "exportResult"})
        QVERIFY2(!toolbar->isAncestorOf(window.findChild<QWidget*>(moved)), moved);
    auto* run = window.findChild<choscordb::design::Button*>("runStatementButton");
    QCOMPARE(run->variant(), choscordb::design::ButtonVariant::Default);
    auto* options = window.findChild<choscordb::design::Button*>("queryOptionsButton");
    QCOMPARE(options->variant(), choscordb::design::ButtonVariant::Outline);
    QCOMPARE(options->accessibleName(), QString("Query options"));
    window.findChild<choscordb::QueryWorkspace*>()->connectSqlite(":memory:");
    auto* runAction = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(runAction->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    editor->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                    "x<100000000) SELECT sum(x) FROM n");
    runAction->trigger();
    QStringList running = idle;
    running.insert(2, "cancelQueryButton");
    QTRY_COMPARE(visibleToolbarControls(toolbar), running);
    const int height = choscordb::design::dimension(choscordb::design::Dimension::ControlSmall);
    for (const auto& name : running)
        QCOMPARE(toolbar->findChild<QWidget*>(name)->height(), height);
    auto* limit = window.findChild<QComboBox*>("rowLimit");
    QCOMPARE(limit->width(), limit->sizeHint().width());
    window.findChild<QPushButton*>("cancelQueryButton")->click();
    QTRY_COMPARE(visibleToolbarControls(toolbar), idle);
}

void ModernUiTest::queryOptionsMenuReachesTheMovedActions() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* menu = window.findChild<QMenu*>("queryOptionsMenu");
    auto* safety = window.findChild<QMenu*>("safetyLevelMenu");
    auto* switchDatabase = window.findChild<QAction*>("command_switch_database");
    auto* preferences = window.findChild<QAction*>("querySettings");
    QVERIFY(menu && safety && switchDatabase && preferences);
    QCOMPARE(switchDatabase->shortcut(), QKeySequence(Qt::CTRL | Qt::Key_K));
    const auto actions = menu->actions();
    QCOMPARE(actions.size(), 4);
    QCOMPARE(actions.at(0), switchDatabase);
    QCOMPARE(actions.at(1), safety->menuAction());
    QVERIFY(actions.at(2)->isSeparator());
    QCOMPARE(actions.at(3), preferences);
    QVERIFY(!safety->menuAction()->isEnabled());
    window.findChild<choscordb::QueryWorkspace*>()->connectSqlite(":memory:");
    QTRY_VERIFY(safety->menuAction()->isEnabled());
    const auto levels = safety->actions();
    const auto checked = std::find_if(levels.cbegin(), levels.cend(),
                                      [](const QAction* level) { return level->isChecked(); });
    QVERIFY(checked != levels.cend());
    QString name;
    for (const auto& choice : choscordb::EngineAdapter::profileTagOptions().safetyNames)
        if (choice.code == (*checked)->data().toString())
            name = choice.label;
    QVERIFY(!name.isEmpty());
    QCOMPARE(safety->title(), QString("Safety level: %1").arg(name));
    auto* button = window.findChild<QPushButton*>("queryOptionsButton");
    button->click();
    QTRY_VERIFY(menu->isVisible());
    QCOMPARE(choscordb::design::detail::activeEmbeddedPopup(), menu);
    preferences->trigger();
    menu->close();
    QTRY_VERIFY(window.findChild<QDialog*>("preferencesDialog"));
}

void ModernUiTest::resultEditBarShowsOnlyForEditableResults() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* bar = window.findChild<QWidget*>("queryResultEditBar");
    auto* header = window.findChild<QWidget*>("sqlResultPaneHeader");
    auto* reason = window.findChild<QLabel*>("queryResultEditReason");
    QVERIFY(bar && header && reason && header->isAncestorOf(bar));
    QVERIFY(bar->isHidden());
    window.findChild<choscordb::QueryWorkspace*>()->connectSqlite(":memory:");
    runQuery(window,
             "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'a');",
             window.findChild<QAction*>("runAll"));
    auto* run = window.findChild<QAction*>("runStatement");
    runQuery(window, "SELECT id, v FROM t", run);
    QTRY_VERIFY(bar->isVisible());
    for (const char* name :
         {"queryResultAddRow", "queryResultDeleteRows", "queryResultRestoreRows",
          "queryResultSetNull", "queryResultDiscardEdits", "queryResultApplyEdits"})
        QVERIFY2(bar->isAncestorOf(window.findChild<QWidget*>(name)), name);
    QTRY_VERIFY(window.findChild<QPushButton*>("queryResultAddRow")->isEnabled());
    runQuery(window, "SELECT 1 AS one", run);
    QTRY_VERIFY(bar->isHidden());
    QTRY_VERIFY(reason->isVisible());
}
