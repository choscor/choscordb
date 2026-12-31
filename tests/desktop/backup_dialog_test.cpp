#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/navigator_controller.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "models/navigator_model.h"
#include "toast_checks.h"
#include "widgets/backup_dialog/backup_dialog.h"
#include <QAction>
#include <QCheckBox>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QMenuBar>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTabWidget>
#include <QTemporaryDir>
#include <QtTest>
#include <vector>

class BackupDialogTest : public QObject {
    Q_OBJECT
    static choscordb::QueryWorkspace* connectSqlite(choscordb::MainWindow& window,
                                                    const QString& path) {
        window.show();
        if (!QTest::qWaitFor([&] {
                return window.findChild<choscordb::AppearanceController*>()->isReady() &&
                       window.findChild<QAction*>("newQuery")->isEnabled();
            }))
            return nullptr;
        window.findChild<QAction*>("newQuery")->trigger();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(path);
        if (!QTest::qWaitFor([&] {
                return connected.count() == 1 && workspace->selectedConnection().has_value();
            }))
            return nullptr;
        return workspace;
    }
    static choscordb::BackupDialog* openDialog(choscordb::MainWindow& window, const char* action) {
        window.findChild<QAction*>(action)->trigger();
        choscordb::BackupDialog* dialog = nullptr;
        const bool shown = QTest::qWaitFor([&] {
            dialog = window.findChild<choscordb::BackupDialog*>();
            return dialog && dialog->isVisible();
        });
        return shown ? dialog : nullptr;
    }
    static QString status(QWidget* dialog) {
        return dialog->findChild<choscordb::design::StatusLine*>("backupStatusLine")
            ->findChild<QLabel*>()
            ->text();
    }

    static bool shows(QAbstractItemModel* model, const QString& name) {
        std::vector<QModelIndex> pending{QModelIndex()};
        while (!pending.empty()) {
            const auto parent = pending.back();
            pending.pop_back();
            if (model->canFetchMore(parent))
                model->fetchMore(parent);
            for (int row = 0; row < model->rowCount(parent); ++row) {
                const auto child = model->index(row, 0, parent);
                if (child.data().toString() == name)
                    return true;
                pending.push_back(child);
            }
        }
        return false;
    }
    static bool execute(choscordb::MainWindow& window, const QString& sql) {
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        auto* adapter = workspace->adapter();
        bool finished = false;
        const auto watch = connect(adapter, &choscordb::EngineAdapter::eventReady, adapter,
                                   [&finished](const choscordb::BridgeEvent& event) {
                                       finished |= event.kind == "query_finished";
                                   });
        const auto query = adapter->execute(workspace->selectedConnection().value_or(0), sql);
        if (!query)
            return false;
        adapter->fetchPage(*query);
        const bool done = QTest::qWaitFor([&finished] { return finished; });
        disconnect(watch);
        adapter->releaseQuery(*query);
        return done;
    }

  private slots:
    void init() { QTest::failOnWarning(QRegularExpression("QObject::connect")); }
    void backupCopiesASqliteDatabaseAndShowsTheCommand() {
        QTemporaryDir folder;
        QFile file(folder.filePath("main.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(connectSqlite(window, folder.filePath("main.sqlite")));
        auto* dialog = openDialog(window, "backupDatabase");
        QVERIFY(dialog);
        QVERIFY(!dialog->findChild<QLineEdit*>("backupToolFolder")->isVisibleTo(dialog));
        QVERIFY(dialog->findChildren<QCheckBox*>().isEmpty());
        const auto target = folder.filePath("copy.sqlite");
        dialog->findChild<QLineEdit*>("backupPath")->setText(target);
        auto* output = dialog->findChild<QPlainTextEdit*>("backupOutput");
        QString shown;
        connect(output, &QPlainTextEdit::textChanged, output,
                [&shown, output] { shown = output->toPlainText(); });
        QPointer<choscordb::BackupDialog> alive(dialog);
        dialog->findChild<QPushButton*>("backupStart")->click();
        QTRY_VERIFY(alive.isNull());
        QVERIFY2(shown.startsWith("VACUUM INTO '"), qPrintable(shown));
        QVERIFY(QFileInfo(target).isFile());
    }
    void theResultTakesTheUsualToastPlaceWhenTheDialogCloses() {
        QTemporaryDir folder;
        QFile file(folder.filePath("main.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(connectSqlite(window, folder.filePath("main.sqlite")));
        window.resize(960, 600);
        QPointer<choscordb::BackupDialog> dialog(openDialog(window, "backupDatabase"));
        QVERIFY(dialog);
        dialog->findChild<QLineEdit*>("backupPath")->setText(folder.filePath("copy.sqlite"));
        dialog->findChild<QPushButton*>("backupStart")->click();
        QTRY_VERIFY(dialog.isNull());
        QVERIFY(toastMessage(&window).startsWith("Backup complete"));
        auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
        const int bottom = toast->geometry().bottom();
        QVERIFY(dismissToast(&window));
        toast->showToast("Saved", {}, choscordb::ToastVariant::Success);
        QCOMPARE(bottom, toast->geometry().bottom());
    }
    void theFocusReturnsToTheEditorAfterTheDialog() {
        QTemporaryDir folder;
        QFile file(folder.filePath("main.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(connectSqlite(window, folder.filePath("main.sqlite")));
        auto* editor = window.findChild<QTabWidget*>("editorTabs")->currentWidget();
        window.activateWindow();
        for (const auto& [menu, action] : {std::pair{"databaseMenu", "backupDatabase"},
                                           {"databaseMenu", "restoreDatabase"},
                                           {"databaseMenu", "searchData"},
                                           {"helpMenu", "exportDiagnostics"},
                                           {"queryMenu", "runSqlFile"}}) {
            editor->setFocus();
            QCOMPARE(window.focusWidget(), editor);
            auto* list = window.findChild<QMenu*>(menu);
            QVERIFY2(list, menu);
            auto* bar = window.menuBar();
            QTest::mouseClick(bar, Qt::LeftButton, Qt::NoModifier,
                              bar->actionGeometry(list->menuAction()).center());
            QTRY_VERIFY(list->isVisible());
            auto* command = window.findChild<QAction*>(action);
            QTest::mouseClick(list, Qt::LeftButton, Qt::NoModifier,
                              list->actionGeometry(command).center());
            QTRY_VERIFY2(choscordb::design::DialogPresentation::activeDialog(&window), action);
            auto* dialog = choscordb::design::DialogPresentation::activeDialog(&window);
            QVERIFY(dialog->isAncestorOf(window.focusWidget()));
            dialog->reject();
            QVERIFY2(window.focusWidget() == editor,
                     qPrintable(QString("%1 left the focus on %2")
                                    .arg(action, window.focusWidget()->objectName())));
        }
    }
    void aRefusedFileChangesNothingAndLeavesNoCopy() {
        QTemporaryDir folder;
        QFile file(folder.filePath("main.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(connectSqlite(window, folder.filePath("main.sqlite")));
        const auto notDatabase = folder.filePath("notes.sqlite");
        QFile notes(notDatabase);
        QVERIFY(notes.open(QIODevice::WriteOnly));
        notes.write("not a database");
        notes.close();
        auto* dialog = openDialog(window, "restoreDatabase");
        QVERIFY(dialog);
        auto* copyFirst = dialog->findChild<QCheckBox*>("backupOption_backup_first");
        QVERIFY(copyFirst && copyFirst->isChecked());
        QVERIFY(dialog->findChild<QPushButton*>("backupStart")->isEnabled());
        dialog->findChild<QLineEdit*>("backupPath")->setText(notDatabase);
        QSignalSpy ended(dialog, &choscordb::BackupDialog::restoreEnded);
        const auto prompt = confirmNextPrompt();
        dialog->findChild<QPushButton*>("backupStart")->click();
        QVERIFY(!(*prompt).isEmpty());
        QTRY_COMPARE(ended.count(), 1);
        QVERIFY2(status(dialog).contains("The backup file is not a SQLite database. "
                                         "The database did not change."),
                 qPrintable(status(dialog)));
        QVERIFY2(!status(dialog).contains("Retry. Retry"), qPrintable(status(dialog)));
        QVERIFY(!QFileInfo::exists(folder.filePath("notes.before-restore.sqlite")));
        dialog->findChild<QPushButton*>("backupCancel")->click();
    }
    void theSidebarShowsTheRestoredTables() {
        QTemporaryDir folder;
        for (const auto* name : {"main.sqlite", "saved.sqlite"}) {
            QFile file(folder.filePath(name));
            QVERIFY(file.open(QIODevice::WriteOnly));
        }
        {
            choscordb::MainWindow saved(nullptr, folder.filePath("saved.store"));
            QVERIFY(connectSqlite(saved, folder.filePath("saved.sqlite")));
            QVERIFY(execute(saved, "CREATE TABLE restored (id INTEGER)"));
        }
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(connectSqlite(window, folder.filePath("main.sqlite")));
        QVERIFY(execute(window, "CREATE TABLE replaced (id INTEGER)"));
        auto* model = window.findChild<choscordb::NavigatorController*>()->model();
        QTRY_VERIFY(shows(model, "replaced"));
        auto* dialog = openDialog(window, "restoreDatabase");
        QVERIFY(dialog);
        dialog->findChild<QLineEdit*>("backupPath")->setText(folder.filePath("saved.sqlite"));
        QPointer<choscordb::BackupDialog> alive(dialog);
        const auto prompt = confirmNextPrompt();
        dialog->findChild<QPushButton*>("backupStart")->click();
        QVERIFY(!(*prompt).isEmpty());
        QTRY_VERIFY(alive.isNull());
        QTRY_VERIFY(shows(model, "restored"));
        QVERIFY(!shows(model, "replaced"));
    }
    void serverDialogsShowToolOptionsAndRequestErrors() {
        choscordb::EngineAdapter adapter;
        choscordb::BackupDialog dialog(&adapter, {1, "postgres", {}, "shop", false, {}});
        dialog.show();
        QVERIFY(dialog.findChild<QLineEdit*>("backupToolFolder")->isVisibleTo(&dialog));
        auto* custom = dialog.findChild<QCheckBox*>("backupOption_custom_format");
        QVERIFY(custom && custom->isChecked());
        for (const auto* name : {"backupOption_custom_format", "backupOption_schema_only"}) {
            auto* control = dialog.findChild<QCheckBox*>(name);
            QVERIFY2(control && control->property("designRole").toString() == "switch", name);
        }
        QVERIFY(!dialog.findChild<QCheckBox*>("backupOption_schema_only")->isChecked());
        dialog.findChild<QLineEdit*>("backupPath")->setText("shop.dump");
        dialog.findChild<QPushButton*>("backupStart")->click();
        auto* validation = dynamic_cast<choscordb::design::FieldValidation*>(
            dialog.findChild<QLineEdit*>("backupPath")->parentWidget());
        QVERIFY(validation);
        QCOMPARE(validation->error(), QString("Enter the full path of the file."));
        dialog.findChild<QLineEdit*>("backupPath")->setText("/tmp/shop.dump");
        QVERIFY(validation->error().isEmpty());

        choscordb::BackupDialog restore(&adapter, {1, "mysql", {}, "shop", true, {}});
        QCOMPARE(restore.findChildren<QCheckBox*>().size(), 2);
        QCOMPARE(restore.findChild<QPushButton*>("backupStart")->text(), QString("Restore"));
    }
};

QTEST_MAIN(BackupDialogTest)
#include "backup_dialog_test.moc"
