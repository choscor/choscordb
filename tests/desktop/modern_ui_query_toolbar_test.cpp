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
#include <QTableView>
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
    const QStringList idle{"runStatementButton", "runModeButton", "queryConnectionButton",
                           "queryOptionsButton"};
    QTRY_COMPARE(visibleToolbarControls(toolbar), idle);
    for (const char* removed : {"saveSqlButton", "safetyLevel", "switchDatabaseButton",
                                "explainStatementButton", "toolbarQuerySettings"})
        QVERIFY2(!window.findChild<QWidget*>(removed), removed);
    for (const char* moved :
         {"queryResultAddRow", "queryResultDiscardEdits", "queryResultApplyEdits", "exportResult"})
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
    const int runWidth = run->parentWidget()->width();
    const QStringList running{"cancelQueryButton", "queryConnectionButton", "queryOptionsButton"};
    QTRY_COMPARE(visibleToolbarControls(toolbar), running);
    const int height = choscordb::design::dimension(choscordb::design::Dimension::ControlSmall);
    for (const auto& name : running)
        QCOMPARE(toolbar->findChild<QWidget*>(name)->height(), height);
    auto* stop = window.findChild<QPushButton*>("cancelQueryButton");
    QCOMPARE(stop->text(), QString("Stop"));
    QCOMPARE(stop->width(), runWidth);
    stop->click();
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
    auto* rowLimit = window.findChild<QMenu*>("rowLimitMenu");
    QCOMPARE(actions.size(), 6);
    QCOMPARE(actions.at(0), rowLimit->menuAction());
    QVERIFY(actions.at(1)->isSeparator());
    QCOMPARE(actions.at(2), switchDatabase);
    QCOMPARE(actions.at(3), safety->menuAction());
    QVERIFY(actions.at(4)->isSeparator());
    QCOMPARE(actions.at(5), preferences);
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
    QVERIFY(bar && header && reason &&
            window.findChild<QWidget*>("sqlResultFooter")->isAncestorOf(bar));
    QVERIFY(bar->isHidden());
    window.findChild<choscordb::QueryWorkspace*>()->connectSqlite(":memory:");
    runQuery(window,
             "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'a');",
             window.findChild<QAction*>("runAll"));
    auto* run = window.findChild<QAction*>("runStatement");
    runQuery(window, "SELECT id, v FROM t", run);
    auto* addRow = window.findChild<QPushButton*>("queryResultAddRow");
    QVERIFY(header->isAncestorOf(addRow));
    QTRY_VERIFY(addRow->isVisible() && addRow->isEnabled());
    QVERIFY(bar->isHidden());
    auto* model = window.findChild<QTableView*>("queryResults")->model();
    auto* outcome = window.findChild<QLabel*>("executionStateCompact");
    auto* summary = window.findChild<QLabel*>("queryResultEditSummary");
    QVERIFY(outcome->isVisible());
    QVERIFY(model->setData(model->index(0, 1), QString("b")));
    QTRY_VERIFY(bar->isVisible());
    QCOMPARE(summary->text(), QString("1 change · 1 edited"));
    QTRY_VERIFY(!outcome->isVisible());
    addRow->click();
    QCOMPARE(summary->text(), QString("2 changes · 1 edited, 1 added"));
    auto* undo = window.findChild<QPushButton*>("queryResultUndoEdit");
    undo->click();
    undo->click();
    QCOMPARE(summary->text(), QString("No unsaved changes"));
    QVERIFY(bar->isVisible());
    QVERIFY(!window.findChild<QPushButton*>("queryResultApplyEdits")->isEnabled());
    runQuery(window, "SELECT 1 AS one", run);
    QTRY_VERIFY(bar->isHidden());
    QTRY_VERIFY(reason->isVisible());
    QCOMPARE(reason->text(), QString("Read-only"));
    QVERIFY(!addRow->isVisible());
}

void ModernUiTest::runControlsStayInToolbarAtBothWidths() {
    choscordb::MainWindow window;
    window.findChild<QAction*>("showSql")->trigger();
    window.show();
    auto* toolbar = window.findChild<QToolBar*>("queryToolbar");
    QVERIFY(toolbar);
    QVERIFY(!window.findChild<QComboBox*>("connectionSelector"));
    QVERIFY(!window.findChild<QComboBox*>("transactionMode"));
    QVERIFY(!window.findChild<QPushButton*>("toolbarCommit"));
    QVERIFY(!window.findChild<QPushButton*>("toolbarRollback"));
    QVERIFY(!window.findChild<QWidget*>("sidebarQueryActions"));
    auto* runCurrent = window.findChild<QAction*>("runStatement");
    auto* runAll = window.findChild<QAction*>("runAll");
    auto* runButton = toolbar->findChild<QPushButton*>("runStatementButton");
    auto* modeButton = toolbar->findChild<QPushButton*>("runModeButton");
    QVERIFY(runCurrent && runAll && runButton && modeButton);
    QCOMPARE(runCurrent->shortcut(), QKeySequence("Ctrl+Return"));
    QCOMPARE(runAll->shortcut(), QKeySequence("Ctrl+Shift+Return"));
    QCOMPARE(runButton->text(), QString("Run"));
    QCOMPARE(runCurrent->text(), QString("Run"));
    QCOMPARE(runButton->accessibleName(), runCurrent->text());
    QCOMPARE(runAll->text(), QString("Run all"));
    QVERIFY(!runButton->icon().isNull());
    QCOMPARE(modeButton->accessibleName(), QString("Run options"));
    QVERIFY(modeButton->menu());
    auto* explain = window.findChild<QAction*>("explainStatement");
    QCOMPARE(explain->shortcut(), QKeySequence("Ctrl+Alt+E"));
    const auto runOptions = modeButton->menu()->actions();
    QCOMPARE(runOptions.size(), 5);
    QCOMPARE(runOptions.mid(0, 3), (QList<QAction*>{runCurrent, runAll, explain}));
    QVERIFY(runOptions.at(3)->isSeparator());
    QCOMPARE(runOptions.at(4), window.findChild<QAction*>("stopOnFirstError"));
    QVERIFY(!runButton->isEnabled() && !modeButton->isEnabled());
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(runCurrent->isEnabled());
    QVERIFY(runAll->isEnabled() && runButton->isEnabled() && modeButton->isEnabled());
    for (const int width : {960, 1280}) {
        window.resize(width, 640);
        for (auto* button :
             {runButton, modeButton, toolbar->findChild<QPushButton*>("queryOptionsButton")}) {
            QTRY_VERIFY(button->isVisible());
            QVERIFY(!button->icon().isNull());
            QVERIFY(!button->accessibleName().isEmpty());
            QVERIFY(
                window.rect().contains(QRect(button->mapTo(&window, QPoint()), button->size())));
        }
    }
    toolbar->findChild<QPushButton*>("queryOptionsButton")->click();
    auto* options = window.findChild<QMenu*>("queryOptionsMenu");
    QTRY_VERIFY(options->isVisible());
    window.findChild<QAction*>("querySettings")->trigger();
    options->close();
    QTRY_VERIFY(window.findChild<QDialog*>("preferencesDialog"));
}
