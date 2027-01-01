#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QComboBox>
#include <QDir>
#include <QFile>
#include <QLabel>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QtTest>
namespace {
struct Fixture {
    QWidget window;
    QAction run, runAll, cancel, newConnection;
    QPushButton next, previous, exportResult;
    QLabel summary;
    QPlainTextEdit messages;
    QTableView grid;
    choscordb::SqlEditor editor;
    choscordb::QueryWorkspace workspace{{&run,
                                         &runAll,
                                         &cancel,
                                         &newConnection,
                                         &next,
                                         &summary,
                                         &messages,
                                         &grid,
                                         [this] { return &editor; },
                                         &window,
                                         &previous,
                                         &exportResult,
                                         {}},
                                        &window};
    Fixture() {
        window.resize(960, 640);
        window.show();
    }
};
struct TwoEditorFixture {
    QWidget window;
    QAction run, runAll, cancel, newConnection;
    QPushButton next, previous, exportResult;
    QLabel summary;
    QPlainTextEdit messages;
    QTableView grid;
    choscordb::SqlEditor first, second;
    choscordb::SqlEditor* current = &first;
    choscordb::QueryWorkspace workspace{{&run,
                                         &runAll,
                                         &cancel,
                                         &newConnection,
                                         &next,
                                         &summary,
                                         &messages,
                                         &grid,
                                         [this] { return current; },
                                         &window,
                                         &previous,
                                         &exportResult,
                                         {}},
                                        &window};
    TwoEditorFixture() {
        window.resize(960, 640);
        window.show();
    }
    void show(choscordb::SqlEditor* editor) {
        current = editor;
        workspace.documentChanged();
    }
    void runSql(const QString& sql) {
        current->setText(sql);
        current->SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        run.trigger();
        QTRY_VERIFY(run.isEnabled());
    }
};
void answer(QObject* context, bool accept, bool* rollbackNotice = nullptr) {
    QTimer::singleShot(0, context, [accept, rollbackNotice] {
        auto* box =
            qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
        QVERIFY(box);
        QCOMPARE(box->textFormat(), Qt::PlainText);
        if (rollbackNotice)
            *rollbackNotice = box->text().contains("roll", Qt::CaseInsensitive);
        if (accept) {
            for (auto* button : box->buttons())
                if (destructiveConfirmation(button)) {
                    button->click();
                    return;
                }
        }
        box->button(QMessageBox::Cancel)->click();
    });
}
}
class DisconnectWorkspaceTest : public QObject {
    Q_OBJECT
  private slots:
    void anEarlierResultTabIsIdleAfterARunInAnotherTab() {
        TwoEditorFixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        QTRY_VERIFY(f.run.isEnabled());
        f.second.setConnectionTarget(f.first.connectionTarget(), QStringLiteral(":memory:"));
        f.runSql("SELECT 1");
        QTRY_COMPARE(f.grid.model()->rowCount(), 1);
        f.show(&f.second);
        f.runSql("SELECT 2");
        QTRY_COMPARE(f.grid.model()->rowCount(), 1);
        f.show(&f.first);
        const auto& idle = choscordb::EngineAdapter::queryPresentation(choscordb::QueryState::Idle);
        QVERIFY2(f.summary.toolTip().contains(idle.message), qPrintable(f.summary.toolTip()));
    }
    void aNewTableIsAnnouncedAndAnotherConnectionLeavesTheStatus() {
        Fixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        QSignalSpy changed(&f.workspace, &choscordb::QueryWorkspace::objectsChanged);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const auto run = [&f](const QString& sql) {
            f.editor.setText(sql);
            f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
            f.run.trigger();
            QTRY_VERIFY(f.run.isEnabled());
        };
        QTRY_VERIFY(f.run.isEnabled());
        run("SELECT 1");
        QTRY_COMPARE(f.grid.model()->rowCount(), 1);
        QCOMPARE(changed.count(), 0);
        run("CREATE TABLE made(id INTEGER)");
        QTRY_COMPARE(changed.count(), 1);
        QCOMPARE(changed.first().first(), connected.first().first());
        const auto first = connected.first().first().toULongLong();
        QVERIFY(f.workspace.adapter()->disconnectConnection(first));
        QTRY_COMPARE(f.workspace.liveConnections().size(), 0);
        const auto status = f.summary.text();
        f.workspace.connectSqlite(":memory:");
        QCOMPARE(f.summary.text(), status);
        QTRY_COMPARE(connected.count(), 2);
        QCOMPARE(f.summary.text(), status);
    }
    void suspendedResultRequiresCloseConfirmation() {
        Fixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        QTRY_VERIFY(f.run.isEnabled());
        f.editor.setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                         "x<1001) SELECT x FROM n");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        f.run.trigger();
        QTRY_COMPARE_WITH_TIMEOUT(f.grid.model()->rowCount(), 1000, 30000);
        QTRY_VERIFY(f.run.isEnabled());
        answer(&f.window, false);
        QVERIFY(!f.workspace.confirmShutdown());
        QCOMPARE(f.workspace.liveConnections().size(), 1);
        QCOMPARE(f.grid.model()->rowCount(), 1000);
        f.next.click();
        QTRY_COMPARE(f.grid.model()->rowCount(), 1);
        f.previous.click();
        QTRY_COMPARE(f.grid.model()->rowCount(), 1000);
        answer(&f.window, false);
        QVERIFY(f.workspace.confirmShutdown());
    }
    void transactionCancelPreservesWriteAndAcceptanceRollsItBack() {
        QTemporaryDir directory;
        const auto path = directory.filePath("transaction.sqlite");
        Fixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        int finished = 0;
        connect(f.workspace.adapter(), &choscordb::EngineAdapter::eventReady, &f.window,
                [&](const choscordb::BridgeEvent& event) {
                    if (QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size())) ==
                        "query_finished")
                        ++finished;
                });
        f.workspace.connectSqlite(path);
        QTRY_COMPARE(connected.count(), 1);
        const auto id = connected.first().at(0).toULongLong();
        auto setup = f.workspace.adapter()->execute(id, "CREATE TABLE work(value INTEGER)");
        QVERIFY(setup);
        f.workspace.adapter()->fetchPage(*setup);
        QTRY_COMPARE(finished, 1);
        f.workspace.adapter()->releaseQuery(*setup);
        f.editor.setText("BEGIN");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        QTRY_VERIFY(f.run.isEnabled());
        f.run.trigger();
        QTRY_COMPARE(finished, 2);
        QTRY_VERIFY(f.workspace.activeTransaction(id));
        f.editor.setText("INSERT INTO work VALUES (7)");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        f.run.trigger();
        QTRY_COMPARE(finished, 3);
        answer(&f.window, false);
        f.workspace.disconnectConnection(id);
        QCOMPARE(f.workspace.liveConnections().size(), 1);
        f.editor.setText("SELECT count(*) FROM work");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        f.run.trigger();
        QTRY_COMPARE(finished, 4);
        QTRY_COMPARE(f.grid.model()->index(0, 0).data().toString(), QString("1"));
        QTimer::singleShot(0, &f.window, [&] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            QVERIFY(box);
            QVERIFY(box->defaultButton() == box->button(QMessageBox::Cancel));
            f.workspace.disconnectConnection(id);
            for (auto* button : box->buttons())
                if (destructiveConfirmation(button)) {
                    QVERIFY(button->text().contains("Roll back"));
                    button->click();
                    return;
                }
            QFAIL("missing disconnect action");
        });
        const auto buffer = f.editor.text();
        f.workspace.disconnectConnection(id);
        f.workspace.disconnectConnection(id);
        QTRY_COMPARE(f.workspace.liveConnections().size(), 0);
        QCOMPARE(f.editor.text(), buffer);
        f.workspace.connectSqlite(path);
        QTRY_COMPARE(connected.count(), 2);
        QVERIFY(!f.workspace.liveConnectionLabel(f.editor.connectionTarget().value_or(0)));
        QVERIFY(!f.run.isEnabled());
        QVERIFY(
            f.workspace.changeDocumentConnection(&f.editor, connected.last().at(0).toULongLong()));
        QTRY_VERIFY(f.run.isEnabled());
        f.editor.setText("SELECT count(*) FROM work");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        f.run.trigger();
        QTRY_COMPARE(finished, 5);
        QTRY_COMPARE(f.grid.model()->index(0, 0).data().toString(), QString("0"));
    }
    void activeWorkShowsCancellationAndDisconnects() {
        Fixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const auto id = connected.first().at(0).toULongLong();
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 2);
        const auto other = connected.last().at(0).toULongLong();
        QVERIFY(f.workspace.changeDocumentConnection(&f.editor, id));
        int schemas = 0;
        connect(f.workspace.adapter(), &choscordb::EngineAdapter::eventReady, &f.window,
                [&](const choscordb::BridgeEvent& event) {
                    if (QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size())) ==
                        "schema")
                        ++schemas;
                });
        f.editor.setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                         "x<100000000) SELECT sum(x) FROM n");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        QTRY_VERIFY(f.run.isEnabled());
        f.run.trigger();
        QTRY_COMPARE(schemas, 1);
        QTRY_VERIFY(f.cancel.isEnabled());
        QTimer::singleShot(0, &f.window, [&] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            QVERIFY(box);
            QVERIFY(box->text().contains("cancel", Qt::CaseInsensitive));
            for (auto* button : box->buttons())
                if (destructiveConfirmation(button)) {
                    button->click();
                    return;
                }
        });
        f.workspace.disconnectConnection(id);
        QVERIFY(f.workspace.navigationAllowed());
        QVERIFY(f.workspace.changeDocumentConnection(&f.editor, other));
        QVERIFY(f.run.isEnabled());
        f.editor.setText("SELECT 7");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        f.run.trigger();
        QTRY_COMPARE(f.workspace.liveConnections().size(), 1);
        QTRY_COMPARE(f.grid.model()->rowCount(), 1);
        QCOMPARE(f.grid.model()->index(0, 0).data().toString(), QString("7"));
    }
    void activeExportDisconnectCancelsAndRemovesTemporaryOutput() {
        Fixture f;
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const auto id = connected.first().at(0).toULongLong();
        f.editor.setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                         "x<1000000) SELECT x FROM n");
        f.editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        QTRY_VERIFY(f.run.isEnabled());
        f.run.trigger();
        QTRY_COMPARE_WITH_TIMEOUT(f.grid.model()->rowCount(), 1000, 30000);
        QTRY_VERIFY(f.exportResult.isEnabled());
        f.exportResult.click();
        auto* dialog = f.window.findChild<choscordb::ExportDialog*>("exportDialog");
        QVERIFY(dialog);
        int failedExports = 0;
        int completedExports = 0;
        int exportProgress = 0;
        connect(
            f.workspace.adapter(), &choscordb::EngineAdapter::eventReady, &f.window,
            [&](const choscordb::BridgeEvent& event) {
                const auto kind =
                    QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size()));
                if (kind == "export_progress" && event.exported_rows > 0)
                    ++exportProgress;
                if (kind == "export_failed")
                    ++failedExports;
                if (kind == "export_finished")
                    ++completedExports;
            },
            Qt::DirectConnection);
        const auto destination = directory.filePath("rows.csv");
        dialog->startExportToDialect(destination, "csv", {}, "sqlite");
        QTRY_VERIFY(dialog->isRunning());
        QTRY_VERIFY(exportProgress > 0);
        QTimer::singleShot(0, &f.window, [&] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            QVERIFY(box);
            QVERIFY(box->text().contains("export", Qt::CaseInsensitive));
            QVERIFY(box->text().contains("cancel", Qt::CaseInsensitive));
            for (auto* button : box->buttons())
                if (destructiveConfirmation(button)) {
                    button->click();
                    return;
                }
            QFAIL("missing disconnect action");
        });
        f.workspace.disconnectConnection(id);
        QTRY_COMPARE(f.workspace.liveConnections().size(), 0);
        QTRY_COMPARE(failedExports, 1);
        QCOMPARE(completedExports, 0);
        QTRY_VERIFY(!dialog->isRunning());
        QTRY_VERIFY(!dialog->isVisible());
        QVERIFY(!QFile::exists(destination));
        QTRY_VERIFY(QDir(directory.path())
                        .entryList(QDir::Files | QDir::Hidden | QDir::NoDotAndDotDot)
                        .isEmpty());
    }
    void targetRemovedDuringConfirmationIsRevalidatedBeforeSubmission() {
        Fixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        QSignalSpy failures(f.workspace.adapter(), &choscordb::EngineAdapter::commandFailed);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const auto id = connected.first().at(0).toULongLong();
        QTimer::singleShot(0, &f.window, [&] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            QVERIFY(box);
            QVERIFY(f.workspace.adapter()->disconnectConnection(id));
            QTRY_COMPARE(f.workspace.liveConnections().size(), 0);
            for (auto* button : box->buttons())
                if (destructiveConfirmation(button)) {
                    button->click();
                    return;
                }
            QFAIL("missing disconnect action");
        });
        f.workspace.disconnectConnection(id);
        QCOMPARE(f.workspace.liveConnections().size(), 0);
        QCOMPARE(failures.count(), 0);
    }
    void cancelThenDisconnectUnselectedSessionPreservesEditor() {
        Fixture f;
        QSignalSpy connected(&f.workspace, &choscordb::QueryWorkspace::connectionReady);
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const auto first = connected.at(0).at(0).toULongLong();
        f.workspace.connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 2);
        QVERIFY(
            f.workspace.changeDocumentConnection(&f.editor, connected.last().at(0).toULongLong()));
        const auto second = connected.at(1).at(0).toULongLong();
        f.editor.setText("-- untouched draft");
        bool warning = false;
        answer(&f.window, false, &warning);
        f.workspace.disconnectConnection(first);
        QVERIFY(warning);
        QCOMPARE(f.workspace.liveConnections().size(), 2);
        QCOMPARE(f.editor.connectionTarget().value_or(0), second);
        answer(&f.window, true);
        f.workspace.disconnectConnection(first);
        QTRY_COMPARE(f.workspace.liveConnections().size(), 1);
        QCOMPARE(f.editor.connectionTarget().value_or(0), second);
        QCOMPARE(f.editor.text(), QString("-- untouched draft"));
        f.workspace.disconnectConnection(first);
        QCOMPARE(f.workspace.liveConnections().size(), 1);
    }
};
QTEST_MAIN(DisconnectWorkspaceTest)
#include "disconnect_workspace_test.moc"
