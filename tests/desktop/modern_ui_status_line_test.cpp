#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/status_line/status_line.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "modern_ui_test.h"
#include "screen_state_checks.h"
#include "toast_checks.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QComboBox>
#include <QLabel>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QStackedWidget>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTest>
#include <QtTest>

void ModernUiTest::executionStripKeepsVisibleAndAccessibleTerminalState() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* run = window.findChild<QAction*>("runStatement");
    auto* summary = window.findChild<QLabel*>("executionSummary");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    editor->setText("SELECT missing FROM nowhere");
    run->trigger();
    QTRY_COMPARE(summaryState(summary), choscordb::QueryState::Failed);
    QTRY_VERIFY(summary->accessibleName().contains("failed", Qt::CaseInsensitive));
    editor->setText("SELECT 1 AS value");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(summary)));
    QTRY_VERIFY(window.findChild<QLabel*>("executionDuration")->text().contains("ms"));
    QVERIFY(summary->accessibleName().contains("Completed"));
}

void ModernUiTest::saveAndConnectShowsTheConnectedStateInTheFooter() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QVERIFY(window.showScreen(choscordb::MainWindow::Screen::Sql));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* summary = window.findChild<QLabel*>("executionSummary");
    QVERIFY(workspace && summary);
    workspace->showProfiles();
    auto* dialog = window.findChild<choscordb::ProfileDialog*>();
    QVERIFY(dialog);
    auto* saveConnect = dialog->findChild<QPushButton*>("profileSaveConnect");
    QTRY_VERIFY(saveConnect->isEnabled());
    dialog->findChild<QLineEdit*>("profileName")->setText("Footer demo");
    dialog->findChild<QLineEdit*>("profilePath")->setText(storage.filePath("footer.sqlite"));
    QSignalSpy opened(dialog, &choscordb::ProfileDialog::openQueryRequested);
    saveConnect->click();
    QTRY_COMPARE(opened.count(), 1);
    QTRY_VERIFY(!dialog->isVisible());
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    QCOMPARE(editor->targetLabel(), QString("Footer demo"));
    QCOMPARE(summaryState(summary), choscordb::QueryState::Idle);
    QVERIFY2(!summary->accessibleName().contains("Disconnected"),
             qPrintable(summary->accessibleName()));
}

void ModernUiTest::resultFooterTracksOperationOutcome() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    auto* summary = window.findChild<QLabel*>("executionSummary");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* run = window.findChild<QAction*>("runStatement");
    QVERIFY(workspace && theme && footer && summary && tabs && run);
    auto* startFooter = window.findChild<QWidget*>("startFooter");
    QVERIFY(startFooter);
    auto* startLabel = startFooter->findChild<choscordb::design::Text*>();
    QVERIFY(startLabel);
    QCOMPARE(startLabel->font().pixelSize(), 13);
    QCOMPARE(startLabel->text(), QString("Choose a connection to get started"));
    QCOMPARE(startLabel->alignment(), Qt::AlignCenter);
    QCOMPARE(QString::fromLatin1(footer->metaObject()->className()),
             QString("choscordb::design::StatusLine"));
    QCOMPARE(footer->font().pixelSize(), 13);
    QCOMPARE(summary->font().pixelSize(), footer->font().pixelSize());
    for (const char* name :
         {"executionStateCompact", "executionDuration", "executionPage", "executionRows"}) {
        auto* label = footer->findChild<QLabel*>(name);
        QVERIFY(label);
        QCOMPARE(label->font().pixelSize(), footer->font().pixelSize());
    }
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);

    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    QTRY_COMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    theme->setMode(choscordb::design::ThemeMode::Dark);
    QTRY_COMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    theme->setMode(choscordb::design::ThemeMode::Light);
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    editor->setText("SELECT missing FROM nowhere");
    run->trigger();
    QTRY_COMPARE(summaryState(summary), choscordb::QueryState::Failed);
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::composite(theme->resolvedTheme().colors.dangerTint,
                                          theme->resolvedTheme().colors.base));
    QTRY_VERIFY(summary->toolTip().contains("Failed. Correct the statement and run it again."));
    QVERIFY(!summary->toolTip().contains("nowhere"));
    QVERIFY(window.findChild<QPlainTextEdit*>("queryMessages")->toPlainText().contains("nowhere"));

    window.findChild<QAction*>("newQuery")->trigger();
    auto* other = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(other && other != editor);
    other->setConnectionTarget(std::nullopt, {});
    QTRY_COMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    other->setConnectionTarget(editor->connectionTarget(), editor->targetLabel());
    QTRY_VERIFY(run->isEnabled());
    other->setText("SELECT 2");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(summary)));
    tabs->setCurrentWidget(editor);
    QTRY_COMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::composite(theme->resolvedTheme().colors.dangerTint,
                                              theme->resolvedTheme().colors.base));
    QVERIFY(window.findChild<QPlainTextEdit*>("queryMessages")->toPlainText().contains("nowhere"));
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT 1");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(summary)));
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
}

void ModernUiTest::failedConnectionAttemptShowsOneToastAndKeepsTheResultStatus() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    auto* panes = window.findChild<QTabBar*>("sqlResultPaneTabs");
    QVERIFY(messages && footer && panes);
    const auto status = footer->toolTip();
    const int pane = panes->currentIndex();
    workspace->connectSqlite(directory.filePath("missing/database.sqlite"));
    QTRY_VERIFY(toastMessage(&window).contains("Could not connect"));
    QVERIFY(toastMessage(&window).contains("Check the connection"));
    QVERIFY(!toastMessage(&window).contains("notices"));
    QVERIFY(messages->toPlainText().isEmpty());
    QCOMPARE(panes->currentIndex(), pane);
    QCOMPARE(footer->toolTip(), status);
}

void ModernUiTest::sqlDocumentSwitchKeepsFooterAndResultOwnershipTogether() {
    choscordb::MainWindow window;
    window.resize(1280, 900);
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* run = window.findChild<QAction*>("runStatement");
    window.findChild<QAction*>("newQuery")->trigger();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    auto* first = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* summary = window.findChild<QLabel*>("executionSummary");
    auto* page = window.findChild<QLabel*>("executionPage");
    auto* next = window.findChild<QPushButton*>("nextPage");
    first->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<1001) "
                   "SELECT x FROM n");
    run->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1000);
    QTRY_VERIFY(next->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* second = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(second && second != first);
    QVERIFY(!grid->isVisible());
    QVERIFY(!next->isEnabled());
    QVERIFY(!window.findChild<QPushButton*>("exportResult")->isEnabled());
    QVERIFY(page->text().isEmpty());
    tabs->setCurrentWidget(first);
    QTRY_VERIFY(grid->isVisible());
    QVERIFY(next->isEnabled());
    QCOMPARE(page->text(), QString("Page 1"));
    tabs->setCurrentWidget(second);
    second->setText("SELECT 42");
    run->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QTRY_VERIFY(queryCompleted(summaryState(summary)));
    QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("42"));
    tabs->setCurrentWidget(first);
    QVERIFY(!grid->isVisible());
    QVERIFY(page->text().isEmpty());
    QCOMPARE(
        window.findChild<QWidget*>("sqlResultFooter")->palette().color(QPalette::Window),
        choscordb::design::secondaryBanner(choscordb::design::resolvedThemeForWidget(window).colors)
            .fill);
    tabs->setCurrentWidget(second);
    QTRY_VERIFY(grid->isVisible());
    QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("42"));
    QVERIFY(summary->toolTip().contains(second->property("documentTitle").toString()));
    const auto secondTitle = second->property("documentTitle").toString();
    second->setModified(false);
    tabs->tabCloseRequested(tabs->indexOf(second));
    QTRY_COMPARE(tabs->currentWidget(), first);
    QVERIFY(!grid->isVisible());
    const auto ownerConnection = *first->connectionTarget();
    QVERIFY(workspace->adapter()->disconnectConnection(ownerConnection));
    QTRY_VERIFY(!workspace->liveConnectionLabel(ownerConnection));
    QVERIFY(!grid->isVisible());
    QVERIFY(!summary->toolTip().contains(secondTitle));
}

void ModernUiTest::completedResultFooterSeparatesAndClearsMetrics() {
    choscordb::MainWindow window;
    window.resize(1200, 700);
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* run = window.findChild<QAction*>("runStatement");
    auto* source = window.findChild<QLabel*>("executionSummary");
    auto* outcome = window.findChild<QLabel*>("executionStateCompact");
    auto* duration = window.findChild<QLabel*>("executionDuration");
    auto* page = window.findChild<QLabel*>("executionPage");
    auto* rows = window.findChild<QLabel*>("executionRows");
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    auto* previous = window.findChild<QPushButton*>("previousPage");
    QVERIFY(workspace && tabs && run && source && outcome && duration && page && rows && footer &&
            previous);
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    editor->setText("SELECT 1 AS value");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(source)));
    QTRY_COMPARE(page->text(), QString("Page 1"));
    QCOMPARE(rows->text(), QString("1 row"));
    QTRY_VERIFY(duration->text().endsWith(" ms"));
    QVERIFY(QRegularExpression(" \\d+(\\.\\d+)? (bytes|KiB|MiB) in memory")
                .match(footer->toolTip())
                .hasMatch());
    QVERIFY(duration->isVisible() && page->isVisible() && rows->isVisible());
    QVERIFY(!source->isVisible());
    QVERIFY(outcome->text().contains("Completed"));
    QVERIFY(footer->toolTip().contains(editor->property("documentTitle").toString()));
    QCoreApplication::processEvents();
    QVERIFY(outcome->geometry().right() < duration->geometry().left());
    QVERIFY(rows->geometry().right() < previous->mapTo(rows->parentWidget(), QPoint()).x());

    QTRY_VERIFY(run->isEnabled());
    editor->setText("CREATE TABLE metric_reset(value INTEGER)");
    run->trigger();
    QTRY_VERIFY(page->text().isEmpty());
    QTRY_VERIFY(queryCompleted(summaryState(source)));
    QTRY_VERIFY(!duration->text().isEmpty());
    QVERIFY(page->text().isEmpty());
    QVERIFY(rows->text().contains("rows affected"));
    QVERIFY(!footer->toolTip().contains("in memory"));

    QTRY_VERIFY(run->isEnabled());
    editor->setText("INSERT INTO metric_reset(value) VALUES (1), (2) RETURNING value");
    run->trigger();
    QTRY_COMPARE(page->text(), QString("Page 1"));
    QTRY_COMPARE(rows->text(), QString("2 rows"));
}

void ModernUiTest::narrowResultFooterPreservesOutcomeNavigationAndDetails() {
    choscordb::MainWindow window;
    window.resize(960, 640);
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* run = window.findChild<QAction*>("runStatement");
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    auto* source = window.findChild<QLabel*>("executionSummary");
    auto* outcome = window.findChild<QLabel*>("executionStateCompact");
    auto* page = window.findChild<QLabel*>("executionPage");
    auto* previous = window.findChild<QPushButton*>("previousPage");
    auto* next = window.findChild<QPushButton*>("nextPage");
    QVERIFY(workspace && tabs && run && footer && source && outcome && page && previous && next);
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    std::optional<quint64> resultQuery;
    connect(workspace->adapter(), &choscordb::EngineAdapter::eventReady, &window,
            [&](const choscordb::BridgeEvent& event) {
                if (QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size())) ==
                    "stored_page")
                    resultQuery = event.id;
            });
    const QString longTitle(160, QLatin1Char('L'));
    editor->setProperty("documentTitle", longTitle);
    editor->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<1101) "
                    "SELECT x FROM n");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(source)));
    QTRY_VERIFY(next->isEnabled());
    QCoreApplication::processEvents();
    QVERIFY(!source->isVisible());
    QVERIFY(source->toolTip().contains(longTitle));
    QVERIFY(source->toolTip().contains("Page 1"));
    QVERIFY(source->accessibleName().contains(longTitle));
    QVERIFY(source->accessibleName().contains("iB in memory"));
    QVERIFY(outcome->isVisible());
    QVERIFY(outcome->text().contains("Completed"));
    QVERIFY(footer->rect().contains(QRect(previous->mapTo(footer, QPoint()), previous->size())));
    QVERIFY(footer->rect().contains(QRect(next->mapTo(footer, QPoint()), next->size())));
    QTest::mouseClick(next, Qt::LeftButton);
    QCOMPARE(page->text(), QString{});
    QTRY_COMPARE(page->text(), QString("Page 2"));
    QVERIFY(resultQuery.has_value());
    QTRY_VERIFY(previous->isEnabled());
    workspace->adapter()->releaseQuery(*resultQuery);
    QTest::mouseClick(previous, Qt::LeftButton);
    QTRY_COMPARE(summaryState(source), choscordb::QueryState::Failed);
    QTRY_VERIFY(outcome->text().contains("Failed"));
}

void ModernUiTest::connectionNoticesAppearInTheNoticeToast() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
    choscordb::BridgeEvent connected{};
    connected.kind = "connected";
    connected.id = 4242;
    connected.warnings.push_back(
        "This server is MariaDB; use a MariaDB connection for MariaDB features");
    adapter->eventReady(connected);
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(toast && toast->isVisible());
    QVERIFY(toast->text().contains("use a MariaDB connection for MariaDB features"));
}

void ModernUiTest::sidebarAndMainPanelHaveNoFeedbackStatusLines() {
    choscordb::MainWindow window;
    window.show();
    for (const auto* name : {"pinsStatusLine", "navigatorStatusLine", "savedStatusLine",
                             "navigatorStatus", "workspaceStatusLine", "appearanceStatusLine",
                             "applicationStatusLine", "preferencesStatusLine",
                             "completionStatusLine", "connectionStatusLine", "lifecycleStatusLine"})
        QVERIFY2(!window.findChild<QWidget*>(QString::fromLatin1(name)), name);
}

void ModernUiTest::backgroundNoticesReplaceOneToastWithACount() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(toast);
    for (const auto* warning : {"First server notice", "Second server notice"}) {
        choscordb::BridgeEvent connected{};
        connected.kind = "connected";
        connected.id = 4243;
        connected.warnings.push_back(warning);
        adapter->eventReady(connected);
    }
    QVERIFY(toast->isVisible());
    QVERIFY(toast->text().contains("Second server notice"));
    QVERIFY(!toast->text().contains("First server notice"));
    QVERIFY(toast->text().contains("2 notices"));
    toast->findChild<QPushButton*>("toastDismiss")->click();
    QTRY_VERIFY(!toast->text().contains("server notice"));
}

void ModernUiTest::objectFooterNoticeIsBusyUntilReplacedAndInfoExpires() {
    choscordb::EngineAdapter adapter;
    choscordb::ObjectExplorer explorer(&adapter);
    explorer.show();
    auto* footer = explorer.findChild<choscordb::design::StatusLine*>("objectFooter");
    QVERIFY(footer);
    explorer.showNotice("Reconnecting…", true);
    QVERIFY(footer->property("busy").toBool());
    QVERIFY(footer->accessibleDescription().contains("Reconnecting…"));
    explorer.showNotice("Connected.");
    QVERIFY(!footer->property("busy").toBool());
    QVERIFY(footer->accessibleDescription().contains("Connected."));
    QTRY_VERIFY_WITH_TIMEOUT(!footer->accessibleDescription().contains("Connected."),
                             choscordb::EngineAdapter::panelNoticeMs() + 2000);
    QVERIFY(footer->accessibleDescription().contains("Select a table or view"));
}

void ModernUiTest::partialCompletionCatalogNoticeUsesTheResultFooter() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* completion = window.findChild<choscordb::EditorCompletionController*>();
    auto* footer = window.findChild<choscordb::design::StatusLine*>("sqlResultFooter");
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(completion && footer && toast);
    emit completion->partialCatalog(true);
    QVERIFY(footer->accessibleDescription().contains("Suggestions do not include every name"));
    QVERIFY(!toast->text().contains("Suggestions"));
    emit completion->partialCatalog(false);
    footer->setContent({{}, "Failed. Retry the query.", {}, {}, {}, {}},
                       choscordb::design::StatusLine::State::Error);
    emit completion->partialCatalog(true);
    QVERIFY(footer->accessibleDescription().contains("Failed. Retry the query."));
    QVERIFY(!footer->accessibleDescription().contains("Suggestions"));
}

void ModernUiTest::operationFailureRemainsRedAfterDisconnectCleanup() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* adapter = workspace->adapter();
    std::optional<quint64> queryId;
    connect(adapter, &choscordb::EngineAdapter::eventReady, &window,
            [&queryId](const choscordb::BridgeEvent& event) {
                if (event.kind == "query_finished")
                    queryId = event.id;
            });
    workspace->connectSqlite(":memory:");
    auto* run = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    editor->setText("SELECT 1");
    run->trigger();
    QTRY_VERIFY(queryId.has_value());
    const auto connection = editor->connectionTarget().value_or(0);
    choscordb::BridgeEvent failure{};
    failure.kind = "query_failed";
    failure.id = *queryId;
    failure.error_kind = "Disconnected";
    failure.error = "Connection closed";
    failure.vendor_code = "08006";
    adapter->eventReady(failure);
    choscordb::BridgeEvent cleanup{};
    cleanup.kind = "disconnected";
    cleanup.id = connection;
    adapter->eventReady(cleanup);
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::composite(
                 choscordb::design::resolvedThemeForWidget(window).colors.dangerTint,
                 choscordb::design::resolvedThemeForWidget(window).colors.base));
    QVERIFY(footer->toolTip().contains("Failed. Reconnect, then try again."));
    QVERIFY(window.findChild<QPlainTextEdit*>("queryMessages")
                ->toPlainText()
                .contains("[Code: 08006]"));
    QVERIFY(window.findChild<QLabel*>("executionDuration")->text().isEmpty());
    choscordb::SavedProfile other;
    other.id = "other";
    other.name = "Other";
    other.path = ":memory:";
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    QVERIFY(workspace->connectSavedProfile(other, {}));
    QTRY_COMPARE(connected.count(), 1);
    QVERIFY(footer->toolTip().contains("Failed. Reconnect, then try again."));
    auto own = other;
    own.id = "own";
    own.name = "Own";
    editor->setProfileId(own.id);
    QVERIFY(workspace->connectSavedProfile(own, {}));
    QTRY_COMPARE(connected.count(), 2);
    QTRY_COMPARE(
        footer->palette().color(QPalette::Window),
        choscordb::design::secondaryBanner(choscordb::design::resolvedThemeForWidget(window).colors)
            .fill);
}

void ModernUiTest::embeddedDataFailureRemainsVisibleAfterDisconnectCleanup_data() {
    QTest::addColumn<bool>("activeExport");
    QTest::newRow("idle") << false;
    QTest::newRow("export-submission") << true;
}

void ModernUiTest::embeddedDataFailureRemainsVisibleAfterDisconnectCleanup() {
    QFETCH(bool, activeExport);
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* adapter = workspace->adapter();
    workspace->connectSqlite(":memory:");
    auto* run = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(run->isEnabled());
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    editor->setText("CREATE TABLE records(id INTEGER)");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(window.findChild<QLabel*>("executionSummary"))));
    const auto connection = editor->connectionTarget().value_or(0);
    std::optional<quint64> queryId;
    connect(adapter, &choscordb::EngineAdapter::eventReady, &window,
            [&queryId](const choscordb::BridgeEvent& event) {
                if (event.kind == "schema")
                    queryId = event.id;
            });
    window.objectContextSelected(connection, R"(["main","records"])", "records", "table");
    auto* explorer = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(explorer);
    auto* summary = explorer->findChild<QLabel*>("objectDataSummary");
    QTRY_VERIFY(queryCompleted(summaryState(summary)));
    QTRY_VERIFY(queryId.has_value());
    QTRY_VERIFY(explorer->findChild<QLabel*>("objectDataDuration")
                    ->accessibleName()
                    .startsWith("Executed in "));
    auto* footer = explorer->findChild<QWidget*>("objectDataFooter");
    const auto failureThenCleanup = [adapter, query = *queryId, connection] {
        choscordb::BridgeEvent failure{};
        failure.kind = "query_failed";
        failure.id = query;
        failure.error_kind = "Disconnected";
        failure.error = "Data connection closed";
        adapter->eventReady(failure);
        choscordb::BridgeEvent cleanup{};
        cleanup.kind = "disconnected";
        cleanup.id = connection;
        adapter->eventReady(cleanup);
    };
    if (activeExport) {
        auto* exportButton = explorer->findChild<QPushButton*>("objectDataExport");
        QTRY_VERIFY(exportButton->isEnabled());
        exportButton->click();
        auto* dialog = window.findChild<choscordb::ExportDialog*>();
        QVERIFY(dialog);
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        connect(dialog, &choscordb::ExportDialog::exportRunningChanged, &window,
                [failureThenCleanup](bool running) {
                    if (running)
                        failureThenCleanup();
                });
        dialog->startExportToDialect(directory.filePath("data.csv"), "csv", {}, "sqlite");
        QTRY_VERIFY(!dialog->isRunning());
    } else {
        failureThenCleanup();
    }
    QVERIFY(footer->isVisible());
    QVERIFY(!explorer->findChild<QWidget*>("objectFooter")->isVisible());
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::composite(
                 choscordb::design::resolvedThemeForWidget(window).colors.dangerTint,
                 choscordb::design::resolvedThemeForWidget(window).colors.base));
    QVERIFY(footer->toolTip().contains("Failed. Reconnect, then try again."));
    QVERIFY(explorer->findChild<QPlainTextEdit*>("objectDataMessages")
                ->toPlainText()
                .contains("Data connection closed"));
    QVERIFY(!explorer->findChild<QPushButton*>("objectDataNext")->isEnabled());
    QVERIFY(explorer->findChild<QAction*>("objectReconnect")->isEnabled());
}

void ModernUiTest::pageButtonsKeepTheKeyboardFocusWhilePagesLoad() {
    choscordb::MainWindow window;
    window.show();
    window.activateWindow();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* run = window.findChild<QAction*>("runStatement");
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    editor->setText("CREATE TABLE records AS WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 "
                    "FROM n WHERE x<2300) SELECT x FROM n");
    run->trigger();
    QTRY_VERIFY(queryCompleted(workspace->executionState()) && run->isEnabled());
    editor->setText("SELECT x FROM records");
    run->trigger();
    const auto pagesKeepFocus = [](const QWidget& root, const QString& nextName,
                                   const QString& previousName, const QString& footerName) {
        auto* next = root.findChild<QPushButton*>(nextName);
        auto* previous = root.findChild<QPushButton*>(previousName);
        auto* footer = root.findChild<QWidget*>(footerName);
        QVERIFY(next && previous && footer);
        QTRY_VERIFY(next->isEnabled());
        next->setFocus(Qt::TabFocusReason);
        QTRY_VERIFY(next->hasFocus());
        QTest::keyClick(next, Qt::Key_Space);
        QVERIFY(footer->hasFocus());
        QTest::keyClick(footer, Qt::Key_Space);
        QVERIFY(footer->hasFocus());
        QTRY_VERIFY(next->hasFocus());
        QVERIFY(previous->isEnabled());
        QTest::keyClick(next, Qt::Key_Space);
        QTRY_VERIFY(previous->isEnabled());
        QVERIFY(!next->isEnabled());
        QVERIFY(footer->hasFocus());
        QVERIFY(!QApplication::activePopupWidget());
    };
    pagesKeepFocus(window, "nextPage", "previousPage", "sqlResultFooter");
    if (QTest::currentTestFailed())
        return;
    emit window.objectContextSelected(*workspace->selectedConnection(), R"(["main","records"])",
                                      "main.records", "table");
    auto* object = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(object);
    object->selectPane(5);
    pagesKeepFocus(*object, "objectDataNext", "objectDataPrevious", "objectDataFooter");
}
