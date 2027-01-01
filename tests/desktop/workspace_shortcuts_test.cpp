#include "app/appearance_controller.h"
#include "app/editor_preferences.h"
#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/object_pane_tabs.h"
#include "app/query_workspace.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "models/shortcut_catalog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QClipboard>
#include <QDialog>
#include <QLineEdit>
#include <QMenu>
#include <QMenuBar>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSignalSpy>
#include <QSplitter>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QtTest>

class WorkspaceShortcutsTest : public QObject {
    Q_OBJECT
    static bool ready(choscordb::MainWindow& window) {
        window.show();
        return QTest::qWaitFor([&] {
            return window.findChild<choscordb::AppearanceController*>()->isReady() &&
                   window.findChild<QAction*>("newQuery")->isEnabled();
        });
    }

    static QStringList layout(const QMenu* menu) {
        QStringList names;
        for (auto* action : menu->actions())
            names << (action->isSeparator() ? QStringLiteral("-")
                      : action->menu()      ? QStringLiteral(">") + action->menu()->objectName()
                                            : action->objectName());
        return names;
    }
    static void openTable(choscordb::MainWindow& window, const QString& database,
                          choscordb::ObjectExplorer*& explorer, QTableView*& grid) {
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        window.findChild<QAction*>("newQuery")->trigger();
        workspace->connectSqlite(database);
        QTRY_COMPARE(connected.count(), 1);
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        for (const auto* sql :
             {"CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT)",
              "INSERT INTO people VALUES (1, 'Ada'), (2, 'Grace')",
              "SELECT p.id, q.id, q.name FROM people p JOIN people q ON p.id=q.id"}) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(sql);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        }
        emit workspace->foreignKeyRequested(connected.at(0).at(0).toULongLong(),
                                            R"(["main","people"])", "people", "id > 0");
        explorer = qobject_cast<choscordb::ObjectExplorer*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        QVERIFY(explorer);
        grid = explorer->findChild<QTableView*>("objectDataResults");
        QVERIFY(grid);
        QTRY_COMPARE(grid->model()->rowCount(), 2);
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    }

    static QStringList unavailable(QMenu* menu, QList<QAction*>& commands) {
        QStringList names;
        QList<QMenu*> menus{menu};
        for (qsizetype index = 0; index < menus.size(); ++index) {
            emit menus.at(index)->aboutToShow();
            for (auto* action : menus.at(index)->actions()) {
                if (action->menu())
                    menus << action->menu();
                else if (!action->isSeparator() && !action->isEnabled()) {
                    names << action->objectName();
                    commands << action;
                }
            }
        }
        while (!menus.isEmpty())
            emit menus.takeLast()->aboutToHide();
        return names;
    }

  private slots:
    void aCommandThatIsNotAvailableDoesNothing_data() {
        QTest::addColumn<bool>("sqlTab");
        QTest::newRow("no tab") << false;
        QTest::newRow("a query without a connection") << true;
    }
    void aCommandThatIsNotAvailableDoesNothing() {
        QFETCH(bool, sqlTab);
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        if (sqlTab) {
            window.findChild<QAction*>("newQuery")->trigger();
            QCOMPARE(tabs->count(), 1);
        }
        const auto count = tabs->count();
        QStringList opened;
        QTimer watch;
        connect(&watch, &QTimer::timeout, this, [&opened, &window] {
            for (auto* dialog : window.findChildren<QDialog*>())
                if (dialog->isVisible()) {
                    opened << dialog->objectName() + dialog->windowTitle();
                    dialog->reject();
                }
        });
        watch.start(5);
        QList<QAction*> commands;
        QStringList names;
        for (auto* action : window.menuBar()->actions())
            names << unavailable(action->menu(), commands);
        QVERIFY(names.contains("runSqlFile"));
        QVERIFY(names.contains("backupDatabase"));
        for (auto* command : commands) {
            command->trigger();
            QTest::qWait(10);
            QVERIFY2(opened.isEmpty(),
                     qPrintable(command->objectName() + " opened " + opened.join(", ")));
            QCOMPARE(tabs->count(), count);
        }
    }
    void everyMenuHasTheApprovedItemsInOrder() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        QStringList titles;
        QHash<QString, QStringList> menus;
        for (auto* action : window.menuBar()->actions()) {
            titles << action->text().remove('&');
            menus.insert(titles.last(), layout(action->menu()));
        }
        QCOMPARE(titles, QStringList({"File", "Edit", "View", "Query", "Rows", "Database", "Window",
                                      "Help"}));
        QCOMPARE(menus["File"],
                 QStringList({"newQuery", "newConnection", "newFolder", "importConnections",
                              "command_open_sql_file", "command_open_data_file", "-", "saveSql",
                              "saveSqlAs", "-", "command_export_result", "-", "closeWorkspaceTab",
                              "closeOtherTabs", "-", "preferences", "-", "quit"}));
        QCOMPARE(menus["Edit"],
                 QStringList({"command_undo", "command_redo", "-", "command_cut", "command_copy",
                              "command_paste", "command_select_all", "-",
                              "command_select_next_occurrence", "command_select_all_occurrences",
                              "command_add_cursor_above", "command_add_cursor_below", "-",
                              "command_find", "command_replace", "command_find_next",
                              "command_find_previous"}));
        auto view = menus["View"];
        view.removeAll("openDesignSystemPreview");
        if (view.last() == "-")
            view.removeLast();
        QCOMPARE(view, QStringList({"quickSwitch", "command_next_area", "command_previous_area",
                                    "-", "toggleSidebar", "focusConnections", "showSaved",
                                    "showHistory", "-", "toggleResults", ">tableViewMenu", "-",
                                    "toggleFullScreen", "resetLayout"}));
        QCOMPARE(menus["Query"],
                 QStringList({"runStatement", "runAll", "explainStatement", "command_cancel_query",
                              "-", "runSqlFile", "-", "completeSql", "command_format_sql",
                              "command_minify_sql", "command_toggle_line_comment",
                              "command_toggle_block_comment", "-", ">queryRowLimitMenu",
                              ">querySafetyLevelMenu", "stopOnFirstError"}));
        QCOMPARE(
            menus["Rows"],
            QStringList({"rows_grid_add_row", "rows_grid_duplicate_row", "rows_grid_edit_cell",
                         "rows_grid_set_null", "rows_grid_delete_rows", "rows_grid_restore_rows",
                         "-", "rows_grid_apply_edits", "rows_grid_discard_edits", "-",
                         "rows_grid_row_panel", "rows_grid_choose_columns", "command_reload_tab",
                         "command_next_page", "command_previous_page"}));
        QCOMPARE(
            menus["Database"],
            QStringList({"command_switch_connection", "editConnection", "disconnectConnection", "-",
                         "command_switch_database", "command_manage_databases", "refreshSidebar",
                         "-", "searchData", "-", "backupDatabase", "restoreDatabase"}));
        QCOMPARE(menus["Window"],
                 QStringList({"minimizeWindow", "zoomWindow", "-", "command_next_tab",
                              "command_previous_tab", "listEditorTabs", ">goToTabMenu", "-",
                              "bringAllWindowsToFront"}));
        QCOMPARE(menus["Help"], QStringList({"openDocumentation", "showKeyboardShortcuts", "-",
                                             "exportDiagnostics", ">workspaceRecoveryMenu", "-",
                                             "aboutChoscorDB"}));
    }
    void everyShortcutBelongsToAMenuOrAWidget() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        QStringList dead;
        for (const auto* action : window.findChildren<QAction*>())
            if (!action->shortcut().isEmpty() && action->associatedObjects().isEmpty())
                dead << action->objectName();
        QCOMPARE(dead, QStringList());
    }
    void everyChangeableShortcutCanBeSavedAndLoaded() {
        QTemporaryDir folder;
        const auto store = folder.filePath("settings.store");
        QStringList changed;
        {
            choscordb::MainWindow window(nullptr, store);
            QVERIFY(ready(window));
            auto* controller = window.findChild<choscordb::EditorPreferencesController*>();
            choscordb::EditorPreferences preferences;
            preferences.version = choscordb::EngineAdapter::editorPreferenceLimits().version;
            preferences.fontSize =
                choscordb::EngineAdapter::editorPreferenceLimits().defaultFontSize;
            for (const auto& command : controller->catalog())
                if (command.configurable) {
                    preferences.shortcuts.append({command.id, QString()});
                    changed << command.id;
                }
            auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
            QSignalSpy saved(adapter, &choscordb::EngineAdapter::editorPreferencesReady);
            QSignalSpy failed(adapter, &choscordb::EngineAdapter::commandFailed);
            QVERIFY(adapter->setEditorPreferences(preferences, 77));
            QTRY_COMPARE(saved.count(), 1);
            QCOMPARE(failed.count(), 0);
        }
        choscordb::MainWindow window(nullptr, store);
        QVERIFY(ready(window));
        QTRY_COMPARE(window.findChild<QAction*>("quickSwitch")->shortcut(), QKeySequence());
        QCOMPARE(window.findChild<choscordb::EditorPreferencesController*>()
                     ->preferences()
                     .shortcuts.size(),
                 changed.size());
    }
    void aNewDefaultKeyYieldsToAKeyThatThePersonAlreadyUses() {
        QTemporaryDir folder;
        const auto store = folder.filePath("settings.store");
        {
            choscordb::MainWindow window(nullptr, store);
            QVERIFY(ready(window));
            choscordb::EditorPreferences preferences;
            preferences.version = choscordb::EngineAdapter::editorPreferenceLimits().version;
            preferences.fontSize =
                choscordb::EngineAdapter::editorPreferenceLimits().defaultFontSize;
            preferences.shortcuts = {{"run_statement", "Ctrl+Shift+E"}};
            auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
            QSignalSpy saved(adapter, &choscordb::EngineAdapter::editorPreferencesReady);
            QVERIFY(adapter->setEditorPreferences(preferences, 78));
            QTRY_COMPARE(saved.count(), 1);
        }
        choscordb::MainWindow window(nullptr, store);
        QVERIFY(ready(window));
        QTRY_COMPARE(window.findChild<QAction*>("runStatement")->shortcut(),
                     QKeySequence("Ctrl+Shift+E"));
        QCOMPARE(window.findChild<QAction*>("command_export_result")->shortcut(), QKeySequence());
        QCOMPARE(window.findChild<QAction*>("newQuery")->shortcut(),
                 QKeySequence(QKeySequence::New));
    }
    void navigationKeysWorkFromTheEditorAndTheTable() {
        QTemporaryDir folder;
        QFile file(folder.filePath("people.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        QVERIFY(QTest::qWaitForWindowActive(&window));
        choscordb::ObjectExplorer* explorer = nullptr;
        QTableView* grid = nullptr;
        openTable(window, folder.filePath("people.sqlite"), explorer, grid);
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        const auto press = [&window](const char* name) {
            const auto keys = window.findChild<QAction*>(name)->shortcut();
            QTest::keySequence(QApplication::focusWidget(), keys);
        };
        const int table = tabs->currentIndex();
        grid->setFocus();
        press("command_previous_tab");
        QCOMPARE(tabs->currentIndex(), table - 1);
        tabs->currentWidget()->setFocus();
        press("command_next_tab");
        QCOMPARE(tabs->currentIndex(), table);
        grid->setFocus();
        press("command_select_tab_1");
        QCOMPARE(tabs->currentIndex(), 0);
        tabs->currentWidget()->setFocus();
        auto* results = window.findChild<QSplitter*>("workspaceSplitter")->widget(1);
        QVERIFY(results->isVisible());
        press("toggleResults");
        QVERIFY(!results->isVisible());
        press("toggleResults");
        QVERIFY(results->isVisible());
        press("command_switch_connection");
        auto* picker = window.findChild<choscordb::design::QuickSearchDialog*>("connectionPicker");
        QTRY_VERIFY(picker && picker->isVisible());
        picker->close();
        tabs->setCurrentIndex(table);
        grid->setFocus();
        press("command_next_pane");
        QTRY_VERIFY(!grid->isVisible());
        explorer->selectPane(5);
        QTRY_VERIFY(grid->isVisible());
        QSignalSpy reset(grid->model(), &QAbstractItemModel::modelReset);
        grid->setFocus();
        press("command_reload_tab");
        QTRY_VERIFY(reset.count() > 0);
        QTRY_COMPARE(grid->model()->rowCount(), 2);
        QCOMPARE(tabs->currentIndex(), table);
    }
    void editKeysActWhereTheCursorIs() {
        QTemporaryDir folder;
        QFile file(folder.filePath("people.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        QVERIFY(QTest::qWaitForWindowActive(&window));
        choscordb::ObjectExplorer* explorer = nullptr;
        QTableView* grid = nullptr;
        openTable(window, folder.filePath("people.sqlite"), explorer, grid);
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        const int table = tabs->currentIndex();
        const auto action = [&window](const char* name) {
            return window.findChild<QAction*>(name);
        };
        grid->setFocus();
        grid->setCurrentIndex(grid->model()->index(1, 1));
        QApplication::clipboard()->clear();
        QTest::keySequence(grid, action("command_copy")->shortcut());
        QTRY_COMPARE(QApplication::clipboard()->text(), QString("Grace"));
        grid->selectionModel()->setCurrentIndex(grid->model()->index(0, 1),
                                                QItemSelectionModel::ClearAndSelect);
        action("command_copy")->trigger();
        QTRY_COMPARE(QApplication::clipboard()->text(), QString("Ada"));
        QTest::keySequence(grid, action("command_select_all")->shortcut());
        QCOMPARE(grid->selectionModel()->selectedIndexes().size(), 4);

        QTRY_VERIFY(grid->model()->flags(grid->model()->index(0, 1)) & Qt::ItemIsEditable);
        grid->setCurrentIndex(grid->model()->index(0, 1));
        QVERIFY(grid->model()->setData(grid->model()->index(0, 1), QString("Alan")));
        action("command_undo")->trigger();
        QCOMPARE(grid->model()->index(0, 1).data().toString(), QString("Ada"));
        action("command_redo")->trigger();
        QCOMPARE(grid->model()->index(0, 1).data().toString(), QString("Alan"));
        action("command_undo")->trigger();

        QTest::keySequence(grid, action("command_find")->shortcut());
        QCOMPARE(tabs->currentIndex(), table);
        auto* filter = qobject_cast<QLineEdit*>(QApplication::focusWidget());
        QVERIFY(filter);
        QCOMPARE(filter->objectName(), QString("resultFilterSql"));
        filter->setText("name");
        action("command_select_all")->trigger();
        action("command_copy")->trigger();
        QCOMPARE(QApplication::clipboard()->text(), QString("name"));
        action("command_cut")->trigger();
        QCOMPARE(filter->text(), QString());
        QCOMPARE(tabs->currentIndex(), table);
        for (const auto* name : {"command_format_sql", "command_replace", "command_switch_database",
                                 "completeSql", "toggleResults"})
            QVERIFY2(!action(name)->isEnabled(), name);

        tabs->setCurrentIndex(0);
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        editor->setText("select 1");
        editor->setFocus();
        QVERIFY(action("command_format_sql")->isEnabled());
        QVERIFY(!action("command_reload_tab")->isEnabled());
        QTest::keySequence(editor, action("command_select_all")->shortcut());
        QTest::keySequence(editor, action("command_copy")->shortcut());
        QCOMPARE(QApplication::clipboard()->text(), QString("select 1"));
        QTest::keySequence(editor, action("command_cut")->shortcut());
        QCOMPARE(editor->text(), QString());
        QTest::keySequence(editor, action("command_undo")->shortcut());
        QCOMPARE(editor->text(), QString("select 1"));
    }
    void saveInATableOpensTheReviewOfTheChanges() {
        QTemporaryDir folder;
        QFile file(folder.filePath("people.sqlite"));
        QVERIFY(file.open(QIODevice::WriteOnly));
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        QVERIFY(QTest::qWaitForWindowActive(&window));
        choscordb::ObjectExplorer* explorer = nullptr;
        QTableView* grid = nullptr;
        openTable(window, folder.filePath("people.sqlite"), explorer, grid);
        QTRY_VERIFY(grid->model()->flags(grid->model()->index(0, 1)) & Qt::ItemIsEditable);
        QVERIFY(grid->model()->setData(grid->model()->index(0, 1), QString("Alan")));
        grid->setFocus();
        bool reviewed = false;
        QTimer poll;
        connect(&poll, &QTimer::timeout, &window, [&] {
            for (auto* review : window.findChildren<QPlainTextEdit*>("gridEditReview"))
                if (review->isVisible()) {
                    reviewed = review->toPlainText().contains("Alan");
                    poll.stop();
                    qobject_cast<QDialog*>(review->window())
                        ? qobject_cast<QDialog*>(review->window())->reject()
                        : QTest::keyClick(review, Qt::Key_Escape);
                }
        });
        poll.start(20);
        QTest::keySequence(grid, window.findChild<QAction*>("saveSql")->shortcut());
        QTRY_VERIFY(reviewed);
        QCOMPARE(grid->model()->index(0, 1).data().toString(), QString("Alan"));
    }
    void catalogListsTheCommandsWithoutConflicts() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        const auto catalog = window.findChild<choscordb::EditorPreferencesController*>()->catalog();
        const auto validation = choscordb::validateShortcuts({}, catalog);
        QVERIFY2(validation.ok(), qPrintable(validation.message));
        QHash<QString, QString> defaults;
        for (const auto& command : catalog)
            defaults.insert(command.id, command.defaultSequence);
        const QList<QPair<QString, QString>> expected = {
            {"switch_connection", "Ctrl+Shift+K"},
            {"reload_tab", "Ctrl+R"},
            {"previous_pane", "Ctrl+Alt+["},
            {"next_pane", "Ctrl+Alt+]"},
            {"previous_area", "Shift+F6"},
            {"next_area", "F6"},
#ifdef Q_OS_MACOS
            {"previous_page", "Ctrl+Alt+Left"},
            {"next_page", "Ctrl+Alt+Right"},
            {"toggle_results", "Meta+`"},
            {"next_tab", "Meta+Tab"},
            {"previous_tab", "Shift+Meta+Tab"},
            {"toggle_full_screen", "Meta+Ctrl+F"},
            {"grid_choose_columns", "Ctrl+Alt+C"},
            {"complete", "Alt+Esc"},
            {"replace", "Ctrl+Alt+F"},
            {"open_help", ""},
#else
            {"previous_page", "Alt+PgUp"},
            {"next_page", "Alt+PgDown"},
            {"toggle_results", "Ctrl+`"},
            {"next_tab", "Ctrl+Tab"},
            {"previous_tab", "Ctrl+Shift+Tab"},
            {"toggle_full_screen", "F11"},
            {"grid_choose_columns", "Ctrl+Alt+F"},
            {"complete", "Ctrl+Space"},
            {"replace", "Ctrl+H"},
            {"open_help", "F1"},
#endif
            {"open_data_file", "Ctrl+Shift+O"},
            {"export_result", "Ctrl+Shift+E"},
            {"manage_databases", ""},
            {"preferences", "Ctrl+,"},
            {"select_tab_1", "Ctrl+1"},
            {"select_tab_9", "Ctrl+9"},
            {"grid_apply_edits_alternate", "Ctrl+Shift+P"},
            {"refresh", "F5"},
        };
        for (const auto& [id, sequence] : expected)
            QVERIFY2(QKeySequence(defaults.value(id)) == QKeySequence(sequence),
                     qPrintable(id + ": " + defaults.value(id)));
    }
    void catalogHasNoConflictInEachPlatformKeyboardScheme() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        const auto catalog = window.findChild<choscordb::EditorPreferencesController*>()->catalog();
        using Bindings = QHash<QString, QStringList>;
        const Bindings common = {
            {"new_query", {"Ctrl+N"}}, {"open_sql_file", {"Ctrl+O"}}, {"save_sql_file", {"Ctrl+S"}},
            {"find", {"Ctrl+F"}},      {"select_all", {"Ctrl+A"}},
        };
        const Bindings unixLike = {
            {"close_tab", {"Ctrl+W"}},
            {"quit", {"Ctrl+Q"}},
            {"undo", {"Ctrl+Z", "F14"}},
            {"redo", {"Ctrl+Shift+Z"}},
            {"cut", {"Ctrl+X", "Shift+Del", "F20"}},
            {"copy", {"Ctrl+C", "Ctrl+Ins", "F16"}},
            {"paste", {"Ctrl+V", "Ctrl+Shift+Ins", "Shift+Ins", "F18"}},
            {"find_next", {"F3"}},
            {"find_previous", {"Shift+F3"}},
        };
        const auto with = [&](Bindings scheme, const Bindings& changes) {
            for (auto it = common.cbegin(); it != common.cend(); ++it)
                scheme.insert(it.key(), it.value());
            for (auto it = changes.cbegin(); it != changes.cend(); ++it)
                scheme.insert(it.key(), it.value());
            return scheme;
        };
        const QList<std::pair<QString, Bindings>> schemes = {
            {"Windows", with({}, {{"close_tab", {"Ctrl+F4", "Ctrl+W"}},
                                  {"quit", {}},
                                  {"undo", {"Ctrl+Z", "Alt+Backspace"}},
                                  {"redo", {"Ctrl+Y", "Alt+Shift+Backspace", "Ctrl+Shift+Z"}},
                                  {"cut", {"Ctrl+X", "Shift+Del"}},
                                  {"copy", {"Ctrl+C", "Ctrl+Ins"}},
                                  {"paste", {"Ctrl+V", "Shift+Ins"}},
                                  {"find_next", {"F3", "Ctrl+G"}},
                                  {"find_previous", {"Shift+F3", "Ctrl+Shift+G"}},
                                  {"select_all", {"Ctrl+A"}}})},
            {"X11", with(unixLike, {})},
            {"KDE", with(unixLike, {{"find_next", {"F3"}}})},
            {"GNOME", with(unixLike, {{"find_next", {"Ctrl+G", "F3"}},
                                      {"find_previous", {"Ctrl+Shift+G", "Shift+F3"}}})},
            {"macOS", with({}, {{"close_tab", {"Ctrl+W", "Ctrl+F4"}},
                                {"quit", {"Ctrl+Q"}},
                                {"undo", {"Ctrl+Z"}},
                                {"redo", {"Ctrl+Shift+Z"}},
                                {"cut", {"Ctrl+X", "Meta+K"}},
                                {"copy", {"Ctrl+C"}},
                                {"paste", {"Ctrl+V", "Meta+Y"}},
                                {"find_next", {"Ctrl+G"}},
                                {"find_previous", {"Ctrl+Shift+G"}},
                                {"preferences", {"Ctrl+,"}},
                                {"replace", {"Ctrl+Alt+F"}},
                                {"complete", {"Alt+Esc"}},
                                {"toggle_results", {"Meta+`"}},
                                {"next_tab", {"Meta+Tab"}},
                                {"previous_tab", {"Meta+Shift+Tab"}},
                                {"toggle_full_screen", {"Meta+Ctrl+F"}},
                                {"grid_choose_columns", {"Ctrl+Alt+C"}},
                                {"open_help", {}},
                                {"next_page", {"Ctrl+Alt+Right"}},
                                {"previous_page", {"Ctrl+Alt+Left"}}})},
        };
        for (const auto& [name, bindings] : schemes) {
            QList<choscordb::ShortcutDescriptor> platform;
            int found = 0;
            for (auto descriptor : catalog) {
                const auto keys = bindings.value(descriptor.id);
                if (bindings.contains(descriptor.id)) {
                    ++found;
                    descriptor.defaultSequence = keys.value(0);
                    for (qsizetype extra = 1; extra < keys.size(); ++extra)
                        platform.append({descriptor.id + QStringLiteral("_alternate_%1").arg(extra),
                                         descriptor.label, keys.at(extra), false,
                                         descriptor.scope});
                }
                platform.append(descriptor);
            }
            QCOMPARE(found, bindings.size());
            const auto validation = choscordb::validateShortcuts({}, platform);
            QVERIFY2(validation.ok(), qPrintable(name + ": " + validation.message));
        }
    }
    void closingTheTabThatHasTheFocusMovesItToTheNextTabOrTheStartScreen() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        for (int i = 0; i < 2; ++i)
            window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QCOMPARE(tabs->count(), 2);
        tabs->currentWidget()->setFocus();
        QVERIFY(tabs->isAncestorOf(window.focusWidget()));
        emit tabs->tabCloseRequested(1);
        QCOMPARE(tabs->count(), 1);
        QVERIFY(tabs->currentWidget() == window.focusWidget() ||
                tabs->currentWidget()->isAncestorOf(window.focusWidget()));
        emit tabs->tabCloseRequested(0);
        QCOMPARE(tabs->count(), 0);
        QCOMPARE(window.focusWidget(), window.findChild<QPushButton*>("startAction"));
    }
    void tabNumbersAndTheResultsToggleChangeTheView() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        for (int i = 0; i < 3; ++i)
            window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QCOMPARE(tabs->count(), 3);
        QVERIFY(window.findChild<QAction*>("queryResultApplyEdits")
                    ->shortcuts()
                    .contains(QKeySequence("Ctrl+Shift+P")));
        window.findChild<QAction*>("command_select_tab_2")->trigger();
        QCOMPARE(tabs->currentIndex(), 1);
        window.findChild<QAction*>("command_select_tab_9")->trigger();
        QCOMPARE(tabs->currentIndex(), 1);
        auto* results = window.findChild<QSplitter*>("workspaceSplitter")->widget(1);
        QVERIFY(results->isVisible());
        auto* toggle = window.findChild<QAction*>("toggleResults");
        toggle->trigger();
        QVERIFY(!results->isVisible());
        QVERIFY(!toggle->isChecked());
        window.findChild<QAction*>("command_select_tab_1")->trigger();
        QVERIFY(!results->isVisible());
        toggle->trigger();
        QVERIFY(results->isVisible());
    }
    void switchConnectionMovesTheTabToAnotherConnection() {
        QTemporaryDir folder;
        for (const auto* name : {"a.sqlite", "b.sqlite"}) {
            QFile file(folder.filePath(name));
            QVERIFY(file.open(QIODevice::WriteOnly));
        }
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        QVERIFY(ready(window));
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(folder.filePath("a.sqlite"));
        QTRY_COMPARE(connected.count(), 1);
        workspace->connectSqlite(folder.filePath("b.sqlite"));
        QTRY_COMPARE(connected.count(), 2);
        QTRY_COMPARE(workspace->liveConnections().size(), 2);
        QTRY_VERIFY(editor->connectionTarget().has_value());
        const auto current = *editor->connectionTarget();
        const auto first = connected.at(0).at(0).toULongLong();
        const auto other = current == first ? connected.at(1).at(0).toULongLong() : first;
        window.findChild<QAction*>("command_switch_connection")->trigger();
        auto* picker = window.findChild<choscordb::design::QuickSearchDialog*>("connectionPicker");
        QVERIFY(picker);
        QTRY_VERIFY(picker->isVisible());
        QCOMPARE(picker->results().size(), 2);
        int marked = 0;
        for (const auto& row : picker->results())
            marked += row.id == QString::number(current) && row.context == "Current";
        QCOMPARE(marked, 1);
        auto* button = window.findChild<QPushButton*>("queryConnectionButton");
        QTRY_COMPARE(button->text(), *workspace->liveConnectionLabel(current));
        emit picker->activated(QString::number(other));
        QTRY_COMPARE(editor->connectionTarget(), std::optional<quint64>(other));
        QTRY_COMPARE(button->text(), *workspace->liveConnectionLabel(other));
        QTRY_VERIFY(!picker->isVisible());
        button->click();
        QTRY_VERIFY(picker->isVisible());
        picker->close();
    }
    void objectPanesStepOverHiddenPanes() {
        choscordb::EngineAdapter adapter;
        choscordb::ObjectExplorer explorer(&adapter);
        auto* tabs = explorer.findChild<choscordb::ObjectPaneTabs*>("objectPanes");
        explorer.restoreObject(std::nullopt, R"(["main","v"])", "main.v", "view");
        QVERIFY(!tabs->isTabVisible(4));
        explorer.selectPane(5);
        const QList<int> order{0, 1, 2, 6, 3, 3};
        for (const int pane : order) {
            explorer.stepPane(1);
            QCOMPARE(tabs->currentIndex(), pane);
        }
        explorer.stepPane(-1);
        QCOMPARE(tabs->currentIndex(), 6);
        QVERIFY(tabs->structureTabs()->isVisibleTo(&explorer));
        explorer.selectPane(3);
        QVERIFY(!tabs->structureTabs()->isVisibleTo(&explorer));
        tabs->viewTabs()->setCurrentIndex(1);
        QCOMPARE(tabs->currentIndex(), 6);
        explorer.restoreObject(std::nullopt, R"(["main","s"])", "main.s", "sequence");
        QCOMPARE(tabs->tabText(0), QString("Details"));
        QCOMPARE(tabs->currentIndex(), 0);
        QVERIFY(!tabs->structureTabs()->isVisibleTo(&explorer));
        QVERIFY(!tabs->isTabVisible(5));
        explorer.restoreObject(std::nullopt, R"(["main","v"])", "main.v", "view");
        QVERIFY(tabs->structureTabs()->isVisibleTo(&explorer));
        QCOMPARE(explorer.reload(), QString("Reconnect this tab before you reload it."));
    }
};

QTEST_MAIN(WorkspaceShortcutsTest)
#include "workspace_shortcuts_test.moc"
