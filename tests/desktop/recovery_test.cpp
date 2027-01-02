#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/object_title.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/icons.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QClipboard>
#include <QComboBox>
#include <QFile>
#include <QPushButton>
#include <QScopeGuard>
#include <QSemaphore>
#include <QSignalSpy>
#include <QTabWidget>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QThreadPool>
#include <QtConcurrent/QtConcurrentRun>
#include <QtTest>
#include <memory>
using namespace choscordb;
namespace {
SavedWorkspaceTab sqlTab(const SavedEditorDocument& document) {
    SavedWorkspaceTab tab;
    tab.document = document;
    return tab;
}
SavedWorkspaceTab sqlTab(const QString& id) {
    SavedEditorDocument document;
    document.id = id;
    document.title = "Untitled";
    return sqlTab(document);
}
QList<SavedEditorDocument> documentsOf(const QList<SavedWorkspaceTab>& tabs) {
    QList<SavedEditorDocument> documents;
    for (const auto& tab : tabs)
        if (!tab.isObject)
            documents.append(tab.document);
    return documents;
}
}
class RecoveryTest : public QObject {
    Q_OBJECT
  private slots:
    void actualMainWindowRestoresDisconnectedAfterRestart() {
        QTemporaryDir directory;
        const auto path = directory.filePath("metadata.sqlite");
        {
            EngineAdapter adapter(nullptr, path);
            QSignalSpy saved(&adapter, &EngineAdapter::workspaceSaved);
            SavedEditorDocument document;
            document.id = "restarted";
            document.title = "Recovered Unicode";
            document.sql = QString::fromUtf8("SELECT 'é';");
            document.filePath = "/missing/recovered.sql";
            document.profileId = "absent";
            document.cursorOffset = 10;
            document.selectionAnchor = 8;
            document.modified = true;
            QVERIFY(adapter.saveWorkspaceTabs({sqlTab(document)}, 0, 1));
            QTRY_COMPARE(saved.count(), 1);
        }
        MainWindow window(nullptr, path);
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QVERIFY(tabs);
        QCOMPARE(tabs->count(), 0);
        QApplication::clipboard()->setText("injected paste");
        for (auto* action : window.findChildren<QAction*>())
            if (action->shortcut() == QKeySequence::Paste)
                action->trigger();
        QCOMPARE(tabs->count(), 0);
        for (auto* action : window.findChildren<QAction*>())
            if (action->shortcut() == QKeySequence::Replace ||
                action->shortcut() == QKeySequence::Find)
                QVERIFY(!action->isEnabled());
        auto* controller = window.findChild<WorkspaceRecoveryController*>();
        QVERIFY(controller);
        controller->start();
        QTRY_VERIFY(controller->isReady());
        const auto documents = documentsOf(controller->snapshotTabs());
        QCOMPARE(documents.size(), 1);
        QCOMPARE(documents.at(0).id, QString("restarted"));
        QCOMPARE(documents.at(0).sql, QString::fromUtf8("SELECT 'é';"));
        QCOMPARE(documents.at(0).filePath, QString("/missing/recovered.sql"));
        QCOMPARE(documents.at(0).profileId, QString("absent"));
        QCOMPARE(documents.at(0).cursorOffset, quint64(10));
        QCOMPARE(documents.at(0).selectionAnchor, quint64(8));
        QVERIFY(documents.at(0).modified);
        QVERIFY(window.findChild<QueryWorkspace*>()->liveConnections().isEmpty());
        auto* editor = qobject_cast<SqlEditor*>(tabs->currentWidget());
        QVERIFY(editor);
        QVERIFY(!editor->connectionTarget());
        const auto updatedSql = QString::fromUtf8("SELECT 'é';\nSELECT 'saved at close';");
        editor->setText(updatedSql);
        editor->setModified(true);
        QSignalSpy persisted(controller, &WorkspaceRecoveryController::persistenceSucceeded);
        controller->flush();
        QTRY_VERIFY(persisted.count() >= 1);
        MainWindow restarted(nullptr, path);
        auto* restoredController = restarted.findChild<WorkspaceRecoveryController*>();
        QVERIFY(restoredController);
        restoredController->start();
        QTRY_VERIFY(restoredController->isReady());
        const auto restoredDocuments = documentsOf(restoredController->snapshotTabs());
        QCOMPARE(restoredDocuments.size(), 1);
        QCOMPARE(restoredDocuments[0].sql, updatedSql);
        QCOMPARE(restoredDocuments[0].profileId, QString("absent"));
        QCOMPARE(restoredDocuments[0].filePath, QString("/missing/recovered.sql"));
        QVERIFY(restoredDocuments[0].modified);
    }
    void reopeningConnectionAttachesItsRestoredQueryTabs() {
        QTemporaryDir directory;
        const auto path = directory.filePath("reopened.sqlite");
        const auto queryTab = [](const QString& id, const QString& profileId) {
            auto tab = sqlTab(id);
            tab.document.sql = "SELECT 17;";
            tab.document.profileId = profileId;
            return tab;
        };
        {
            EngineAdapter adapter(nullptr, path);
            QSignalSpy profileSaved(&adapter, &EngineAdapter::profileSaved);
            for (const auto* name : {"orders", "billing"}) {
                SavedProfile profile;
                profile.id = name;
                profile.name = name;
                profile.path = ":memory:";
                adapter.saveProfile(profile, nextRequestToken());
            }
            QTRY_COMPARE(profileSaved.count(), 2);
            QSignalSpy saved(&adapter, &EngineAdapter::workspaceSaved);
            QVERIFY(adapter.saveWorkspaceTabs({queryTab("active", "orders"),
                                               queryTab("background", "orders"),
                                               queryTab("other", "billing"), queryTab("free", {})},
                                              0, 1));
            QTRY_COMPARE(saved.count(), 1);
        }
        MainWindow window(nullptr, path);
        window.show();
        auto* controller = window.findChild<WorkspaceRecoveryController*>();
        QVERIFY(controller);
        QTRY_VERIFY(controller->isReady());
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QVERIFY(tabs);
        QCOMPARE(tabs->count(), 4);
        const auto target = [tabs](int index) {
            return qobject_cast<SqlEditor*>(tabs->widget(index))->connectionTarget();
        };
        for (int i = 0; i < tabs->count(); ++i)
            QVERIFY(!target(i));
        auto* run = window.findChild<QAction*>("runStatement");
        QVERIFY(run && !run->isEnabled());
        auto* list = window.findChild<choscordb::ConnectionTree*>("savedConnections");
        QTRY_COMPARE(list->count(), 2);
        const auto open = [list](const QString& name) {
            emit list->itemClicked(
                list->findItems(name, Qt::MatchExactly | Qt::MatchRecursive).constFirst(), 0);
        };
        auto* workspace = window.findChild<QueryWorkspace*>();
        QSignalSpy ready(workspace, &QueryWorkspace::connectionReady);
        open("orders");
        QTRY_COMPARE(ready.count(), 1);
        const std::optional<quint64> orders = ready.at(0).at(0).toULongLong();
        QCOMPARE(target(0), orders);
        QCOMPARE(target(1), orders);
        QVERIFY(!target(2));
        QVERIFY(!target(3));
        QTRY_VERIFY(run->isEnabled());
        tabs->setCurrentIndex(2);
        QTRY_VERIFY(!run->isEnabled());
        open("billing");
        QTRY_COMPARE(ready.count(), 2);
        QCOMPARE(target(0), orders);
        QCOMPARE(target(2), std::optional<quint64>(ready.at(1).at(0).toULongLong()));
        QVERIFY(!target(3));
        QTRY_VERIFY(run->isEnabled());

        tabs->setCurrentIndex(1);
        QTRY_VERIFY(run->isEnabled());
        workspace->adapter()->disconnectConnection(*orders);
        QTRY_VERIFY(!workspace->liveConnectionLabel(*orders));
        QTRY_VERIFY(!run->isEnabled());
        open("orders");
        QTRY_COMPARE(ready.count(), 3);
        const std::optional<quint64> reopened = ready.at(2).at(0).toULongLong();
        QVERIFY(reopened != orders);
        QCOMPARE(target(0), reopened);
        QCOMPARE(target(1), reopened);
        QTRY_VERIFY(run->isEnabled());
        bool finished = false;
        connect(workspace->adapter(), &EngineAdapter::eventReady, &window,
                [&finished](const BridgeEvent& event) {
                    finished |= QString::fromUtf8(event.kind.data(),
                                                  static_cast<qsizetype>(event.kind.size())) ==
                                "query_finished";
                });
        run->trigger();
        QTRY_VERIFY(finished);
    }
    void mixedWorkspaceRestoresObjectAndSqlWithoutConnecting() {
        QTemporaryDir directory;
        const auto path = directory.filePath("mixed.sqlite");
        SavedWorkspaceTab object;
        object.isObject = true;
        object.profileId = "profile:missing-profile";
        object.objectType = "table";
        object.objectId = "pg:relation:42";
        object.label = R"("public"."orders")";
        object.pane = 3;
        SavedWorkspaceTab sql;
        sql.document.id = "draft";
        sql.document.title = "Draft";
        sql.document.sql = "SELECT 17;";
        sql.document.cursorOffset = 10;
        sql.document.selectionAnchor = 10;
        sql.document.modified = true;
        {
            EngineAdapter adapter(nullptr, path);
            QSignalSpy saved(&adapter, &EngineAdapter::workspaceSaved);
            QVERIFY(adapter.saveWorkspaceTabs({object, sql}, 0, 1));
            QTRY_COMPARE(saved.count(), 1);
        }
        MainWindow window(nullptr, path);
        auto* controller = window.findChild<WorkspaceRecoveryController*>();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QVERIFY(controller);
        QVERIFY(tabs);
        controller->start();
        QTRY_VERIFY(controller->isReady());
        QCOMPARE(tabs->count(), 2);
        QCOMPARE(tabs->currentIndex(), 0);
        QCOMPARE(tabs->tabText(0), QString("orders"));
        QVERIFY(!tabs->tabIcon(0).isNull());
        QCOMPARE(objectTabTitle("pg:relation:43", R"("odd.schema"."order.items")"),
                 QString("order.items"));
        QCOMPARE(objectTabTitle("legacy", "`db`.`order.part`"), QString("order.part"));
        QCOMPARE(objectTabTitle(R"(["db","order.part"])", "`db`.`order.part`"),
                 QString("order.part"));
        auto* explorer = qobject_cast<ObjectExplorer*>(tabs->widget(0));
        QVERIFY(explorer);
        QCOMPARE(explorer->property("objectProfileId").toString(), object.profileId);
        QCOMPARE(explorer->property("objectId").toString(), object.objectId);
        QCOMPARE(explorer->paneIndex(), int(object.pane));
        QVERIFY(explorer->needsConnection());
        auto* workspace = window.findChild<QueryWorkspace*>();
        QSignalSpy unexpectedReads(workspace->adapter(), &EngineAdapter::objectInspectionReady);
        QSignalSpy unexpectedFailures(workspace->adapter(), &EngineAdapter::objectInspectionFailed);
        QTest::qWait(30);
        QCOMPARE(unexpectedReads.count(), 0);
        QCOMPARE(unexpectedFailures.count(), 0);
        SavedProfile profile;
        profile.id = "missing-profile";
        profile.name = "Recovered connection";
        profile.path = ":memory:";
        workspace->adapter()->saveProfile(profile, 45);
        auto* savedConnections = window.findChild<choscordb::ConnectionTree*>("savedConnections");
        QTRY_COMPARE(savedConnections->count(), 1);
        auto* reconnect = explorer->findChild<QAction*>("objectReconnect");
        QVERIFY(reconnect);
        auto* footer = explorer->findChild<design::StatusLine*>("objectFooter");
        QVERIFY(footer);
        reconnect->trigger();
        QVERIFY(footer->accessibleDescription().contains("Reconnecting the saved connection…"));
        QVERIFY(footer->property("busy").toBool());
        QTRY_VERIFY(!explorer->needsConnection());
        QTRY_VERIFY(!footer->accessibleDescription().contains("Reconnecting"));
        auto* editor = qobject_cast<SqlEditor*>(tabs->widget(1));
        QVERIFY(editor);
        QCOMPARE(editor->text(), sql.document.sql);
        QVERIFY(editor->isModified());
        QSignalSpy persisted(controller, &WorkspaceRecoveryController::persistenceSucceeded);
        tabs->setCurrentIndex(1);
        controller->flush();
        QTRY_VERIFY(persisted.count() >= 1);
        MainWindow restarted(nullptr, path);
        auto* restored = restarted.findChild<WorkspaceRecoveryController*>();
        auto* restoredTabs = restarted.findChild<QTabWidget*>("editorTabs");
        QVERIFY(restored);
        QVERIFY(restoredTabs);
        restored->start();
        QTRY_VERIFY(restored->isReady());
        QCOMPARE(restoredTabs->count(), 2);
        QCOMPARE(restoredTabs->currentIndex(), 1);
        QCOMPARE(restoredTabs->tabText(0), QString("orders"));
        QVERIFY(!restoredTabs->tabIcon(0).isNull());
        QCOMPARE(qobject_cast<ObjectExplorer*>(restoredTabs->widget(0))->paneIndex(),
                 int(object.pane));
        QCOMPARE(qobject_cast<SqlEditor*>(restoredTabs->widget(1))->text(), sql.document.sql);
        QSignalSpy persistedAgain(restored, &WorkspaceRecoveryController::persistenceSucceeded);
        restoredTabs->setCurrentIndex(0);
        restored->flush();
        QTRY_VERIFY(persistedAgain.count() >= 1);
        MainWindow objectActive(nullptr, path);
        auto* finalRecovery = objectActive.findChild<WorkspaceRecoveryController*>();
        auto* finalTabs = objectActive.findChild<QTabWidget*>("editorTabs");
        QVERIFY(finalRecovery);
        QVERIFY(finalTabs);
        finalRecovery->start();
        QTRY_VERIFY(finalRecovery->isReady());
        QCOMPARE(finalTabs->count(), 2);
        QCOMPARE(finalTabs->currentIndex(), 0);
        QCOMPARE(qobject_cast<ObjectExplorer*>(finalTabs->widget(0))->paneIndex(),
                 int(object.pane));
    }

    void aReportedHistoryFailureDoesNotBlockTheNextClose() {
        QTemporaryDir directory;
        const auto path = directory.filePath("metadata.sqlite");
        EngineAdapter adapter(nullptr, path);
        QSignalSpy failed(&adapter, &EngineAdapter::shutdownFailed);
        QSignalSpy ready(&adapter, &EngineAdapter::shutdownReady);
        QStringList kinds;
        connect(&adapter, &EngineAdapter::eventReady, this, [&](const BridgeEvent& event) {
            kinds.append(bridge_detail::fromRust(event.kind));
            if (kinds.last() == "schema")
                adapter.fetchPage(event.id);
        });
        const auto connection = adapter.connectSqlite(path);
        QVERIFY(connection);
        QTRY_VERIFY(kinds.contains("connected"));
        QVERIFY(adapter.execute(*connection,
                                "CREATE TRIGGER refuse_history BEFORE INSERT ON query_history "
                                "BEGIN SELECT RAISE(FAIL, 'refused'); END"));
        QTRY_VERIFY(kinds.contains("query_finished"));
        kinds.clear();
        QVERIFY(adapter.execute(*connection,
                                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) "
                                "SELECT count(*) FROM n"));
        QTRY_VERIFY(kinds.contains("schema"));
        adapter.beginShutdown();
        QTRY_COMPARE(failed.count(), 1);
        QVERIFY(failed.constFirst().constFirst().toString().contains("history was not saved"));
        adapter.beginShutdown();
        QTRY_COMPARE(ready.count(), 1);
        QCOMPARE(failed.count(), 1);
    }
    void anInterruptedReconnectLetsTheUserConnectAgain_data() {
        QTest::addColumn<bool>("closeConnection");
        QTest::newRow("the user clears the connection") << false;
        QTest::newRow("the connection closes early") << true;
    }
    void anInterruptedReconnectLetsTheUserConnectAgain() {
        QFETCH(bool, closeConnection);
        QTcpServer silentServer;
        QVERIFY(silentServer.listen(QHostAddress::LocalHost));
        QTemporaryDir directory;
        const auto path = directory.filePath("metadata.sqlite");
        SavedWorkspaceTab object;
        object.isObject = true;
        object.profileId = "profile:silent";
        object.objectType = "table";
        object.objectId = "pg:relation:42";
        object.label = R"("public"."orders")";
        {
            EngineAdapter adapter(nullptr, path);
            QSignalSpy saved(&adapter, &EngineAdapter::workspaceSaved);
            QVERIFY(adapter.saveWorkspaceTabs({object}, 0, 1));
            QTRY_COMPARE(saved.count(), 1);
        }
        MainWindow window(nullptr, path);
        auto* controller = window.findChild<WorkspaceRecoveryController*>();
        controller->start();
        QTRY_VERIFY(controller->isReady());
        auto* adapter = window.findChild<QueryWorkspace*>()->adapter();
        SavedProfile profile;
        profile.id = "silent";
        profile.name = "Silent server";
        profile.driver = "postgres";
        profile.host = "127.0.0.1";
        profile.port = silentServer.serverPort();
        profile.database = "shop";
        profile.user = "shop";
        profile.tls = "disable";
        adapter->saveProfile(profile, 45);
        auto* connections = window.findChild<choscordb::ConnectionTree*>("savedConnections");
        QTRY_COMPARE(connections->count(), 1);
        auto* explorer = window.findChild<ObjectExplorer*>();
        QVERIFY(explorer);
        auto* reconnect = explorer->findChild<QAction*>("objectReconnect");
        QTRY_COMPARE(reconnect->text(), QString("Reconnect to Silent server…"));
        auto* footer = explorer->findChild<design::StatusLine*>("objectFooter");
        const auto reconnecting = [footer] {
            return footer->accessibleDescription().contains("Reconnecting") &&
                   footer->property("busy").toBool();
        };
        for (int attempt = 0; attempt < 2; ++attempt) {
            reconnect->trigger();
            QVERIFY(reconnecting());
            QTRY_VERIFY(silentServer.hasPendingConnections());
            const std::unique_ptr<QTcpSocket> socket(silentServer.nextPendingConnection());
            if (closeConnection)
                QVERIFY(adapter->disconnectConnection(quint64(attempt) << 32));
            else
                emit connections->itemClicked(connections->connectionItem(0), 0);
            QTRY_VERIFY(!reconnecting());
            QVERIFY(reconnect->isEnabled());
        }
    }
    void savedDataAndErdPanesRestoreInertWithStableValues() {
        for (const auto persistedPane : {quint32(4), quint32(5)}) {
            QTemporaryDir directory;
            const auto path = directory.filePath("pane.sqlite");
            SavedWorkspaceTab object;
            object.isObject = true;
            object.profileId = "profile:missing";
            object.objectType = "table";
            object.objectId = "main.orders";
            object.label = "orders";
            object.pane = persistedPane;
            {
                EngineAdapter adapter(nullptr, path);
                QSignalSpy saved(&adapter, &EngineAdapter::workspaceSaved);
                QVERIFY(adapter.saveWorkspaceTabs({object}, 0, 1));
                QTRY_COMPARE(saved.count(), 1);
            }
            MainWindow window(nullptr, path);
            auto* controller = window.findChild<WorkspaceRecoveryController*>();
            auto* tabs = window.findChild<QTabWidget*>("editorTabs");
            auto* workspace = window.findChild<QueryWorkspace*>();
            QVERIFY(controller);
            QVERIFY(tabs);
            QVERIFY(workspace);
            QSignalSpy reads(workspace->adapter(), &EngineAdapter::objectInspectionReady);
            QSignalSpy failures(workspace->adapter(), &EngineAdapter::objectInspectionFailed);
            controller->start();
            QTRY_VERIFY(controller->isReady());
            QCOMPARE(tabs->count(), 1);
            auto* explorer = qobject_cast<ObjectExplorer*>(tabs->widget(0));
            QVERIFY(explorer);
            QCOMPARE(explorer->paneIndex(), persistedPane == 4 ? 5 : 4);
            QVERIFY(explorer->needsConnection());
            QCOMPARE(controller->snapshotTabs().at(0).pane, persistedPane);
            QCOMPARE(reads.count(), 0);
            QCOMPARE(failures.count(), 0);
        }
    }
    void duplicateObjectTabsRestoreAsSeparateTabs() {
        QTabWidget tabs;
        WorkspaceRecoveryController recovery(&tabs, [] { return new SqlEditor; });
        recovery.setObjectFactory([](const SavedWorkspaceTab&) -> QWidget* { return new QWidget; });
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy errors(&recovery, &WorkspaceRecoveryController::errorOccurred);
        recovery.start();
        SavedWorkspaceTab first;
        first.isObject = true;
        first.profileId = "profile:local";
        first.objectType = "table";
        first.objectId = "main.orders";
        first.label = "orders";
        first.pane = 0;
        SavedWorkspaceTab second = first;
        second.pane = 5;
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {first, second}, 1);
        QCOMPARE(errors.count(), 0);
        QCOMPARE(tabs.count(), 2);
        QCOMPARE(tabs.currentIndex(), 1);
    }

    void restoredViewUsesEyeIconAndOtherKindsKeepTheirIcon() {
        QTabWidget tabs;
        WorkspaceRecoveryController recovery(&tabs, [] { return new SqlEditor; });
        recovery.setObjectFactory([](const SavedWorkspaceTab&) -> QWidget* { return new QWidget; });
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        recovery.start();
        QCOMPARE(restores.count(), 1);
        SavedWorkspaceTab view;
        view.isObject = true;
        view.profileId = "profile:missing";
        view.objectType = "view";
        view.objectId = "main.summary";
        view.label = "summary";
        SavedWorkspaceTab function = view;
        function.objectType = "function";
        function.objectId = "main.calculate";
        function.label = "calculate";
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {view, function}, 0);
        QCOMPARE(tabs.count(), 2);
        const auto color = design::resolvedThemeForWidget(tabs).colors.textSubtle;
        QCOMPARE(tabs.tabIcon(0).pixmap(16, 16).toImage(),
                 design::themedIcon(design::Icon::Eye, color, 16).pixmap(16, 16).toImage());
        QCOMPARE(tabs.tabIcon(1).pixmap(16, 16).toImage(),
                 design::themedIcon(design::Icon::File, color, 16).pixmap(16, 16).toImage());
    }

    void pendingFileReadDefersCloseUntilLatestBufferCanBeSaved() {
        QTemporaryDir dir;
        QFile file(dir.filePath("pending.sql"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("SELECT 'loaded';");
        file.close();
        auto* pool = QThreadPool::globalInstance();
        pool->waitForDone();
        const int previous = pool->maxThreadCount();
        pool->setMaxThreadCount(1);
        QSemaphore started, release;
        auto blocker = QtConcurrent::run([&] {
            started.release();
            release.acquire();
        });
        auto cleanup = qScopeGuard([&] {
            release.release();
            blocker.waitForFinished();
            pool->waitForDone();
            pool->setMaxThreadCount(previous);
        });
        QVERIFY(started.tryAcquire(1, 5000));
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        QSignalSpy errors(&recovery, &WorkspaceRecoveryController::errorOccurred);
        recovery.start();
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {sqlTab("pending")}, 0);
        auto* editor = qobject_cast<SqlEditor*>(tabs.widget(0));
        editor->openFile(file.fileName());
        QVERIFY(editor->isIoBusy());
        recovery.requestClose();
        QCoreApplication::processEvents();
        QCOMPARE(saves.count(), 0);
        QCOMPARE(errors.count(), 0);
        release.release();
        QTRY_COMPARE(saves.count(), 1);
        const auto documents =
            documentsOf(qvariant_cast<QList<SavedWorkspaceTab>>(saves.at(0).at(0)));
        QCOMPARE(documents.at(0).sql, QString("SELECT 'loaded';"));
        QCOMPARE(documents.at(0).filePath, file.fileName());
        QVERIFY(!documents.at(0).modified);
    }
    void closeDuringStartupWaitsWithoutPrematureError() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        QSignalSpy errors(&recovery, &WorkspaceRecoveryController::errorOccurred);
        QSignalSpy closed(&recovery, &WorkspaceRecoveryController::closeReady);
        recovery.start();
        recovery.requestClose();
        QCOMPARE(errors.count(), 0);
        QCOMPARE(closed.count(), 0);
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {sqlTab("startup")}, 0);
        QVERIFY(!tabs.isEnabled());
        QCOMPARE(saves.count(), 1);
        recovery.saved(saves.at(0).at(2).toULongLong());
        QTRY_COMPARE(closed.count(), 1);
    }
    void invalidRestoreIsAtomicAndCancelledCloseDoesNotEmitReady() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        auto* original = add();
        original->setText("original");
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        QSignalSpy closed(&recovery, &WorkspaceRecoveryController::closeReady);
        QSignalSpy errors(&recovery, &WorkspaceRecoveryController::errorOccurred);
        recovery.start();
        recovery.failed(restores.at(0).at(0).toULongLong(), "Saved SQL tab is invalid.");
        QCOMPARE(errors.count(), 1);
        QCOMPARE(tabs.widget(0), original);
        QCOMPARE(original->text(), QString("original"));
        recovery.retry();
        recovery.restoredTabs(restores.at(1).at(0).toULongLong(), {sqlTab("valid")}, 0);
        recovery.requestClose();
        QCOMPARE(saves.count(), 1);
        recovery.saved(saves.at(0).at(2).toULongLong());
        recovery.cancelClose();
        QCoreApplication::processEvents();
        QCOMPARE(closed.count(), 0);
        QVERIFY(tabs.isEnabled());
    }
    void restoresDisconnectedUnicodeAndCoalescesSaves() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        QSignalSpy closed(&recovery, &WorkspaceRecoveryController::closeReady);
        recovery.start();
        QCOMPARE(restores.count(), 1);
        QVERIFY(!tabs.isEnabled());
        const auto token = restores.at(0).at(0).toULongLong();
        SavedEditorDocument doc;
        doc.id = "stable";
        doc.title = "Recovered";
        doc.sql = QString::fromUtf8("SELECT 'é';");
        doc.filePath = "/does/not/exist.sql";
        doc.profileId = "saved-profile";
        doc.cursorOffset = 10;
        doc.selectionAnchor = 8;
        doc.modified = true;
        auto second = doc;
        second.id = "second";
        second.title = "Second";
        second.sql = "SELECT 2;";
        second.cursorOffset = 0;
        second.selectionAnchor = 0;
        recovery.restoredTabs(token, {sqlTab(doc), sqlTab(second)}, 0);
        QVERIFY(tabs.isEnabled());
        auto* e = qobject_cast<SqlEditor*>(tabs.widget(0));
        QCOMPARE(e->text(), doc.sql);
        QCOMPARE(e->filePath(), doc.filePath);
        QVERIFY(e->isModified());
        const auto snapshot = documentsOf(recovery.snapshotTabs());
        QCOMPARE(snapshot.size(), 2);
        QCOMPARE(snapshot.at(0).id, doc.id);
        QCOMPARE(snapshot.at(1).id, second.id);
        QCOMPARE(snapshot.at(0).selectionAnchor, quint64(8));
        e->append(" -- edit");
        recovery.flush();
        QCOMPARE(saves.count(), 1);
        e->append(" more");
        recovery.flush();
        QCOMPARE(saves.count(), 1);
        recovery.requestClose();
        QCOMPARE(closed.count(), 0);
        recovery.saved(saves.at(0).at(2).toULongLong());
        QTRY_COMPARE(saves.count(), 2);
        auto pending = documentsOf(qvariant_cast<QList<SavedWorkspaceTab>>(saves.at(1).at(0)));
        QVERIFY(pending.at(0).sql.endsWith(" more"));
        recovery.saved(saves.at(1).at(2).toULongLong());
        QTRY_COMPARE(closed.count(), 1);
    }
    void laterSavesSendOnlyChangedSqlAndRetrySendsAll() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        const auto sent = [&saves] {
            return documentsOf(qvariant_cast<QList<SavedWorkspaceTab>>(saves.last().at(0)));
        };
        const auto acknowledge = [&] { recovery.saved(saves.last().at(2).toULongLong()); };
        recovery.start();
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {sqlTab("a"), sqlTab("b")}, 0);
        auto* first = qobject_cast<SqlEditor*>(tabs.widget(0));
        auto* second = qobject_cast<SqlEditor*>(tabs.widget(1));
        first->setText("SELECT 1;");
        second->setText("SELECT 2;");
        recovery.flush();
        QCOMPARE(sent().at(0).sql, QString("SELECT 1;"));
        QCOMPARE(sent().at(1).sql, QString("SELECT 2;"));
        acknowledge();

        first->append(" -- edit");
        recovery.flush();
        QCOMPARE(saves.count(), 2);
        QCOMPARE(sent().at(0).sql, QString("SELECT 1; -- edit"));
        QVERIFY(!sent().at(0).sqlStored);
        QVERIFY(sent().at(1).sqlStored);
        QVERIFY(sent().at(1).sql.isEmpty());

        second->append(" -- during save");
        acknowledge();
        QTRY_COMPARE(saves.count(), 3);
        QVERIFY(sent().at(0).sqlStored);
        QCOMPARE(sent().at(1).sql, QString("SELECT 2; -- during save"));

        recovery.failed(saves.last().at(2).toULongLong(), "Disk full");
        recovery.retry();
        QCOMPARE(saves.count(), 4);
        QCOMPARE(sent().at(0).sql, QString("SELECT 1; -- edit"));
        QCOMPARE(sent().at(1).sql, QString("SELECT 2; -- during save"));
    }
    void failurePreservesSnapshotAndCloseWaitsForLatestAcknowledgement() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        QSignalSpy closed(&recovery, &WorkspaceRecoveryController::closeReady);
        recovery.start();
        auto first = restores.at(0).at(0).toULongLong();
        recovery.failed(first, "Storage unavailable");
        recovery.flush();
        QCOMPARE(saves.count(), 0);
        QVERIFY(!tabs.isEnabled());
        recovery.retry();
        QCOMPARE(restores.count(), 2);
        recovery.restoredTabs(first, {sqlTab("stale")}, 0);
        QVERIFY(!tabs.isEnabled());
        recovery.restoredTabs(restores.at(1).at(0).toULongLong(), {sqlTab("current")}, 0);
        QVERIFY(tabs.isEnabled());
        qobject_cast<SqlEditor*>(tabs.widget(0))->setText("SELECT 1;");
        recovery.requestClose();
        QVERIFY(!tabs.isEnabled());
        QCOMPARE(closed.count(), 0);
        QCOMPARE(saves.count(), 1);
        recovery.failed(saves.at(0).at(2).toULongLong(), "Disk full");
        QCOMPARE(closed.count(), 0);
        recovery.retry();
        QCOMPARE(saves.count(), 2);
        recovery.saved(saves.at(0).at(2).toULongLong());
        QCOMPARE(closed.count(), 0);
        recovery.saved(saves.at(1).at(2).toULongLong());
        QTRY_COMPARE(closed.count(), 1);
    }
    void autosaveContinuesWhenACloseIsCancelledAfterAFailedSave() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        recovery.start();
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {sqlTab("a")}, 0);
        auto* editor = qobject_cast<SqlEditor*>(tabs.widget(0));
        editor->setText("SELECT 1;");
        recovery.requestClose();
        QCOMPARE(saves.count(), 1);
        recovery.failed(saves.at(0).at(2).toULongLong(), "Disk full");
        recovery.cancelClose();
        QVERIFY(tabs.isEnabled());
        editor->append(" -- later");
        QTRY_COMPARE(saves.count(), 2);
        const auto sent = documentsOf(qvariant_cast<QList<SavedWorkspaceTab>>(saves.at(1).at(0)));
        QCOMPARE(sent.at(0).sql, QString("SELECT 1; -- later"));
    }
    void anEditAfterAFailedSaveIsSaved() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        recovery.start();
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {sqlTab("a")}, 0);
        auto* editor = qobject_cast<SqlEditor*>(tabs.widget(0));
        editor->setText("SELECT 1;");
        QTRY_COMPARE(saves.count(), 1);
        recovery.failed(saves.at(0).at(2).toULongLong(), "Disk full");
        editor->append(" -- later");
        QTRY_COMPARE(saves.count(), 2);
    }
    void aFailedRestoreStaysReportedWhenACloseIsCancelled() {
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy errors(&recovery, &WorkspaceRecoveryController::errorOccurred);
        recovery.start();
        recovery.failed(restores.at(0).at(0).toULongLong(), "Storage unavailable");
        recovery.requestClose();
        QCOMPARE(errors.count(), 2);
        QCOMPARE(errors.at(1).at(1).toBool(), true);
        recovery.cancelClose();
        QCOMPARE(errors.count(), 3);
        QCOMPARE(errors.at(2).at(1).toBool(), false);
        QVERIFY(!recovery.isReady());
        recovery.retry();
        QCOMPARE(restores.count(), 2);
    }
    void closeWaitsForAFileThatIsStillWritten() {
        QTemporaryDir dir;
        auto* pool = QThreadPool::globalInstance();
        pool->waitForDone();
        const int previous = pool->maxThreadCount();
        pool->setMaxThreadCount(1);
        QSemaphore started, release;
        auto blocker = QtConcurrent::run([&] {
            started.release();
            release.acquire();
        });
        auto cleanup = qScopeGuard([&] {
            release.release();
            blocker.waitForFinished();
            pool->waitForDone();
            pool->setMaxThreadCount(previous);
        });
        QVERIFY(started.tryAcquire(1, 5000));
        QTabWidget tabs;
        auto add = [&] {
            auto* e = new SqlEditor;
            tabs.addTab(e, "Untitled");
            return e;
        };
        add();
        WorkspaceRecoveryController recovery(&tabs, add);
        QSignalSpy restores(&recovery, &WorkspaceRecoveryController::restoreTabsRequested);
        QSignalSpy saves(&recovery, &WorkspaceRecoveryController::saveTabsRequested);
        QSignalSpy closed(&recovery, &WorkspaceRecoveryController::closeReady);
        recovery.start();
        recovery.restoredTabs(restores.at(0).at(0).toULongLong(), {sqlTab("a")}, 0);
        auto* editor = qobject_cast<SqlEditor*>(tabs.widget(0));
        editor->setText("SELECT 1;");
        recovery.flush();
        QCOMPARE(saves.count(), 1);
        const auto path = dir.filePath("written.sql");
        editor->saveFile(path);
        recovery.requestClose();
        recovery.saved(saves.at(0).at(2).toULongLong());
        for (int i = 0; i < 5; ++i)
            QCoreApplication::processEvents();
        QVERIFY(editor->isIoBusy());
        QCOMPARE(closed.count(), 0);
        release.release();
        QTRY_VERIFY(!editor->isIoBusy());
        while (closed.count() == 0) {
            const auto count = saves.count();
            QTRY_VERIFY(closed.count() == 1 || saves.count() >= count);
            if (closed.count() == 0)
                recovery.saved(saves.last().at(2).toULongLong());
            QCoreApplication::processEvents();
        }
        QFile written(path);
        QVERIFY(written.open(QIODevice::ReadOnly));
        QCOMPARE(written.readAll(), QByteArray("SELECT 1;"));
    }
};
QTEST_MAIN(RecoveryTest)
#include "recovery_test.moc"
