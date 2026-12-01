#pragma once

#include "confirmation_checks.h"
#include "design_system/dialog_presentation/dialog_presentation.h"

#include "app/appearance_controller.h"
#include "app/application_data.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "app/updater.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/field/field.h"
#include "models/history_model.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/history_dock/history_dock.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QCheckBox>
#include <QClipboard>
#include <QComboBox>
#include <QDialog>
#include <QDialogButtonBox>
#include <QDir>
#include <QEventLoop>
#include <QFile>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollBar>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QtTest>

struct WorkspaceFixture {
    QWidget parent;
    QAction run, runAll, cancel, newConnection;
    QPushButton next, previous, exportResult;
    QPushButton addRow, deleteRows, setNull, applyEdits, discardEdits;
    QLabel summary;
    QPlainTextEdit messages;
    QTableView grid;
    QTabBar statementResults;
    choscordb::SqlEditor editor;
    choscordb::QueryWorkspace workspace;
    explicit WorkspaceFixture(bool editing = false)
        : workspace({&run,
                     &runAll,
                     &cancel,
                     &newConnection,
                     &next,
                     &summary,
                     &messages,
                     &grid,
                     [this] { return &editor; },
                     &parent,
                     &previous,
                     &exportResult,
                     {},
                     nullptr,
                     false,
                     editing ? &addRow : nullptr,
                     editing ? &deleteRows : nullptr,
                     editing ? &setNull : nullptr,
                     editing ? &applyEdits : nullptr,
                     editing ? &discardEdits : nullptr,
                     {},
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     nullptr,
                     &statementResults}) {
        parent.resize(960, 640);
        parent.show();
        workspace.connectSqlite(":memory:");
    }
    void connectMysqlLive() {
        QTRY_COMPARE(workspace.liveConnections().size(), 1);
        newConnection.trigger();
        auto* dialog = parent.findChild<choscordb::ProfileDialog*>("profileDialog");
        QVERIFY(dialog);
        auto* save = dialog->findChild<QPushButton*>("profileSave");
        auto* password = dialog->findChild<QLineEdit*>("profilePassword");
        auto* connect = dialog->findChild<QPushButton*>("profileConnect");
        QVERIFY(save && password && connect);
        QTRY_VERIFY(save->isEnabled());
        choscordb::SavedProfile profile;
        profile.id = "mysql-live-workspace";
        profile.name = "MySQL integration";
        profile.driver = "mysql";
        profile.host = "127.0.0.1";
        profile.port = qEnvironmentVariable("CHOSCORDB_MYSQL_PORT", "33306").toUShort();
        profile.database = "choscordb_test";
        profile.user = "root";
        profile.tls = "disable";
        dialog->saveDraft(profile);
        QTRY_VERIFY(save->isEnabled());
        password->setText("choscordb-test-password");
        password->setModified(true);
        connect->click();
        QTRY_COMPARE(workspace.liveConnections().size(), 2);
        QVERIFY(workspace.changeDocumentConnection(&editor, workspace.liveConnections().at(1).id));
        QTRY_VERIFY(run.isEnabled());
        QCOMPARE(workspace.driverForConnection(editor.connectionTarget().value_or(0)),
                 QString("mysql"));
    }
    void runConfirmedSql() {
        QTimer confirm;
        QObject::connect(&confirm, &QTimer::timeout, &parent, [] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            if (box && box->windowTitle() == "Run statement?") {
                if (auto* yes = confirmationAction(box))
                    yes->click();
            }
        });
        QSignalSpy submitted(&workspace, &choscordb::QueryWorkspace::executionStateChanged);
        confirm.start(10);
        run.trigger();
        QTRY_VERIFY(!submitted.isEmpty());
    }
    void execute(const QString& sql) {
        QTRY_VERIFY(run.isEnabled());
        QVERIFY2(
            !choscordb::EngineAdapter::executionRange(sql, 0, 0, 0, choscordb::RunScope::Current)
                 .confirmation,
            "Test SQL must not trigger confirmation");
        editor.setText(sql);
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        run.trigger();
    }
};
