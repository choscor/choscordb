#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "toast_checks.h"
#include "widgets/database_action_dialog/database_action_dialog.h"
#include "widgets/query_parameters_dialog/query_parameters_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QComboBox>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSignalSpy>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QToolBar>
#include <QtTest>
#include <functional>

static QAction* rowLimitAction(const QMenu* menu, quint32 rows) {
    for (auto* action : menu->actions())
        if (action->data().toUInt() == rows)
            return action;
    return nullptr;
}
class SqlTextCommandsTest : public QObject {
    Q_OBJECT
    static choscordb::SqlEditor* openEditor(choscordb::MainWindow& window) {
        window.show();
        if (!QTest::qWaitFor([&] {
                return window.findChild<choscordb::AppearanceController*>()->isReady() &&
                       window.findChild<QAction*>("newQuery")->isEnabled();
            }))
            return nullptr;
        window.findChild<QAction*>("newQuery")->trigger();
        return qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    }

  private slots:
    void runAsksForParametersAndKeepsTheEditorText() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        auto* editor = openEditor(window);
        QVERIFY(editor);
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const QString sql =
            "SELECT :name AS name, ':name' AS kept FROM (SELECT 1) AS t LIMIT :rows";
        editor->setText(sql);
        QStringList seen;
        const auto answer = [&seen, &window](const QStringList& texts, bool run) {
            auto* dialog = window.findChild<choscordb::QueryParametersDialog*>();
            if (!dialog)
                return;
            const auto fields = dialog->findChildren<QLineEdit*>("queryParameterValue");
            for (const auto* field : fields)
                seen.append(field->text());
            for (qsizetype i = 0; i < qMin(fields.size(), texts.size()); ++i)
                fields[i]->setText(texts[i]);
            dialog->findChild<QPushButton*>(run ? "queryParametersAccept" : "queryParametersCancel")
                ->click();
            if (dialog->isVisible()) {
                seen.append("rejected");
                fields.last()->setText("5");
                dialog->findChild<QPushButton*>("queryParametersAccept")->click();
            }
        };
        const auto whenAsked = [&window](std::function<void()> work) {
            auto* poll = new QTimer(&window);
            connect(poll, &QTimer::timeout, &window, [&window, poll, work = std::move(work)] {
                const auto* dialog = window.findChild<choscordb::QueryParametersDialog*>();
                if (!dialog || !dialog->isVisible())
                    return;
                poll->stop();
                poll->deleteLater();
                work();
            });
            poll->start(5);
        };
        auto* run = window.findChild<QAction*>("runStatement");
        auto* grid = window.findChild<QTableView*>("queryResults");
        QVERIFY(run && grid);
        QTRY_VERIFY(run->isEnabled());
        whenAsked([&answer] { answer({}, false); });
        run->trigger();
        QCOMPARE(seen, QStringList({"", ""}));
        QCOMPARE(grid->model()->rowCount(), 0);
        QTRY_VERIFY(run->isEnabled());
        whenAsked([&answer] { answer({"O'Brien", "many"}, true); });
        run->trigger();
        QCOMPARE(seen, QStringList({"", "", "", "", "rejected"}));
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("O'Brien"));
        QCOMPARE(grid->model()->index(0, 1).data().toString(), QString(":name"));
        QCOMPARE(editor->text(), sql);
        QTRY_VERIFY(run->isEnabled());
        seen.clear();
        whenAsked([&answer] { answer({}, false); });
        run->trigger();
        QCOMPARE(seen, QStringList({"O'Brien", "5"}));
    }
    void switchDatabaseSwitchesTheConnectionInPlace() {
        QTemporaryDir folder;
        for (const auto* name : {"main.sqlite", "archive.db", "notes.txt"}) {
            QFile file(folder.filePath(name));
            QVERIFY(file.open(QIODevice::WriteOnly));
        }
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        auto* editor = openEditor(window);
        QVERIFY(editor);
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        auto* command = window.findChild<QAction*>("command_switch_database");
        QVERIFY(command);
        QCOMPARE(command->shortcut(), QKeySequence(Qt::CTRL | Qt::Key_K));
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(folder.filePath("main.sqlite"));
        QTRY_COMPARE(connected.count(), 1);
        const auto first = connected.first().at(0).toULongLong();
        QTRY_COMPARE(workspace->selectedConnection(), std::optional<quint64>(first));
        command->trigger();
        auto* picker = window.findChild<choscordb::design::QuickSearchDialog*>("databasePicker");
        QVERIFY(picker);
        QTRY_VERIFY(picker->isVisible());
        QTRY_COMPARE(picker->results().size(), 2);
        QCOMPARE(picker->results().at(0).title, QString("archive.db"));
        QCOMPARE(picker->results().at(1).title, QString("main.sqlite"));
        QCOMPARE(picker->results().at(1).context, QString("Current"));
        auto* input = picker->findChild<QLineEdit*>();
        QVERIFY(input);
        input->setText("arch");
        QTRY_COMPARE(picker->results().size(), 1);
        const auto target = picker->results().first().id;
        QSignalSpy switched(workspace, &choscordb::QueryWorkspace::databaseSwitched);
        emit picker->activated(target);
        QTRY_COMPARE(switched.count(), 1);
        QCOMPARE(switched.first().at(0).toULongLong(), first);
        QCOMPARE(connected.count(), 1);
        QCOMPARE(workspace->selectedConnection(), std::optional<quint64>(first));
        QCOMPARE(workspace->connectionSource(first)->path, target);
        QCOMPARE(workspace->liveConnectionLabel(first), std::optional<QString>(target));
        QVERIFY(target.endsWith("archive.db"));
        command->trigger();
        QTRY_VERIFY(picker->isVisible());
        QTRY_COMPARE(picker->results().size(), 2);
        QCOMPARE(picker->results().at(0).context, QString("Current"));
    }
    void aFailedSwitchKeepsTheCurrentDatabase() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(openEditor(window));
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(folder.filePath("main.sqlite"));
        QTRY_COMPARE(connected.count(), 1);
        const auto first = connected.first().at(0).toULongLong();
        choscordb::SavedProfile missing;
        missing.driver = "sqlite";
        missing.path = folder.filePath("missing/other.sqlite");
        QVERIFY(workspace->switchDatabase(first, missing));
        QVERIFY(!workspace->switchDatabase(first, missing));
        QTRY_VERIFY(toastMessage(&window).contains("Could not switch the database"));
        QCOMPARE(workspace->connectionSource(first)->path, folder.filePath("main.sqlite"));
        QVERIFY(workspace->switchDatabase(first, missing));
    }
    void theQueryOptionsMenuOpensTheSwitcher() {
        QTemporaryDir folder;
        for (const auto* name : {"main.sqlite", "archive.db"}) {
            QFile file(folder.filePath(name));
            QVERIFY(file.open(QIODevice::WriteOnly));
        }
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(openEditor(window));
        auto* toolbar = window.findChild<QToolBar*>("queryToolbar");
        auto* button = toolbar->findChild<QPushButton*>("queryOptionsButton");
        auto* menu = window.findChild<QMenu*>("queryOptionsMenu");
        auto* switchDatabase = window.findChild<QAction*>("command_switch_database");
        QVERIFY(button && button->isVisible() && menu && switchDatabase);
        QVERIFY(menu->actions().contains(switchDatabase));
        QCOMPARE(switchDatabase->shortcut(), QKeySequence(Qt::CTRL | Qt::Key_K));
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(folder.filePath("main.sqlite"));
        QTRY_COMPARE(connected.count(), 1);
        button->click();
        QTRY_VERIFY(menu->isVisible());
        switchDatabase->trigger();
        menu->close();
        auto* picker = window.findChild<choscordb::design::QuickSearchDialog*>("databasePicker");
        QVERIFY(picker);
        QTRY_VERIFY(picker->isVisible());
        QTRY_COMPARE(picker->results().size(), 2);
    }
    void manageDatabasesShowsTheReasonForSqliteFiles() {
        QTemporaryDir folder;
        QFile file(folder.filePath("main.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(openEditor(window));
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(folder.filePath("main.sqlite"));
        QTRY_COMPARE(connected.count(), 1);
        QTRY_VERIFY(workspace->selectedConnection().has_value());
        auto* command = window.findChild<QAction*>("command_manage_databases");
        QVERIFY(command);
        QVERIFY(command->shortcut().isEmpty());
        command->trigger();
        choscordb::DatabaseActionDialog* dialog = nullptr;
        QTRY_VERIFY((dialog = window.findChild<choscordb::DatabaseActionDialog*>()) &&
                    dialog->isVisible());
        dialog->findChild<QLineEdit*>("databaseActionName")->setText("other");
        auto* error = dialog->findChild<QLabel*>("databaseActionError");
        QCOMPARE(error->text(), QString("SQLite keeps each database in its own file. Create, "
                                        "rename or delete the file instead."));
        QVERIFY(error->isVisibleTo(dialog));
        QVERIFY(!dialog->findChild<QPushButton*>("databaseActionApply")->isEnabled());
        dialog->findChild<QPushButton*>("databaseActionCancel")->click();
    }
    void databaseActionsPreviewTheSqlAndNeedTheTypedNameToDrop() {
        choscordb::EngineAdapter adapter;
        choscordb::DatabaseList databases;
        databases.choices = {{"app", "app"}, {"old", "old"}};
        databases.current = "app";
        choscordb::DatabaseActionDialog dialog(&adapter, 1, "postgres", databases);
        dialog.show();
        auto* kind = dialog.findChild<QComboBox*>("databaseActionKind");
        auto* sql = dialog.findChild<QPlainTextEdit*>("databaseActionSql");
        auto* apply = dialog.findChild<QPushButton*>("databaseActionApply");
        auto* name = dialog.findChild<QLineEdit*>("databaseActionName");
        QVERIFY(name->isVisibleTo(&dialog));
        name->setText("sales");
        dialog.findChild<QLineEdit*>("databaseActionEncoding")->setText("UTF8");
        QCOMPARE(sql->toPlainText(),
                 QString("CREATE DATABASE \"sales\" TEMPLATE template0 ENCODING 'UTF8';"));
        QVERIFY(apply->isEnabled());
        kind->setCurrentIndex(kind->findData("drop"));
        auto* target = dialog.findChild<QComboBox*>("databaseActionTarget");
        QVERIFY(target->isVisibleTo(&dialog) && !name->isVisibleTo(&dialog));
        QCOMPARE(target->count(), 1);
        QCOMPARE(target->currentText(), QString("old"));
        QVERIFY(!apply->isEnabled());
        QCOMPARE(dialog.findChild<QLabel*>("databaseActionError")->text(),
                 QString("Type the database name old to drop it."));
        dialog.findChild<QLineEdit*>("databaseActionConfirm")->setText("old");
        QCOMPARE(sql->toPlainText(), QString("DROP DATABASE \"old\";"));
        QVERIFY(apply->isEnabled());
    }
    void formatAndMinifyReplaceTheStatementAtTheCursor() {
        choscordb::MainWindow window;
        auto* editor = openEditor(window);
        QVERIFY(editor);
        editor->setText("select 1;\nselect a, b from t where x = 1");
        editor->setCursorPosition(1, 3);
        auto* format = window.findChild<QAction*>("command_format_sql");
        QVERIFY(format);
        QCOMPARE(format->shortcut(), QKeySequence(Qt::CTRL | Qt::Key_I));
        format->trigger();
        QCOMPARE(editor->text(),
                 QString("select 1;\nSELECT\n  a,\n  b\nFROM\n  t\nWHERE\n  x = 1"));
        QCOMPARE(editor->selectedText(), QString("SELECT\n  a,\n  b\nFROM\n  t\nWHERE\n  x = 1"));
        window.findChild<QAction*>("command_minify_sql")->trigger();
        QCOMPARE(editor->text(), QString("select 1;\nSELECT a, b FROM t WHERE x = 1"));
        editor->undo();
        QCOMPARE(editor->text(),
                 QString("select 1;\nSELECT\n  a,\n  b\nFROM\n  t\nWHERE\n  x = 1"));
    }
    void commentTogglesUseTheSelectedLines() {
        choscordb::MainWindow window;
        auto* editor = openEditor(window);
        QVERIFY(editor);
        editor->setText("select 1\nfrom t");
        editor->setSelection(0, 2, 1, 2);
        window.findChild<QAction*>("command_toggle_line_comment")->trigger();
        QCOMPARE(editor->text(), QString("-- select 1\n-- from t"));
        window.findChild<QAction*>("command_toggle_line_comment")->trigger();
        QCOMPARE(editor->text(), QString("select 1\nfrom t"));
        editor->setSelection(1, 5, 1, 6);
        window.findChild<QAction*>("command_toggle_block_comment")->trigger();
        QCOMPARE(editor->text(), QString("select 1\nfrom /* t */"));
    }
    void commentTogglesFollowTheLanguageOfTheConnection() {
        const QString text = "db.orders.find()";
        for (const auto& [driver, commented] : {std::pair{"mongodb", "// db.orders.find()"},
                                                std::pair{"sqlite", "-- db.orders.find()"}}) {
            const auto edit =
                choscordb::EngineAdapter::toggleSqlComment(text, 0, text.size(), false, driver);
            QVERIFY(edit.valid);
            QCOMPARE(edit.text, QString(commented));
            const auto undone = choscordb::EngineAdapter::toggleSqlComment(
                edit.text, 0, edit.text.size(), false, driver);
            QCOMPARE(undone.text, text);
        }
    }
    void rowLimitCapsSelectAndShowsInTheFooter() {
        choscordb::MainWindow window;
        auto* editor = openEditor(window);
        QVERIFY(editor);
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        auto* run = window.findChild<QAction*>("runStatement");
        auto* limit = window.findChild<QMenu*>("rowLimitMenu");
        QVERIFY(limit);
        QVERIFY(!limit->menuAction()->isEnabled());
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(run->isEnabled());
        QVERIFY(limit->menuAction()->isEnabled());
        QCOMPARE(limit->title(), QString("Row limit: No limit"));
        QVERIFY(rowLimitAction(limit, 100));
        rowLimitAction(limit, 100)->trigger();
        QCOMPARE(limit->title(), QString("Row limit: 100 rows"));
        editor->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < "
                        "500) SELECT x FROM n");
        run->trigger();
        auto* grid = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(grid->model()->rowCount(), 100);
        QTRY_COMPARE(window.findChild<QLabel*>("executionRows")->text(),
                     QString("100 rows · limited to 100 rows"));
        limit->actions().first()->trigger();
        QCOMPARE(limit->title(), QString("Row limit: No limit"));
        run->trigger();
        QTRY_COMPARE(window.findChild<QLabel*>("executionRows")->text(), QString("500 rows"));
    }
    void theRowLimitIsKeptWithTheSavedConnection() {
        choscordb::MainWindow window;
        QVERIFY(openEditor(window));
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        auto* adapter = workspace->adapter();
        choscordb::SavedProfile profile;
        profile.id = "limited";
        profile.name = "Limited";
        profile.driver = "sqlite";
        profile.path = ":memory:";
        profile.rowLimit = 300;
        QSignalSpy saved(adapter, &choscordb::EngineAdapter::profileSaved);
        adapter->saveProfile(profile, 901);
        QTRY_COMPARE(saved.count(), 1);
        QVERIFY(workspace->connectSavedProfile(
            saved.takeFirst().at(1).value<choscordb::SavedProfile>()));
        auto* limit = window.findChild<QMenu*>("rowLimitMenu");
        QTRY_VERIFY(limit->menuAction()->isEnabled());
        QVERIFY(rowLimitAction(limit, 300)->isChecked());
        rowLimitAction(limit, 1000)->trigger();
        QTRY_COMPARE(saved.count(), 1);
        const auto stored = saved.takeFirst().at(1).value<choscordb::SavedProfile>();
        QCOMPARE(stored.id, QString("limited"));
        QCOMPARE(stored.rowLimit, 1000u);
    }
    void formatErrorsShowOneToastAndKeepTheText() {
        choscordb::MainWindow window;
        auto* editor = openEditor(window);
        QVERIFY(editor);
        editor->setText("select 'open");
        window.findChild<QAction*>("command_format_sql")->trigger();
        QCOMPARE(editor->text(), QString("select 'open"));
        QVERIFY(toastMessage(&window).contains("unterminated"));
    }
};

QTEST_MAIN(SqlTextCommandsTest)
#include "sql_text_commands_test.moc"
