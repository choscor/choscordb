#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/navigator_controller.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/menu/menu.h"
#include "design_system/spinner/spinner.h"
#include "design_system/status_line/status_line.h"
#include "design_system/toast_region/toast_region.h"
#include "models/navigator_model.h"
#include "models/result_table_model.h"
#include "navigator_sql_workspace_test.h"
#include "screen_state_checks.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/history_dock/history_dock.h"
#include "widgets/object_erd_widget.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractButton>
#include <QAction>
#include <QApplication>
#include <QClipboard>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QDialog>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGraphicsView>
#include <QHeaderView>
#include <QJsonDocument>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QSignalSpy>
#include <QSortFilterProxyModel>
#include <QSplitter>
#include <QStackedWidget>
#include <QStandardPaths>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QToolBar>
#include <QToolButton>
#include <QTreeView>
#include <QTreeWidget>
#include <QtTest>
#include <cstdint>

void NavigatorSqlWorkspaceTest::sqlRowJsonLoadsUtf8TextAndIgnoresReplacedResult() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* run = window.findChild<QAction*>("runStatement");
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
    const auto openJson = [&](bool replaceResult) {
        const auto point = grid->visualRect(model->index(0, 0)).center();
        QTimer::singleShot(0, grid, [&, replaceResult] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            if (!menu) {
                if (auto* popup = QApplication::activePopupWidget())
                    popup->close();
                QFAIL("Row context menu did not open");
            }
            auto* action = menu->findChild<QAction*>("viewRowJson");
            const bool enabled =
                action && QTest::qWaitFor([action] { return action->isEnabled(); });
            menu->close();
            QVERIFY(enabled);
            action->trigger();
            if (replaceResult) {
                auto* sheet = window.findChild<QDialog*>("rowJsonSheet");
                QVERIFY(sheet);
                auto* copy = sheet->findChild<QPushButton*>("rowJsonCopy");
                QVERIFY(copy && !copy->isEnabled());
                run->trigger();
            }
        });
        grid->customContextMenuRequested(point);
    };
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT substr(replace(hex(zeroblob(32768)), '0', 'a'),1,65535) "
                    "|| 'é' || 'end' AS payload;");
    run->trigger();
    QTRY_VERIFY(model->rowCount() == 1 && model->deferredValue(model->index(0, 0)).has_value() &&
                model->deferredValue(model->index(0, 0))->bytes == 65540);
    openJson(false);
    auto* sheet = window.findChild<QDialog*>("rowJsonSheet");
    QVERIFY(sheet);
    auto* text = sheet->findChild<QPlainTextEdit*>("rowJsonText");
    auto* copy = sheet->findChild<QPushButton*>("rowJsonCopy");
    QVERIFY(text && copy);
    QTRY_VERIFY(copy->isEnabled());
    const auto json = QJsonDocument::fromJson(text->toPlainText().toUtf8());
    QVERIFY(json.isObject());
    QCOMPARE(json.object().value("payload").toString(),
             QString(65535, QLatin1Char('a')) + QStringLiteral("éend"));
    sheet->reject();
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT replace(hex(zeroblob(2097152)), '0', 'a') AS payload;");
    run->trigger();
    QTRY_VERIFY(model->rowCount() == 1 && model->deferredValue(model->index(0, 0)).has_value() &&
                model->deferredValue(model->index(0, 0))->bytes == 4194304);
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT 'fresh' AS payload;");
    openJson(true);
    QVERIFY(!sheet->isVisible());
    QVERIFY(!copy->isEnabled());
    QVERIFY(text->toPlainText().isEmpty());
    QTRY_COMPARE(model->index(0, 0).data().toString(), QString("fresh"));
    QTRY_VERIFY(workspace->adapter()->memoryUsage().used < 2 * 1024 * 1024);
}

void NavigatorSqlWorkspaceTest::sqlRowJsonDoesNotChangeDatabaseContents() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* run = window.findChild<QAction*>("runStatement");
    auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
    auto* grid = window.findChild<QTableView*>("queryResults");
    QTRY_VERIFY(run->isEnabled());
    editor->setText("CREATE TABLE records (value TEXT);");
    run->trigger();
    QTRY_VERIFY(messages->toPlainText().contains("Completed"));
    QTRY_VERIFY(run->isEnabled());
    messages->clear();
    editor->setText("INSERT INTO records VALUES ('stored');");
    run->trigger();
    QTRY_VERIFY(messages->toPlainText().contains("Completed"));
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT value FROM records;");
    run->trigger();
    QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("stored"));
    const auto point = grid->visualRect(grid->model()->index(0, 0)).center();
    QTimer::singleShot(0, grid, [&] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        if (!menu) {
            if (auto* popup = QApplication::activePopupWidget())
                popup->close();
            QFAIL("Row context menu did not open");
        }
        auto* action = menu->findChild<QAction*>("viewRowJson");
        const bool enabled = action && QTest::qWaitFor([action] { return action->isEnabled(); });
        menu->close();
        QVERIFY(enabled);
        action->trigger();
    });
    grid->customContextMenuRequested(point);
    auto* sheet = window.findChild<QDialog*>("rowJsonSheet");
    QVERIFY(sheet);
    auto* copy = sheet->findChild<QPushButton*>("rowJsonCopy");
    QVERIFY(copy);
    QTRY_VERIFY(copy->isEnabled());
    copy->click();
    QCOMPARE(QJsonDocument::fromJson(QApplication::clipboard()->text().toUtf8())
                 .object()
                 .value("value")
                 .toString(),
             QString("stored"));
    sheet->reject();
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT value FROM records;");
    QSignalSpy reset(grid->model(), &QAbstractItemModel::modelReset);
    run->trigger();
    QTRY_VERIFY(reset.count() > 0);
    QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("stored"));
}

void NavigatorSqlWorkspaceTest::objectTabsUseConnectionAndQualifiedIdentity() {
    choscordb::MainWindow window;
    window.show();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QVERIFY(tabs);
    const int initial = tabs->count();
    QCOMPARE(initial, 0);
    emit window.objectContextSelected(11, R"(["main","account"])", "main.account", "table");
    QCOMPARE(tabs->count(), initial + 1);
    QCOMPARE(tabs->tabText(tabs->currentIndex()), QString("account"));
    QVERIFY(!tabs->tabIcon(tabs->currentIndex()).isNull());
    auto* first = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(first);
    QCOMPARE(first->paneIndex(), 5);
    first->selectPane(3);
    emit window.objectContextSelected(11, R"(["other","account"])", "other.account", "table");
    QCOMPARE(tabs->count(), initial + 2);
    emit window.objectContextSelected(22, R"(["main","account"])", "main.account", "table");
    QCOMPARE(tabs->count(), initial + 3);
    emit window.objectContextSelected(11, R"(["main","account"])", "main.account", "table");
    QCOMPARE(tabs->count(), initial + 3);
    QCOMPARE(tabs->currentWidget(), first);
    QCOMPARE(first->paneIndex(), 5);
    window.findChild<QAction*>("closeWorkspaceTab")->trigger();
    QCOMPARE(tabs->count(), initial + 2);
    while (tabs->count())
        tabs->tabCloseRequested(tabs->currentIndex());
    QCOMPARE(window.findChild<QStackedWidget*>("centralScreens")->currentWidget()->objectName(),
             QString("startScreen"));
}

void NavigatorSqlWorkspaceTest::erdKeyboardActivationOpensAndRefocusesRelatedTable() {
    using namespace choscordb;
    MainWindow window;
    window.show();
    auto* workspace = window.findChild<QueryWorkspace*>();
    QVERIFY(workspace);
    QSignalSpy connected(workspace, &QueryWorkspace::connectionReady);
    int finished = 0;
    connect(
        workspace->adapter(), &EngineAdapter::eventReady, &window,
        [&](const BridgeEvent& event) {
            if (event.kind == "query_finished")
                ++finished;
        },
        Qt::DirectConnection);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    const auto connection = connected.first().first().toULongLong();
    auto create =
        workspace->adapter()->execute(connection, "CREATE TABLE parent(id INTEGER PRIMARY KEY)");
    QVERIFY(create);
    workspace->adapter()->fetchPage(*create);
    QTRY_COMPARE(finished, 1);
    create = workspace->adapter()->execute(
        connection,
        "CREATE TABLE child(id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id))");
    QVERIFY(create);
    workspace->adapter()->fetchPage(*create);
    QTRY_COMPARE(finished, 2);
    emit window.objectContextSelected(connection, R"(["main","child"])", "main.child", "table");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QVERIFY(tabs);
    auto* child = qobject_cast<ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(child);
    QTRY_VERIFY(workspace->navigationAllowed());
    child->selectPane(4);
    auto* diagram = child->findChild<ObjectErdWidget*>("objectErd");
    QVERIFY(diagram);
    QTRY_COMPARE(diagram->graph().tables.size(), 2);
    auto* view = diagram->findChild<QGraphicsView*>("objectErdView");
    QVERIFY(view);
    QTest::keyClick(view, Qt::Key_Right);
    QTest::keyClick(view, Qt::Key_Return);
    QCOMPARE(tabs->count(), 2);
    QVERIFY(tabs->currentWidget() != child);
    QCOMPARE(tabs->currentWidget()->property("objectId").toString(),
             QString(R"(["main","parent"])"));
    tabs->setCurrentWidget(child);
    QTest::keyClick(view, Qt::Key_Return);
    QCOMPARE(tabs->count(), 2);
    QCOMPARE(tabs->currentWidget()->property("objectId").toString(),
             QString(R"(["main","parent"])"));
}

void NavigatorSqlWorkspaceTest::sidebarViewsKeepTheirDefaultPane() {
    choscordb::MainWindow window;
    window.show();
    emit window.objectContextSelected(11, R"(["main","summary"])", "summary", "view");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* explorer = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(explorer);
    QCOMPARE(explorer->paneIndex(), 0);
    explorer->selectPane(3);
    emit window.objectContextSelected(11, R"(["main","summary"])", "summary", "view");
    QCOMPARE(explorer->paneIndex(), 3);
}

void NavigatorSqlWorkspaceTest::savedProfileIdCannotCollideWithSessionContext() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    const auto session = connected.at(0).at(0).toULongLong();
    choscordb::SavedProfile profile;
    profile.id = QStringLiteral("session:%1").arg(session);
    profile.name = "Named collision";
    profile.path = ":memory:";
    const auto saved = workspace->connectSavedProfile(profile);
    QVERIFY(saved);
    QTRY_COMPARE(connected.count(), 2);
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    emit window.objectContextSelected(session, R"(["main","same"])", "main.same", "table");
    QTRY_VERIFY(workspace->navigationAllowed());
    emit window.objectContextSelected(*saved, R"(["main","same"])", "main.same", "table");
    QCOMPARE(tabs->count(), 2);
    QVERIFY(tabs->widget(0)->property("objectProfileId").toString().startsWith("session:"));
    QVERIFY(tabs->widget(1)->property("objectProfileId").toString().startsWith("profile:"));
}

void NavigatorSqlWorkspaceTest::visibleConnectionsPreserveMetadataAndOrder() {
    choscordb::EngineAdapter adapter;
    QTreeView tree;
    choscordb::FilterField filter;
    choscordb::NavigatorController navigator(&adapter, &tree, &filter);
    QObject::disconnect(navigator.model(), &choscordb::NavigatorModel::childrenRequested, &adapter,
                        &choscordb::EngineAdapter::loadMetadata);
    navigator.addConnection(11, "First");
    navigator.addConnection(22, "Second");
    navigator.setVisibleConnections({22, 11});
    QCOMPARE(tree.model()->rowCount(), 2);
    QCOMPARE(tree.model()->index(0, 0).data().toString(), QString("Second"));
    QCOMPARE(tree.model()->index(1, 0).data().toString(), QString("First"));
    QSignalSpy disconnects(&navigator, &choscordb::NavigatorController::disconnectRequested);
    tree.setCurrentIndex(tree.model()->index(0, 0));
    navigator.disconnectCurrent();
    QCOMPARE(disconnects.count(), 1);
    QCOMPARE(disconnects.last().first().toULongLong(), quint64(22));
    tree.setCurrentIndex(tree.model()->index(1, 0));
    navigator.disconnectCurrent();
    QCOMPARE(disconnects.count(), 2);
    QCOMPARE(disconnects.last().first().toULongLong(), quint64(11));
    auto firstRoot = navigator.model()->index(0, 0);
    QSignalSpy requested(navigator.model(), &choscordb::NavigatorModel::childrenRequested);
    navigator.model()->fetchMore(firstRoot);
    QTRY_COMPARE(requested.count(), 1);
    QVERIFY(navigator.model()->applyChildren(11, {}, requested.first().at(2).toULongLong(),
                                             {{"schema", "public", "public", "schema", false}}));
    navigator.setVisibleConnections({11});
    QCOMPARE(tree.model()->rowCount(), 1);
    QCOMPARE(tree.model()->index(0, 0).data().toString(), QString("First"));
    QCOMPARE(navigator.model()->rowCount(), 2);
    navigator.setVisibleConnections({22, 11});
    QCOMPARE(tree.model()->rowCount(), 2);
    QCOMPARE(tree.model()->index(0, 0).data().toString(), QString("Second"));
    QCOMPARE(tree.model()->rowCount(tree.model()->index(1, 0)), 1);
    QCOMPARE(tree.model()->index(0, 0, tree.model()->index(1, 0)).data().toString(),
             QString("public"));
    QCOMPARE(requested.count(), 1);
    navigator.renameConnection(11, "Renamed First");
    QCOMPARE(tree.model()->index(1, 0).data().toString(), QString("Renamed First"));
    QCOMPARE(tree.model()->rowCount(tree.model()->index(1, 0)), 1);
    QCOMPARE(requested.count(), 1);
    navigator.setPendingConnection(33, "Connecting");
    navigator.setVisibleConnections({22, 33, 11});
    QCOMPARE(tree.model()->rowCount(), 3);
    QCOMPARE(tree.model()->index(1, 0).data().toString(), QString("Connecting"));
    QCOMPARE(tree.model()->index(1, 0).data(choscordb::NavigatorModel::StatusRole).toInt(),
             int(choscordb::RowStatusKind::Loading));
    navigator.removePendingConnection(33);
    QCOMPARE(tree.model()->rowCount(), 2);
    navigator.setVisibleConnections({});
    QCOMPARE(tree.model()->rowCount(), 0);
}

void NavigatorSqlWorkspaceTest::searchLoadsCollapsedGroupsOnlyForSelectedConnection() {
    choscordb::EngineAdapter adapter;
    QTreeView tree;
    choscordb::FilterField filter;
    choscordb::NavigatorController navigator(&adapter, &tree, &filter);
    QObject::disconnect(navigator.model(), &choscordb::NavigatorModel::childrenRequested, &adapter,
                        &choscordb::EngineAdapter::loadMetadata);
    navigator.addConnection(11, "First");
    navigator.addConnection(22, "Second");
    navigator.setVisibleConnections({22, 11});
    connect(navigator.model(), &choscordb::NavigatorModel::childrenRequested, &tree,
            [&](quint64 connection, const QString& parent, quint64 token) {
                std::vector<choscordb::NavigatorObject> objects;
                if (parent.isEmpty())
                    objects.push_back({"schema", "public", "public", "schema", true});
                else if (parent == "schema")
                    objects.push_back({"group", "Tables", "", "group", true});
                else if (parent == "group")
                    objects.push_back({"table", connection == 11 ? "needle one" : "needle two",
                                       "public.needle", "table", false});
                navigator.model()->applyChildren(connection, parent, token, std::move(objects));
            });
    filter.setText("needle");
    QTRY_VERIFY(navigator.model()
                    ->index(0, 0)
                    .data(choscordb::NavigatorModel::ChildrenLoadedRole)
                    .toBool());
    QTRY_COMPARE(tree.model()->rowCount(), 2);
    auto root = tree.model()->index(0, 0);
    QCOMPARE(root.data().toString(), QString("Second"));
    QTRY_COMPARE(tree.model()->rowCount(root), 1);
    auto schema = tree.model()->index(0, 0, root);
    QTRY_COMPARE(tree.model()->rowCount(schema), 1);
    auto group = tree.model()->index(0, 0, schema);
    QTRY_COMPARE(tree.model()->index(0, 0, group).data().toString(), QString("needle two"));
    root = tree.model()->index(1, 0);
    QCOMPARE(root.data().toString(), QString("First"));
    schema = tree.model()->index(0, 0, root);
    group = tree.model()->index(0, 0, schema);
    QTRY_COMPARE(tree.model()->index(0, 0, group).data().toString(), QString("needle one"));
    navigator.setVisibleConnections({11});
    QCOMPARE(tree.model()->rowCount(), 1);
    QCOMPARE(tree.model()->index(0, 0).data().toString(), QString("First"));
    navigator.setVisibleConnections({22, 11});
    QCOMPARE(tree.model()->rowCount(), 2);
    QSignalSpy status(&navigator, &choscordb::NavigatorController::searchNoticeChanged);
    navigator.setPendingConnection(33, "Third");
    navigator.setVisibleConnections({22, 33, 11});
    QCOMPARE(tree.model()->rowCount(), 3);
    QCOMPARE(tree.model()->index(1, 0).data().toString(), QString("Third"));
    QCOMPARE(tree.model()->index(1, 0).data(choscordb::NavigatorModel::StatusRole).toInt(),
             int(choscordb::RowStatusKind::Loading));
    QVERIFY(status.last().first().toString().contains("incomplete", Qt::CaseInsensitive));
    navigator.removePendingConnection(33);
    navigator.setVisibleConnections({22, 11});
    filter.clear();
    QCOMPARE(tree.model()->rowCount(), 2);
}

void NavigatorSqlWorkspaceTest::searchFailureKeepsRefineMessage() {
    choscordb::EngineAdapter adapter;
    QTreeView tree;
    choscordb::FilterField filter;
    choscordb::NavigatorController navigator(&adapter, &tree, &filter);
    QObject::disconnect(navigator.model(), &choscordb::NavigatorModel::childrenRequested, &adapter,
                        &choscordb::EngineAdapter::loadMetadata);
    navigator.addConnection(11, "First");
    navigator.addConnection(22, "Second");
    navigator.setVisibleConnections({11, 22});
    QSignalSpy status(&navigator, &choscordb::NavigatorController::searchNoticeChanged);
    QSignalSpy busy(&navigator, &choscordb::NavigatorController::searchBusyChanged);
    int searchedOtherRoot = 0;
    connect(navigator.model(), &choscordb::NavigatorModel::childrenRequested, &tree,
            [&adapter, &busy, &navigator,
             &searchedOtherRoot](quint64 connection, const QString& parent, quint64 token) {
                if (connection == 11) {
                    ++searchedOtherRoot;
                    navigator.model()->applyChildren(
                        connection, parent, token,
                        {{"other", "needle from First", "", "table", false}});
                    return;
                }
                emit adapter.metadataSubmissionFailed(connection, parent, token + 1, "Stale error");
                QCOMPARE(busy.last().first().toBool(), true);
                emit adapter.metadataSubmissionFailed(connection, parent, token,
                                                      "Metadata limit exceeded");
            });
    filter.setText("needle");
    QTRY_VERIFY(!status.isEmpty() && status.last().first().toString().contains("Refine the text"));
    QTRY_COMPARE(searchedOtherRoot, 1);
    QCOMPARE(tree.model()->rowCount(), 1);
    QCOMPARE(tree.model()->index(0, 0).data().toString(), QString("First"));
    QCoreApplication::processEvents();
    QVERIFY2(status.last().first().toString().contains("Metadata limit exceeded"),
             qPrintable(status.last().first().toString()));
}

void NavigatorSqlWorkspaceTest::selectingObjectLoadsMetadataAndSeparateDataThenReturnsToSql() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.resize(960, 640);
    QCOMPARE(window.size(), QSize(960, 640));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    int finished = 0;
    connect(
        workspace->adapter(), &choscordb::EngineAdapter::eventReady, &window,
        [&](const choscordb::BridgeEvent& event) {
            if (event.kind == "query_finished")
                ++finished;
        },
        Qt::DirectConnection);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    const auto connection = connected.first().first().toULongLong();
    auto create = workspace->adapter()->execute(
        connection, "CREATE TABLE \"Ui table\"(value INTEGER DEFAULT 7)");
    QVERIFY(create);
    workspace->adapter()->fetchPage(*create);
    QTRY_COMPARE(finished, 1);
    auto insert = workspace->adapter()->execute(connection, "INSERT INTO \"Ui table\" VALUES(7)");
    QVERIFY(insert);
    workspace->adapter()->fetchPage(*insert);
    QTRY_COMPARE(finished, 2);
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    editor->setText("SELECT 99");
    auto* run = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(run->isEnabled());
    run->trigger();
    QTRY_COMPARE(finished, 3);
    auto* sql = window.findChild<QTableView*>("queryResults");
    QTRY_COMPARE(sql->model()->index(0, 0).data().toString(), QString("99"));
    auto* navigator = window.findChild<choscordb::NavigatorController*>();
    navigator->setSelectedConnection(connection);
    auto* model = navigator->model();
    auto root = model->index(0, 0);
    model->fetchMore(root);
    QTRY_VERIFY(root.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    auto schema = model->index(0, 0, root);
    model->fetchMore(schema);
    QTRY_VERIFY(schema.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    auto group = model->index(0, 0, schema);
    QCOMPARE(group.data(choscordb::NavigatorModel::KindRole).toString(), QString("group"));
    model->fetchMore(group);
    QTRY_VERIFY(group.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    auto table = model->index(0, 0, group);
    QCOMPARE(table.data().toString(), QString("Ui table"));
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    auto* proxy = qobject_cast<QSortFilterProxyModel*>(tree->model());
    QVERIFY(proxy);
    tree->expand(proxy->mapFromSource(root));
    tree->expand(proxy->mapFromSource(schema));
    tree->expand(proxy->mapFromSource(group));
    auto* workspaceTabs = window.findChild<QTabWidget*>("editorTabs");
    tree->setFocus();
    tree->setCurrentIndex(proxy->mapFromSource(table));
    QTest::qWait(0);
    QCOMPARE(workspaceTabs->count(), 1);
    QTest::keyClick(tree, Qt::Key_Return);
    QTRY_COMPARE(workspaceTabs->count(), 2);
    QTest::mouseClick(tree->viewport(), Qt::LeftButton, Qt::NoModifier,
                      tree->visualRect(proxy->mapFromSource(table)).center());
    auto* screens = window.findChild<QStackedWidget*>("centralScreens");
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    QCOMPARE(workspaceTabs->count(), 2);
    QTRY_VERIFY(qobject_cast<choscordb::ObjectExplorer*>(workspaceTabs->currentWidget()));
    QVERIFY(window.findChild<QWidget*>("objectHeader")->isVisible());
    QVERIFY(!window.findChild<QWidget*>("sqlResultViews")->isVisible());
    auto* panes = window.findChild<QTabBar*>("objectTabs");
    QCOMPARE(panes->currentIndex(), 5);
    auto* data = window.findChild<QTableView*>("objectDataResults");
    QVERIFY(data);
    QTRY_COMPARE(data->model()->rowCount(), 1);
    QCOMPARE(data->model()->index(0, 0).data().toString(), QString("7"));
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(0).center());
    auto* metadata = window.findChild<QTableView*>("objectMetadata");
    QVERIFY(metadata);
    QTRY_COMPARE(metadata->model()->rowCount(), 1);
    QCOMPARE(metadata->model()->index(0, 0).data().toString(), QString("value"));
    QVERIFY(!window.findChild<QPushButton*>("objectDataExport")->isVisible());
    for (auto* grid : {sql, data, metadata}) {
        QVERIFY2(grid->showGrid() == false, qPrintable(grid->objectName()));
        QVERIFY2(grid->alternatingRowColors(), qPrintable(grid->objectName()));
    }
    QSignalSpy extraReads(workspace->adapter(), &choscordb::EngineAdapter::objectInspectionReady);
    emit workspace->connectionReady(connection);
    QCOMPARE(metadata->model()->rowCount(), 1);
    QCOMPARE(extraReads.count(), 0);
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(5).center());
    QTRY_COMPARE(data->model()->rowCount(), 1);
    QCOMPARE(data->model()->index(0, 0).data().toString(), QString("7"));
    auto* dataExport = window.findChild<QPushButton*>("objectDataExport");
    auto* refreshObject = window.findChild<QPushButton*>("objectRefresh");
    QTRY_COMPARE(dataExport->mapTo(&window, dataExport->rect().center()).y(),
                 refreshObject->mapTo(&window, refreshObject->rect().center()).y());
    QVERIFY(window.findChild<QPushButton*>("objectRefresh")->isVisible());
    QVERIFY(window.findChild<QPushButton*>("objectRefresh")->isEnabled());
    QVERIFY(!window.findChild<QLabel*>("objectStatus")->isVisible());
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(0).center());
    QTRY_VERIFY(window.findChild<QPushButton*>("objectRefresh")->isVisible());
    QVERIFY(!dataExport->isVisible());
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(5).center());
    QTRY_VERIFY(dataExport->isVisible());
    QTRY_VERIFY(dataExport->isEnabled());
    QTRY_VERIFY(workspace->navigationAllowed());
    window.findChild<QAction*>("showSql")->trigger();
    QTRY_VERIFY(run->isEnabled());
    QVERIFY(window.findChild<QWidget*>("sqlResultViews")->isVisible());
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    QCOMPARE(editor->text(), QString("SELECT 99"));
    QCOMPARE(sql->model()->index(0, 0).data().toString(), QString("99"));
}

void NavigatorSqlWorkspaceTest::objectDataKeepsCancelPaneVisibleUntilAcknowledged() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    QTRY_VERIFY(mainWindowReady(window));
    window.resize(960, 640);
    QCOMPARE(window.size(), QSize(960, 640));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    int finished = 0;
    connect(
        workspace->adapter(), &choscordb::EngineAdapter::eventReady, &window,
        [&](const choscordb::BridgeEvent& event) {
            if (event.kind == "query_finished")
                ++finished;
        },
        Qt::DirectConnection);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    const auto connection = connected.first().first().toULongLong();
    auto create = workspace->adapter()->execute(
        connection, "CREATE VIEW slow AS WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 "
                    "FROM n WHERE x<100000000) SELECT sum(x) AS total FROM n");
    QVERIFY(create);
    workspace->adapter()->fetchPage(*create);
    QTRY_COMPARE(finished, 1);
    emit window.objectContextSelected(connection, R"(["main","slow"])", "\"main\".\"slow\"",
                                      "view");
    auto* explorer = qobject_cast<choscordb::ObjectExplorer*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    QVERIFY(explorer);
    auto* panes = explorer->findChild<QTabBar*>("objectTabs");
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(5).center());
    auto* cancel = window.findChild<QPushButton*>("objectDataCancel");
    QTRY_VERIFY(cancel->isEnabled());
    auto* workspaceTabs = window.findChild<QTabWidget*>("editorTabs");
    workspaceTabs->setCurrentIndex(0);
    QCOMPARE(workspaceTabs->currentWidget(), explorer);
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(0).center());
    QCOMPARE(panes->currentIndex(), 5);
    QVERIFY(explorer->findChild<QLabel*>("objectStatus")
                ->text()
                .contains("cancel", Qt::CaseInsensitive));
    QVERIFY(explorer->findChild<choscordb::design::StatusLine*>("objectFooter")
                ->accessibleDescription()
                .contains("cancel", Qt::CaseInsensitive));
    QVERIFY(!window.showScreen(choscordb::MainWindow::Screen::Start));
    QSignalSpy changed(explorer, &choscordb::ObjectExplorer::objectChanged);
    explorer->openObject(connection, R"(["main","another"])", "another");
    QCOMPARE(changed.count(), 0);
    QVERIFY(!cancel->isHidden());
    QVERIFY(cancel->isEnabled());
    auto* objectGrid = explorer->findChild<QTableView*>("objectDataResults");
    QVERIFY(objectGrid);
    QTimer::singleShot(0, objectGrid, [] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        QVERIFY(menu);
        QAction* cancelAction = nullptr;
        for (auto* action : menu->actions())
            if (action->text() == QString("Cancel query"))
                cancelAction = action;
        QVERIFY(cancelAction);
        QVERIFY(cancelAction->isEnabled());
        menu->close();
        cancelAction->trigger();
    });
    objectGrid->customContextMenuRequested(QPoint(10, 10));
    QTRY_VERIFY(workspace->navigationAllowed());
    QTest::mouseClick(panes, Qt::LeftButton, Qt::NoModifier, panes->tabRect(0).center());
    QCOMPARE(panes->currentIndex(), 0);
    QTRY_COMPARE(explorer->findChild<QTableView*>("objectMetadata")->model()->rowCount(), 1);
}

void NavigatorSqlWorkspaceTest::documentsKeepTargetsAndImmutableResultOrigin() {
    QTemporaryDir directory;
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    const auto currentTarget = [tabs] {
        return qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget())->connectionTarget();
    };
    auto* run = window.findChild<QAction*>("runStatement");
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* summary = window.findChild<QLabel*>("executionSummary");
    int queued = 0;
    connect(
        workspace->adapter(), &choscordb::EngineAdapter::eventReady, &window,
        [&](const choscordb::BridgeEvent& event) {
            if (QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size())) ==
                    "query_state" &&
                event.query_state == choscordb::QueryStateDto::Queued)
                ++queued;
        },
        Qt::DirectConnection);
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    workspace->connectSqlite(directory.filePath("first.sqlite"));
    QTRY_COMPARE(connected.count(), 1);
    const auto firstConnection = currentTarget();
    auto* first = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    first->setText("SELECT file FROM pragma_database_list WHERE name = 'main';");
    QTRY_VERIFY(run->isEnabled());
    run->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QCOMPARE(
        QFileInfo(grid->model()->data(grid->model()->index(0, 0)).toString()).canonicalFilePath(),
        QFileInfo(directory.filePath("first.sqlite")).canonicalFilePath());
    QTRY_VERIFY(run->isEnabled());
    QTRY_VERIFY(
        window.findChild<QPlainTextEdit*>("queryMessages")->toPlainText().contains("Completed in"));
    const auto origin = summary->text();
    QVERIFY(origin.contains(tabs->tabText(0).remove(" •")));
    QVERIFY(origin.contains("first.sqlite"));
    workspace->connectSqlite(directory.filePath("second.sqlite"));
    QTRY_COMPARE(connected.count(), 2);
    QCOMPARE(currentTarget(), firstConnection);
    first->setText(QString("-- retained line\n").repeated(100));
    first->SendScintilla(QsciScintilla::SCI_APPENDTEXT, static_cast<std::uintptr_t>(8),
                         "-- edit\n");
    first->setSelection(45, 3, 45, 9);
    first->setFirstVisibleLine(40);
    const auto firstText = first->text();
    const auto selection = first->selectedText();
    const auto scroll = first->firstVisibleLine();
    QVERIFY(first->isUndoAvailable());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* second = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(second != first);
    QVERIFY(workspace->changeDocumentConnection(second, connected.last().at(0).toULongLong()));
    const auto secondConnection = currentTarget();
    second->setText("SELECT file FROM pragma_database_list WHERE name = 'main';");
    tabs->setCurrentWidget(first);
    QCOMPARE(currentTarget(), firstConnection);
    QCOMPARE(first->text(), firstText);
    QCOMPARE(first->selectedText(), selection);
    QCOMPARE(first->firstVisibleLine(), scroll);
    QVERIFY(first->isUndoAvailable());
    first->undo();
    QCOMPARE(first->text(), QString("-- retained line\n").repeated(100));
    QCOMPARE(summary->text(), origin);
    tabs->setCurrentWidget(second);
    QCOMPARE(currentTarget(), secondConnection);
    QVERIFY(!grid->isVisible());
    QVERIFY(summary->toolTip().contains("second.sqlite"));
    run->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QTRY_COMPARE(
        QDir::fromNativeSeparators(grid->model()->data(grid->model()->index(0, 0)).toString()),
        QFileInfo(directory.filePath("second.sqlite")).canonicalFilePath());
    QTRY_VERIFY(run->isEnabled());
    QVERIFY(summary->text().contains("second.sqlite"));
    QVERIFY(summary->text() != origin);
    QCOMPARE(queued, 2);
}

void NavigatorSqlWorkspaceTest::activeExecutionKeepsDocumentAndCancelReachable() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.resize(960, 640);
    QCOMPARE(window.size(), QSize(960, 640));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* run = window.findChild<QAction*>("runStatement");
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    auto* first = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* second = tabs->currentWidget();
    tabs->setCurrentWidget(first);
    first->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                   "x<100000000) SELECT sum(x) FROM n;");
    run->trigger();
    QVERIFY(!run->isEnabled());
    auto* progress = window.findChild<choscordb::design::StatusLine*>("sqlResultFooter");
    QVERIFY(progress && progress->isVisible());
    QVERIFY(progress->property("busy").toBool());
    QVERIFY(progress->findChild<choscordb::design::Spinner*>("statusLoadingIcon")->isVisible());
    QVERIFY(!window.findChild<choscordb::ToastRegion*>("progressToast"));
    QTest::mouseClick(tabs->tabBar(), Qt::LeftButton, Qt::NoModifier,
                      tabs->tabBar()->tabRect(1).center());
    QCOMPARE(tabs->currentWidget(), first);
    QVERIFY(window.findChild<choscordb::ToastRegion*>("toastRegion")
                ->text()
                .contains("cancel", Qt::CaseInsensitive));
    first->setFocus();
    QTest::keyClick(first, Qt::Key_Tab, Qt::ControlModifier);
    QCOMPARE(tabs->currentWidget(), first);
    window.findChild<QAction*>("listEditorTabs")->trigger();
    auto* overflow = window.findChild<QMenu*>("editorTabOverflow");
    QVERIFY(overflow);
    overflow->actions().at(1)->trigger();
    overflow->close();
    QCOMPARE(tabs->currentWidget(), first);
    window.findChild<QAction*>("newQuery")->trigger();
    QCOMPARE(tabs->count(), 2);
    tabs->setCurrentWidget(second);
    QCOMPARE(tabs->currentWidget(), first);
    auto* cancel = window.findChild<QAction*>("command_cancel_query");
    QVERIFY(cancel);
    QVERIFY(cancel->isEnabled());
    auto* queryOverflow = window.findChild<QToolButton*>("queryToolbarOverflow");
    QVERIFY(!queryOverflow);
    cancel->trigger();
    QCOMPARE(cancel->text(), QString("Cancelling…"));
    QCOMPARE(summaryState(window.findChild<QLabel*>("executionSummary")),
             choscordb::QueryState::Cancelling);
    QVERIFY(!run->isEnabled());
    QVERIFY(!cancel->isEnabled());
    QTRY_VERIFY(run->isEnabled());
    tabs->setCurrentWidget(second);
    QCOMPARE(tabs->currentWidget(), second);
}

void NavigatorSqlWorkspaceTest::disconnectMenuKeepsOtherSessionsAndDrafts() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 2);
    const auto second = connected.at(1).at(0).toULongLong();
    auto* navigator = window.findChild<choscordb::NavigatorController*>();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    editor->setText("-- keep this draft");
    QMenu menu;
    navigator->populateContextMenu(&menu, navigator->model()->index(0, 0));
    auto* action = menu.findChild<QAction*>("disconnectSession");
    QVERIFY(action);
    bool observed = false;
    QTimer::singleShot(0, &window, [&] {
        auto* box =
            qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
        if (!box)
            return;
        observed = true;
        QVERIFY(box->grab().save("native-disconnect.png"));
        QCOMPARE(box->defaultButton(), box->button(QMessageBox::Cancel));
        box->button(QMessageBox::Cancel)->click();
    });
    action->trigger();
    QVERIFY(observed);
    QCOMPARE(navigator->model()->rowCount(), 2);
    QTimer::singleShot(0, &window, [] {
        auto* box =
            qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
        QVERIFY(box);
        for (auto* button : box->buttons())
            if (destructiveConfirmation(button)) {
                button->click();
                return;
            }
        box->reject();
    });
    action->trigger();
    QTRY_COMPARE(navigator->model()->rowCount(), 1);
    QVERIFY(!workspace->liveConnectionLabel(editor->connectionTarget().value_or(0)));
    QVERIFY(window.findChild<QLabel*>("executionSummary")->toolTip().contains("Disconnected"));
    auto* run = window.findChild<QAction*>("runStatement");
    QVERIFY(!run->isEnabled());
    QCOMPARE(editor->text(), QString("-- keep this draft"));
    QVERIFY(workspace->changeDocumentConnection(editor, second));
    QTRY_VERIFY(run->isEnabled());
    QCOMPARE(editor->connectionTarget(), std::optional<quint64>(second));
}

void NavigatorSqlWorkspaceTest::generationOpensDraftOnExistingSavedConnectionWithoutExecuting() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    for (auto* action : window.findChildren<QAction*>())
        if (action->text() == "New connection…")
            action->trigger();
    auto* profiles = window.findChild<choscordb::ProfileDialog*>();
    QVERIFY(profiles);
    auto* save = profiles->findChild<QPushButton*>("profileSave");
    QTRY_VERIFY(save->isEnabled());
    choscordb::SavedProfile profile;
    profile.id = "generated-sql-profile";
    profile.driver = "sqlite";
    profile.name = "Generated SQL fixture";
    profile.path = ":memory:";
    profiles->saveDraft(profile);
    QTRY_COMPARE(profiles->findChild<QListWidget*>("profileList")->count(), 1);
    QTRY_VERIFY(save->isEnabled());
    auto* savedNotice = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(savedNotice && savedNotice->text().contains("Connection saved."));
    savedNotice->findChild<QAbstractButton*>("toastDismiss")->click();
    QTRY_VERIFY(savedNotice->isHidden());
    profiles->selectProfile(profile.id);
    profiles->findChild<QPushButton*>("profileConnect")->click();
    QTRY_COMPARE(connected.count(), 1);
    profiles->hide();
    const auto id = connected.first().at(0).toULongLong();
    int started = 0, finished = 0;
    auto* adapter = workspace->adapter();
    connect(
        adapter, &choscordb::EngineAdapter::eventReady, &window,
        [&](const choscordb::BridgeEvent& event) {
            const auto kind = QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size()));
            if (kind == "query_state" && event.query_state == choscordb::QueryStateDto::Queued)
                ++started;
            if (kind == "query_finished")
                ++finished;
        },
        Qt::DirectConnection);
    auto query = adapter->execute(id, "CREATE TABLE \"a.b\" (\"col name\" TEXT)");
    QVERIFY(query);
    adapter->fetchPage(*query);
    QTRY_COMPARE(finished, 1);
    QCOMPARE(started, 1);
    adapter->releaseQuery(*query);
    auto* navigator = window.findChild<choscordb::NavigatorController*>();
    auto* model = navigator->model();
    const auto root = model->index(0, 0);
    model->fetchMore(root);
    QTRY_VERIFY(root.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    const auto schema = model->index(0, 0, root);
    model->fetchMore(schema);
    QTRY_VERIFY(schema.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    const auto group = model->index(0, 0, schema);
    QCOMPARE(group.data(choscordb::NavigatorModel::KindRole).toString(), QString("group"));
    model->fetchMore(group);
    QTRY_VERIFY(group.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    const auto table = model->index(0, 0, group);
    QCOMPARE(table.data().toString(), QString("a.b"));
    model->fetchMore(table);
    QTRY_VERIFY(table.data(choscordb::NavigatorModel::ChildrenLoadedRole).toBool());
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 2);
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* original = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    original->setText("-- preserved draft");
    const int tabCount = tabs->count(), queryCount = started;
    QMenu menu;
    navigator->populateContextMenu(&menu, table);
    auto* showDdl = [&menu] {
        for (auto* action : menu.actions())
            if (action->text() == QStringLiteral("Show DDL"))
                return action;
        return static_cast<QAction*>(nullptr);
    }();
    QVERIFY(showDdl);
    showDdl->trigger();
    auto* ddlObject = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(ddlObject);
    QCOMPARE(ddlObject->paneIndex(), 3);
    QTRY_VERIFY(
        ddlObject->findChild<QPlainTextEdit*>("objectDdl")->toPlainText().contains("CREATE TABLE"));
    QCOMPARE(choscordb::design::DialogPresentation::activeDialog(), nullptr);
    tabs->tabCloseRequested(tabs->currentIndex());
    QMenu schemaMenu;
    navigator->populateContextMenu(&schemaMenu, schema);
    QVERIFY(!menu.findChild<QAction*>("showSchemaDiagram"));
    schemaMenu.findChild<QAction*>("showSchemaDiagram")->trigger();
    auto* diagram = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
    QCOMPARE(diagram->paneIndex(), 4);
    auto* erd = diagram->findChild<choscordb::ObjectErdWidget*>("objectErd");
    QTRY_COMPARE(erd->graph().tables.size(), 1);
    tabs->tabCloseRequested(tabs->currentIndex());
    tabs->setCurrentWidget(original);
    auto* connectionNotice = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(connectionNotice);
    QVERIFY(connectionNotice->text().contains("Connected."));
    connectionNotice->findChild<QAbstractButton*>("toastDismiss")->click();
    QTRY_VERIFY(connectionNotice->isHidden());
    auto* select = menu.findChild<QAction*>("generate_select");
    QVERIFY(select);
    select->trigger();
    QCOMPARE(tabs->count(), tabCount + 1);
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(toast);
    QCOMPARE(toast->property("variant").toString(), QString("success"));
    QVERIFY(toast->text().contains("Review the draft before running."));
    auto* generated = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QCOMPARE(generated->text(), QString("SELECT * FROM \"main\".\"a.b\";"));
    QVERIFY(generated->isModified());
    QCOMPARE(generated->property("profileId").toString(), profile.id);
    QCOMPARE(generated->connectionTarget(), std::optional<quint64>(id));
    QCOMPARE(original->text(), QString("-- preserved draft"));
    menu.findChild<QAction*>("generate_insert")->trigger();
    QCOMPARE(tabs->count(), tabCount + 2);
    auto* insert = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(insert->text().contains("INSERT INTO \"main\".\"a.b\" (\"col name\") VALUES ($1);"));
    QVERIFY(insert->text().startsWith("--"));
    menu.findChild<QAction*>("generate_update")->trigger();
    QCOMPARE(tabs->count(), tabCount + 3);
    auto* update = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(update->text().contains(
        "UPDATE \"main\".\"a.b\" SET \"col name\" = $1 WHERE /* predicate */;"));
    menu.findChild<QAction*>("generate_delete")->trigger();
    QCOMPARE(tabs->count(), tabCount + 4);
    auto* remove = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QCOMPARE(remove->text(), QString("DELETE FROM \"main\".\"a.b\" WHERE /* predicate */;"));
    tabs->setCurrentWidget(insert);
    QCOMPARE(started, queryCount);
    QCOMPARE(connected.count(), 2);
    QVERIFY(window.grab().save("native-navigator-sql.png"));
    QSignalSpy shutdown(adapter, &choscordb::EngineAdapter::shutdownReady);
    adapter->beginShutdown();
    QTRY_COMPARE(shutdown.count(), 1);
    QCOMPARE(started, queryCount);
}
