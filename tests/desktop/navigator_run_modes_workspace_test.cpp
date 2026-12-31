#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "navigator_sql_workspace_test.h"
#include "toast_checks.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSignalSpy>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QToolBar>
#include <QTreeWidget>
#include <QtTest>
#include <algorithm>

void NavigatorSqlWorkspaceTest::runModesRunCurrentStatementOrWholeDocument() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* next = window.findChild<QPushButton*>("nextPage");
    auto* runButton = window.findChild<QPushButton*>("runStatementButton");
    auto* runAll = window.findChild<QAction*>("runAll");
    QVERIFY(editor && grid && next && runButton && runAll);
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(runButton->isEnabled());
    const auto cell = [grid] { return grid->model()->index(0, 0).data().toString(); };
    editor->setText("SELECT 1 AS first_value;\nSELECT 2 AS second_value;");
    editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
    runButton->click();
    QTRY_COMPARE(cell(), QString("1"));
    QTRY_VERIFY(runButton->isEnabled());
    QVERIFY(!next->isEnabled());
    editor->SendScintilla(QsciScintilla::SCI_GOTOPOS,
                          static_cast<unsigned long>(editor->text().size() - 3));
    window.findChild<QAction*>("runStatement")->trigger();
    QTRY_COMPARE(cell(), QString("2"));
    QTRY_VERIFY(runButton->isEnabled());
    QVERIFY(!next->isEnabled());
    editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
    runAll->trigger();
    auto* statementTabs = window.findChild<QTabBar*>("sqlStatementResultTabs");
    QVERIFY(statementTabs);
    QTRY_COMPARE(statementTabs->count(), 2);
    QTRY_COMPARE(cell(), QString("2"));
    QTRY_VERIFY(runButton->isEnabled());
    editor->setSelection(0, 0, 0, 23);
    runAll->trigger();
    QTRY_COMPARE(cell(), QString("1"));
    QTRY_VERIFY(runButton->isEnabled());
    QVERIFY(!next->isEnabled());
    editor->setText("-- only a comment");
    editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
    runAll->trigger();
    QTRY_VERIFY(toastMessage(&window).contains("No executable statement in the document."));
}

void NavigatorSqlWorkspaceTest::runAllShowsOneResultTabPerStatement() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* runAll = window.findChild<QAction*>("runAll");
    auto* stop = window.findChild<QAction*>("stopOnFirstError");
    auto* tabs = window.findChild<QTabBar*>("sqlStatementResultTabs");
    auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
    QVERIFY(editor && grid && runAll && stop && tabs && messages);
    QVERIFY(stop->isCheckable() && stop->isChecked());
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(runAll->isEnabled());
    const auto cell = [grid] { return grid->model()->index(0, 0).data().toString(); };
    const auto labels = [tabs] {
        QStringList names;
        for (int index = 0; index < tabs->count(); ++index)
            names << tabs->tabText(index);
        return names;
    };
    editor->setText("-- name: Customers\nSELECT 10 AS a;\nSELECT 20 AS b;\n"
                    "SELECT * FROM missing_table;\nSELECT 40 AS d;");
    runAll->trigger();
    QTRY_COMPARE(labels(), (QStringList{"Customers", "Query 2", "Query 3"}));
    QTRY_VERIFY(runAll->isEnabled());
    QVERIFY(messages->toPlainText().contains("Run all stopped at the failed statement."));
    QVERIFY(tabs->isVisible());
    QCOMPARE(tabs->currentIndex(), 2);
    tabs->setCurrentIndex(0);
    QTRY_COMPARE(cell(), QString("10"));
    QCOMPARE(grid->model()->headerData(0, Qt::Horizontal).toString(), QString("a"));
    tabs->setCurrentIndex(1);
    QTRY_COMPARE(cell(), QString("20"));
    QTRY_VERIFY(stop->isEnabled());
    stop->trigger();
    QTRY_VERIFY(!workspace->queryPreferences().stopOnFirstError);
    runAll->trigger();
    QTRY_COMPARE(labels(), (QStringList{"Customers", "Query 2", "Query 3", "Query 4"}));
    QTRY_VERIFY(runAll->isEnabled());
    QTRY_COMPARE(cell(), QString("40"));
    tabs->setCurrentIndex(0);
    QTRY_COMPARE(cell(), QString("10"));
    struct PinProbe : QObject {
        bool eventFilter(QObject* object, QEvent* event) override {
            if (event->type() == QEvent::Show && object->objectName() == "statementResultMenu")
                if (auto* pin = object->findChild<QAction*>("pinStatementResult"))
                    QTimer::singleShot(0, pin, [pin] {
                        pin->trigger();
                        qobject_cast<QMenu*>(pin->parent())->close();
                    });
            return false;
        }
    } probe;
    qApp->installEventFilter(&probe);
    const auto point = tabs->tabRect(0).center();
    emit tabs->customContextMenuRequested(point);
    qApp->removeEventFilter(&probe);
    QTRY_COMPARE(tabs->tabText(0), QString("Customers · Pinned"));
    editor->setText("SELECT 7 AS g;\nSELECT 8 AS h;");
    runAll->trigger();
    QTRY_COMPARE(labels(), (QStringList{"Customers · Pinned", "Query 1", "Query 2"}));
    QTRY_VERIFY(runAll->isEnabled());
    QTRY_COMPARE(cell(), QString("8"));
    tabs->setCurrentIndex(0);
    QTRY_COMPARE(cell(), QString("10"));
    editor->setText("SELECT 9 AS i;");
    window.findChild<QAction*>("runStatement")->trigger();
    QTRY_COMPARE(labels(), (QStringList{"Customers · Pinned", "Query 1"}));
    QTRY_COMPARE(cell(), QString("9"));
    stop->trigger();
    QTRY_VERIFY(workspace->queryPreferences().stopOnFirstError);
}

namespace {
struct RunAllDocument {
    choscordb::MainWindow window;
    choscordb::QueryWorkspace* workspace = nullptr;
    choscordb::SqlEditor* editor = nullptr;
    QTableView* grid = nullptr;
    QTabBar* tabs = nullptr;
    QAction* run = nullptr;
    QAction* runAll = nullptr;
    bool open() {
        window.show();
        if (!QTest::qWaitFor([this] { return mainWindowReady(window); }))
            return false;
        window.findChild<QAction*>("newQuery")->trigger();
        workspace = window.findChild<choscordb::QueryWorkspace*>();
        editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        grid = window.findChild<QTableView*>("queryResults");
        tabs = window.findChild<QTabBar*>("sqlStatementResultTabs");
        run = window.findChild<QAction*>("runStatement");
        runAll = window.findChild<QAction*>("runAll");
        if (!workspace || !editor || !grid || !tabs || !run || !runAll)
            return false;
        workspace->connectSqlite(":memory:");
        return QTest::qWaitFor([this] { return run->isEnabled(); });
    }
    QString cell() const { return grid->model()->index(0, 0).data().toString(); }
};
QString insertScript(int statements) {
    QStringList script{"CREATE TABLE entries(id INTEGER);"};
    for (int id = 1; id <= statements; ++id)
        script << QString("INSERT INTO entries VALUES(%1);").arg(id);
    return script.join('\n');
}
}

void NavigatorSqlWorkspaceTest::runAllContinuesAfterAResultWithMorePages() {
    RunAllDocument document;
    QVERIFY(document.open());
    document.editor->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n "
                             "WHERE x < 2300) SELECT x FROM n;\n"
                             "CREATE TABLE entries(id INTEGER);\n"
                             "INSERT INTO entries VALUES(41);\n"
                             "SELECT id FROM entries;");
    document.runAll->trigger();
    QTRY_COMPARE(document.tabs->count(), 4);
    QTRY_COMPARE(document.cell(), QString("41"));
}

void NavigatorSqlWorkspaceTest::runAllKeepsRunBlockedUntilTheLastStatementEnds() {
    RunAllDocument document;
    QVERIFY(document.open());
    document.editor->setText(insertScript(5));
    int early = 0;
    connect(document.run, &QAction::enabledChanged, this, [&](bool enabled) {
        if (enabled && document.tabs->count() < 6)
            ++early;
    });
    document.runAll->trigger();
    QTRY_COMPARE(document.tabs->count(), 6);
    QTRY_VERIFY(document.run->isEnabled());
    QCOMPARE(early, 0);
}

void NavigatorSqlWorkspaceTest::runAllRunsEachStatementWhileTheUserPressesRun() {
    RunAllDocument document;
    QVERIFY(document.open());
    document.editor->setText(insertScript(5));
    const auto press = connect(document.run, &QAction::enabledChanged, this, [&](bool enabled) {
        if (enabled && document.tabs->count() < 6)
            document.run->trigger();
    });
    document.runAll->trigger();
    QTRY_VERIFY(document.run->isEnabled());
    disconnect(press);
    document.editor->setText("SELECT count(*) FROM entries;");
    document.run->trigger();
    QTRY_COMPARE(document.cell(), QString("5"));
}

void NavigatorSqlWorkspaceTest::stopEndsRunAllAndSaysHowManyStatementsDidNotRun() {
    RunAllDocument document;
    QVERIFY(document.open());
    auto* stop = document.window.findChild<QAction*>("command_cancel_query");
    auto* messages = document.window.findChild<QPlainTextEdit*>("queryMessages");
    QVERIFY(stop && messages);
    document.editor->setText("CREATE TABLE entries(id INTEGER);\n"
                             "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) "
                             "SELECT x FROM n;\n"
                             "INSERT INTO entries VALUES(1);\n"
                             "INSERT INTO entries VALUES(2);");
    document.runAll->trigger();
    QTRY_COMPARE(document.cell(), QString("1"));
    QVERIFY(!document.run->isEnabled());
    QTRY_VERIFY(stop->isEnabled());
    stop->trigger();
    QTRY_VERIFY(document.run->isEnabled());
    QVERIFY(messages->toPlainText().contains("Run all stopped. 2 statements did not run."));
    document.editor->setText("SELECT count(*) FROM entries;");
    document.run->trigger();
    QTRY_COMPARE(document.cell(), QString("0"));
}

void NavigatorSqlWorkspaceTest::runAllSurvivesTheEndOfAnotherConnection() {
    RunAllDocument document;
    QVERIFY(document.open());
    QSignalSpy connected(document.workspace, &choscordb::QueryWorkspace::connectionReady);
    document.workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    const auto other = connected.first().first().toULongLong();
    document.editor->setText(insertScript(5));
    document.runAll->trigger();
    choscordb::BridgeEvent ended;
    ended.kind = "disconnected";
    ended.id = other;
    emit document.window.findChild<choscordb::EngineAdapter*>()->eventReady(ended);
    QTRY_COMPARE(document.tabs->count(), 6);
}

void NavigatorSqlWorkspaceTest::statusLineShowsTheTargetOfEachDocument() {
    QTemporaryDir directory;
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* source = window.findChild<QLabel*>("executionSummary");
    auto* first = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(first && source);
    QTRY_VERIFY(source->toolTip().contains("Disconnected. Connect and run a query"));
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    const auto alpha = directory.filePath("alpha.sqlite");
    const auto beta = directory.filePath("beta.sqlite");
    workspace->connectSqlite(alpha);
    QTRY_COMPARE(connected.count(), 1);
    workspace->connectSqlite(beta);
    QTRY_COMPARE(connected.count(), 2);
    const auto alphaId = connected.at(0).at(0).toULongLong();
    const auto betaId = connected.at(1).at(0).toULongLong();
    QCOMPARE(first->connectionTarget(), std::optional<quint64>(alphaId));
    QTRY_VERIFY(source->toolTip().contains(alpha));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* second = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(second && second != first);
    QCOMPARE(second->connectionTarget(), std::optional<quint64>(alphaId));
    QVERIFY(workspace->changeDocumentConnection(second, betaId));
    QTRY_VERIFY(source->toolTip().contains(beta));
    QVERIFY(source->property("fullSource").toString().contains(beta));
    tabs->setCurrentWidget(first);
    QTRY_VERIFY(source->toolTip().contains(alpha));
    QVERIFY(!source->toolTip().contains(beta));
    tabs->setCurrentWidget(second);
    QTRY_VERIFY(source->toolTip().contains(beta));
}

void NavigatorSqlWorkspaceTest::changeConnectionMenuRebindsOnlyIdleSqlTabs() {
    QTemporaryDir directory;
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    const auto openMenu = [&window, tabs]() -> QMenu* {
        if (auto* old = window.findChild<QMenu*>("editorTabContextMenu"))
            old->close();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        auto* bar = tabs->tabBar();
        const auto point = bar->tabRect(tabs->currentIndex()).center();
        QContextMenuEvent event(QContextMenuEvent::Mouse, point, bar->mapToGlobal(point));
        QApplication::sendEvent(bar, &event);
        return window.findChild<QMenu*>("changeConnectionMenu");
    };
    auto* change = openMenu();
    QVERIFY(change);
    QVERIFY(!change->menuAction()->isEnabled());
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    const auto alpha = directory.filePath("alpha.sqlite");
    const auto beta = directory.filePath("beta.sqlite");
    workspace->connectSqlite(alpha);
    QTRY_COMPARE(connected.count(), 1);
    workspace->connectSqlite(beta);
    QTRY_COMPARE(connected.count(), 2);
    const auto alphaId = connected.at(0).at(0).toULongLong();
    const auto betaId = connected.at(1).at(0).toULongLong();
    QCOMPARE(editor->connectionTarget(), std::optional<quint64>(alphaId));
    change = openMenu();
    QVERIFY(change && change->menuAction()->isEnabled());
    auto actions = change->actions();
    QCOMPARE(actions.size(), 2);
    QCOMPARE(actions.at(0)->text(), alpha);
    QCOMPARE(actions.at(1)->text(), beta);
    QVERIFY(actions.at(0)->isChecked());
    QVERIFY(!actions.at(1)->isChecked());
    actions.at(1)->trigger();
    QCOMPARE(editor->connectionTarget(), std::optional<quint64>(betaId));
    QCOMPARE(editor->targetLabel(), beta);
    auto* run = window.findChild<QAction*>("runStatement");
    auto* cancel = window.findChild<QPushButton*>("cancelQueryButton");
    QTRY_VERIFY(run->isEnabled());
    editor->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                    "x<100000000) SELECT sum(x) FROM n");
    editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
    run->trigger();
    QTRY_VERIFY(cancel->isEnabled());
    QTRY_VERIFY(cancel->isVisible());
    change = openMenu();
    QVERIFY(change);
    QVERIFY(change->actions().at(1)->isChecked());
    change->actions().at(0)->trigger();
    QCOMPARE(editor->connectionTarget(), std::optional<quint64>(betaId));
    QVERIFY(toastMessage(&window).contains(
        "Finish or cancel the active query before changing its connection."));
    cancel->click();
    QTRY_VERIFY(run->isEnabled());
    emit window.objectContextSelected(alphaId, R"(["main","sqlite_schema"])", "sqlite_schema",
                                      "table");
    QVERIFY(qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget()));
    QVERIFY(!openMenu());
}

void NavigatorSqlWorkspaceTest::explainShowsThePlanWithoutRunningTheStatement() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* runButton = window.findChild<QPushButton*>("runStatementButton");
    auto* explain = window.findChild<QAction*>("explainStatement");
    QVERIFY(editor && grid && runButton && explain);
    QVERIFY(!window.findChild<QWidget*>("explainStatementButton"));
    QCOMPARE(explain->shortcut(), QKeySequence("Ctrl+Alt+E"));
    QVERIFY(window.findChild<QPushButton*>("runModeButton")->menu()->actions().contains(explain));
    QVERIFY(!explain->isEnabled());
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(runButton->isEnabled() && explain->isEnabled());
    editor->setText("CREATE TABLE t (a INTEGER); CREATE INDEX t_a ON t (a);");
    window.findChild<QAction*>("runAll")->trigger();
    QTRY_VERIFY(runButton->isEnabled());
    editor->setText("INSERT INTO t VALUES (1);");
    runButton->click();
    QTRY_VERIFY(runButton->isEnabled());
    editor->setText("SELECT 1;\nDELETE FROM t WHERE a = 1;");
    editor->SendScintilla(QsciScintilla::SCI_GOTOPOS,
                          static_cast<unsigned long>(editor->text().size() - 2));
    explain->trigger();
    auto* sheet = window.findChild<QDialog*>("queryPlanSheet");
    QVERIFY(sheet);
    QTRY_VERIFY(sheet->isVisible());
    auto* tree = sheet->findChild<QTreeWidget*>("queryPlanTree");
    auto* status = sheet->findChild<QLabel*>("queryPlanStatus");
    QTRY_COMPARE(tree->topLevelItemCount(), 1);
    QVERIFY2(tree->topLevelItem(0)->text(0).startsWith("SEARCH t USING INDEX t_a"),
             qPrintable(tree->topLevelItem(0)->text(0)));
    QVERIFY(tree->columnWidth(0) >=
            tree->fontMetrics().horizontalAdvance(tree->topLevelItem(0)->text(0)));
    QVERIFY(tree->isColumnHidden(2));
    QCOMPARE(status->text(), QString("1 step. The statement did not run. Timings need a statement "
                                     "that only reads data, because measuring runs it."));
    QVERIFY(!sheet->findChild<QPushButton*>("queryPlanMeasure")->isVisible());
    QVERIFY(!sheet->findChild<QPushButton*>("queryPlanStop")->isVisible());
    sheet->findChild<QPushButton*>("queryPlanClose")->click();
    QTRY_VERIFY(!sheet->isVisible());
    editor->setText("SELECT count(*) FROM t;");
    runButton->click();
    QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("1"));
    editor->setText("SELECT * FROM missing;");
    explain->trigger();
    QTRY_VERIFY(sheet->isVisible());
    QTRY_VERIFY2(status->text().contains("no such table"), qPrintable(status->text()));
    QCOMPARE(tree->topLevelItemCount(), 0);
}

void NavigatorSqlWorkspaceTest::runAndMeasureTimesEachStepAndCanStop() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* runButton = window.findChild<QPushButton*>("runStatementButton");
    auto* explain = window.findChild<QAction*>("explainStatement");
    window.findChild<choscordb::QueryWorkspace*>()->connectSqlite(":memory:");
    QTRY_VERIFY(runButton->isEnabled() && explain->isEnabled());
    const auto numbers = [](const QString& last) {
        return QString("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < "
                       "%1) SELECT count(*) FROM n;")
            .arg(last);
    };
    editor->setText(numbers("2000"));
    explain->trigger();
    auto* sheet = window.findChild<QDialog*>("queryPlanSheet");
    QVERIFY(sheet);
    auto* tree = sheet->findChild<QTreeWidget*>("queryPlanTree");
    auto* status = sheet->findChild<QLabel*>("queryPlanStatus");
    auto* measure = sheet->findChild<QPushButton*>("queryPlanMeasure");
    auto* stop = sheet->findChild<QPushButton*>("queryPlanStop");
    auto* close = sheet->findChild<QPushButton*>("queryPlanClose");
    QVERIFY(tree && status && measure && stop && close);
    QTRY_VERIFY(measure->isVisible());
    QVERIFY(status->text().endsWith("The statement did not run."));
    QVERIFY(tree->isColumnHidden(2) && tree->isColumnHidden(3));

    measure->click();
    QTRY_VERIFY2(status->text().contains(" Ran in "), qPrintable(status->text()));
    QVERIFY(!tree->isColumnHidden(2) && !tree->isColumnHidden(3));
    const auto* other = tree->topLevelItem(tree->topLevelItemCount() - 1);
    QCOMPARE(other->text(0), QString("Expressions and other work"));
    QVERIFY(!other->text(2).isEmpty());
    const auto scans = tree->findItems("SCAN n", Qt::MatchStartsWith | Qt::MatchRecursive);
    QVERIFY(!scans.isEmpty());
    QVERIFY(std::any_of(scans.begin(), scans.end(),
                        [](const QTreeWidgetItem* scan) { return scan->text(3) == "2000"; }));
    QVERIFY(measure->isVisible() && !stop->isVisible());
    close->click();
    QTRY_VERIFY(!sheet->isVisible());

    editor->setText(numbers("100000000000"));
    explain->trigger();
    QTRY_VERIFY(measure->isVisible());
    measure->click();
    QVERIFY(stop->isVisible() && !measure->isVisible());
    stop->click();
    QTRY_VERIFY2(measure->isVisible(), qPrintable(status->text()));
    QVERIFY2(!status->text().contains(" Ran in "), qPrintable(status->text()));
    QVERIFY(tree->isColumnHidden(2));
    close->click();
    QTRY_VERIFY(!sheet->isVisible());

    editor->setText("SELECT abs(-9223372036854775807 - 1);");
    explain->trigger();
    QTRY_VERIFY(measure->isVisible());
    measure->click();
    QTRY_VERIFY2(status->text().contains("integer overflow"), qPrintable(status->text()));
    QVERIFY(measure->isVisible() && !stop->isVisible());
}

void NavigatorSqlWorkspaceTest::runSqlFileReportsEachFailedStatement() {
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    const auto path = dir.filePath("load.sql");
    {
        QFile file(path);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("CREATE TABLE t (a INTEGER UNIQUE);\nINSERT INTO t VALUES (1);\n"
                   "INSERT INTO t VALUES (1);\nINSERT INTO t VALUES (2);\n");
    }
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* runButton = window.findChild<QPushButton*>("runStatementButton");
    auto* action = window.findChild<QAction*>("runSqlFile");
    QVERIFY(editor && runButton && action);
    QCOMPARE(action->shortcut(), QKeySequence("Ctrl+Alt+O"));
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(runButton->isEnabled());
    auto* safety = window.findChild<QMenu*>("safetyLevelMenu");
    const auto setSafety = [safety](const char* code) {
        for (auto* level : safety->actions())
            if (level->data() == code)
                level->trigger();
    };
    setSafety("silent");
    action->trigger();
    auto* dialog = window.findChild<QDialog*>("sqlFileDialog");
    QVERIFY(dialog);
    QTRY_VERIFY(dialog->isVisible());
    auto* start = dialog->findChild<QPushButton*>("sqlFileStart");
    auto* mode = dialog->findChild<QComboBox*>("sqlFileMode");
    auto* errors = dialog->findChild<QPlainTextEdit*>("sqlFileErrors");
    auto* status =
        dialog->findChild<QWidget*>("sqlFileStatusLine")->findChild<QLabel*>("statusMessage");
    QVERIFY(start && mode && errors && status);
    start->click();
    const auto labels = dialog->findChildren<QLabel*>();
    QVERIFY(std::ranges::any_of(labels, [](const QLabel* label) {
        return label->isVisible() && label->text().contains("Choose a SQL file to run.");
    }));
    QVERIFY(!window.findChild<choscordb::ConfirmationDialog*>());
    dialog->findChild<QLineEdit*>("sqlFilePath")->setText(path);
    mode->setCurrentIndex(mode->findData("continue"));
    start->click();
    QTRY_VERIFY2(status->text().contains("Ran 3 statements. 1 statement failed."),
                 qPrintable(status->text()));
    QVERIFY(errors->isVisible());
    QVERIFY2(errors->toPlainText().startsWith("Line 3: "), qPrintable(errors->toPlainText()));
    QCOMPARE(start->text(), QString("Retry"));
    dialog->findChild<QPushButton*>("sqlFileCancel")->click();
    QTRY_VERIFY(!dialog->isVisible());
    editor->setText("SELECT count(*) FROM t;");
    runButton->click();
    auto* grid = window.findChild<QTableView*>("queryResults");
    QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("2"));
}
