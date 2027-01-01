#include "app/editor_preferences.h"
#include "app/main_window.h"
#include "app/main_window_ui.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/menu/menu.h"
#include "design_system/text/text.h"
#include "widgets/preferences_dialog/preferences_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QDesktopServices>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
#include <QStackedWidget>
#include <QTabBar>
#include <QTabWidget>
#include <QUrl>
#include <array>

namespace choscordb {
namespace {
using GridCommand = QueryWorkspace::GridCommand;
constexpr std::array rowCommands{GridCommand::AddRow,     GridCommand::DuplicateRow,
                                 GridCommand::EditCell,   GridCommand::SetNull,
                                 GridCommand::DeleteRows, GridCommand::RestoreRows,
                                 GridCommand::ApplyEdits, GridCommand::DiscardEdits,
                                 GridCommand::RowPanel,   GridCommand::ChooseColumns};
constexpr int numberedTabs = 9;
QKeySequence platformKey(const char* macos, const char* other) {
#ifdef Q_OS_MACOS
    Q_UNUSED(other)
    return QKeySequence(QString::fromLatin1(macos), QKeySequence::PortableText);
#else
    Q_UNUSED(macos)
    return QKeySequence(QString::fromLatin1(other), QKeySequence::PortableText);
#endif
}
QMenu* mirrorMenu(QMenu* source, const QString& name, QWidget* parent) {
    auto* menu = new QMenu(source->title(), parent);
    menu->setObjectName(name);
    menu->setToolTipsVisible(source->toolTipsVisible());
    const auto fill = [menu, source] {
        menu->clear();
        menu->addActions(source->actions());
    };
    QObject::connect(menu, &QMenu::aboutToShow, source, fill);
    QObject::connect(source->menuAction(), &QAction::changed, menu, [menu, source] {
        menu->setTitle(source->title());
        menu->menuAction()->setEnabled(source->menuAction()->isEnabled());
        menu->menuAction()->setToolTip(source->menuAction()->toolTip());
    });
    return menu;
}
}
QAction* MainWindow::addMenuItem(const QString& name, const QString& text) {
    auto* action = new QAction(text, this);
    action->setObjectName(name);
    return action;
}
QAction* MainWindow::addCommand(const QString& id, const QString& text,
                                const QKeySequence& shortcut, const QString& name,
                                bool configurable) {
    auto* action = addMenuItem(name, text);
    action->setShortcut(shortcut);
    preferences_->addAction(id, action, configurable);
    return action;
}
void MainWindow::enableInTab(QAction* action, std::function<bool()> available) {
    tabCommands_.append({action, std::move(available)});
}
void MainWindow::syncTabCommands() {
    for (const auto& command : tabCommands_)
        command.action->setEnabled(command.available());
    if (rowsMenu_)
        syncRowsMenu(*rowsMenu_);
}
void MainWindow::enableWhileOpen(QMenu* menu, const QList<MenuCommand>& commands) {
    connect(menu, &QMenu::aboutToShow, this, [this, commands] {
        syncTabCommands();
        for (const auto& command : commands)
            command.action->setEnabled(command.available());
    });
    connect(menu, &QMenu::aboutToHide, this, [commands] {
        for (const auto& command : commands)
            command.action->setEnabled(true);
    });
}
bool MainWindow::documentTabShown() const {
    return screens_ && screens_->currentIndex() == static_cast<int>(Screen::Sql) &&
           editors_->currentWidget();
}
SqlEditor* MainWindow::currentEditor() const {
    return documentTabShown() ? qobject_cast<SqlEditor*>(editors_->currentWidget()) : nullptr;
}
ObjectExplorer* MainWindow::currentObject() const {
    return documentTabShown() ? qobject_cast<ObjectExplorer*>(editors_->currentWidget()) : nullptr;
}
std::optional<quint64> MainWindow::chosenInSidebar() const {
    return chosenArea_ != editors_ && browsingConnection_ &&
                   workspace_->liveConnectionLabel(*browsingConnection_)
               ? browsingConnection_
               : std::nullopt;
}
std::optional<quint64> MainWindow::currentConnection() const {
    if (const auto chosen = chosenInSidebar())
        return chosen;
    return tabConnection();
}
std::optional<quint64> MainWindow::tabConnection() const {
    std::optional<quint64> connection;
    if (const auto* editor = currentEditor())
        connection = editor->connectionTarget();
    else if (const auto* object = currentObject())
        connection = object->connection();
    else
        connection = browsingConnection_;
    return connection && workspace_->liveConnectionLabel(*connection) ? connection : std::nullopt;
}
QList<QPointer<QWidget>> MainWindow::otherTabs(int index) const {
    QList<QPointer<QWidget>> others;
    for (int other = editors_->count() - 1; other >= 0; --other)
        if (other != index)
            others.append(editors_->widget(other));
    return others;
}
void MainWindow::closeTabs(const QList<QPointer<QWidget>>& targets) {
    for (const auto& target : targets) {
        const int index = target ? editors_->indexOf(target) : -1;
        if (index < 0)
            continue;
        emit editors_->tabCloseRequested(index);
        if (target && editors_->indexOf(target) >= 0)
            break;
    }
}
QAction* MainWindow::addOpenCommands() {
    auto* sqlFile = addCommand("open_sql_file", tr("Open SQL file…"), QKeySequence::Open);
    connect(addCommand("open_data_file", tr("Open data file…"), QKeySequence("Ctrl+Shift+O")),
            &QAction::triggered, this, &MainWindow::chooseDataFiles);
    return sqlFile;
}
void MainWindow::addTabCommands() {
    connect(addCommand("close_tab", tr("Close tab"), QKeySequence::Close, "closeWorkspaceTab"),
            &QAction::triggered, this, [this] {
                if (editors_->currentIndex() >= 0)
                    emit editors_->tabCloseRequested(editors_->currentIndex());
            });
    connect(addMenuItem("closeOtherTabs", tr("Close other tabs")), &QAction::triggered, this,
            [this] { closeTabs(otherTabs(editors_->currentIndex())); });
    auto* settings =
        addCommand("preferences", tr("Settings…"), QKeySequence("Ctrl+,"), "preferences", false);
    settings->setMenuRole(QAction::PreferencesRole);
#ifdef Q_OS_MACOS
    settings->setIcon(applicationMenuIcon("gear"));
#endif
    connect(settings, &QAction::triggered, this, [this] {
        if (allowDocumentChange())
            preferences_->open(PreferencesPage::Appearance);
    });
    auto* quit = addCommand("quit", tr("Quit"), QKeySequence::Quit, "quit", false);
    quit->setMenuRole(QAction::QuitRole);
#ifdef Q_OS_MACOS
    quit->setIcon(applicationMenuIcon("xmark.rectangle"));
#endif
    connect(quit, &QAction::triggered, qApp, &QApplication::closeAllWindows);
}
void MainWindow::addScreenCommands() {
    const QList<std::tuple<QString, QString, Screen>> screens = {
        {"showStart", tr("Start page"), Screen::Start},
        {"showSql", tr("SQL workspace"), Screen::Sql},
        {"showObjects", tr("Object explorer"), Screen::Object}};
    for (const auto& [name, text, screen] : screens)
        connect(addMenuItem(name, text), &QAction::triggered, this,
                [this, screen] { showScreen(screen); });
}
void MainWindow::addWindowCommands() {
    connect(addCommand("minimize_window", tr("Minimize"), QKeySequence("Ctrl+M"), "minimizeWindow"),
            &QAction::triggered, this, &QWidget::showMinimized);
    connect(addMenuItem("zoomWindow", tr("Zoom")), &QAction::triggered, this,
            [this] { setWindowState(windowState() ^ Qt::WindowMaximized); });
    auto* fullScreen = addCommand("toggle_full_screen", tr("Full screen"),
                                  platformKey("Ctrl+Meta+F", "F11"), "toggleFullScreen");
    fullScreen->setCheckable(true);
    connect(fullScreen, &QAction::triggered, this,
            [this] { setWindowState(windowState() ^ Qt::WindowFullScreen); });
    const auto step = [this](int delta) {
        if (const int count = editors_->count())
            editors_->setCurrentIndex((editors_->currentIndex() + delta + count) % count);
    };
    connect(addCommand("next_tab", tr("Next tab"), platformKey("Meta+Tab", "Ctrl+Tab")),
            &QAction::triggered, this, [step] { step(1); });
    connect(addCommand("previous_tab", tr("Previous tab"),
                       platformKey("Meta+Shift+Tab", "Ctrl+Shift+Tab")),
            &QAction::triggered, this, [step] { step(-1); });
    connect(
        addCommand("editor_tabs", tr("All tabs…"), QKeySequence("Ctrl+Shift+L"), "listEditorTabs"),
        &QAction::triggered, this, &MainWindow::showTabList);
    auto* numbers = new QMenu(tr("Go to tab"), this);
    numbers->setObjectName("goToTabMenu");
    for (int number = 1; number <= numberedTabs; ++number) {
        auto* action =
            addCommand(QStringLiteral("select_tab_%1").arg(number), tr("Go to tab %1").arg(number),
                       QKeySequence(QStringLiteral("Ctrl+%1").arg(number)));
        connect(action, &QAction::triggered, this, [this, number] {
            if (number <= editors_->count())
                editors_->setCurrentIndex(number - 1);
        });
        numbers->addAction(action);
    }
    connect(addMenuItem("bringAllWindowsToFront", tr("Bring all to front")), &QAction::triggered,
            this, [this] {
                auto* active = QApplication::activeWindow();
                for (auto* window : QApplication::topLevelWidgets()) {
                    if (window->isVisible() && !window->isMinimized())
                        window->raise();
                }
                (active ? active : this)->activateWindow();
            });
}
void MainWindow::showTabList() {
    auto* menu = new QMenu(this);
    menu->setObjectName("editorTabOverflow");
    menu->setAccessibleName(tr("Open editor tab"));
    menu->setAttribute(Qt::WA_DeleteOnClose);
    for (int index = 0; index < editors_->count(); ++index) {
        auto* action = menu->addAction(design::literalText(editors_->tabText(index)));
        action->setCheckable(true);
        action->setChecked(index == editors_->currentIndex());
        connect(action, &QAction::triggered, editors_, [this, index] {
            editors_->setCurrentIndex(index);
            if (auto* editor = editors_->currentWidget())
                editor->setFocus();
        });
    }
    design::popupContextMenu(
        *menu, editors_->tabBar()->mapToGlobal(editors_->tabBar()->rect().bottomLeft()));
}
void MainWindow::addHelpCommands() {
    connect(
        addCommand("open_help", tr("ChoscorDB help"), platformKey("", "F1"), "openDocumentation"),
        &QAction::triggered, this,
        [] { QDesktopServices::openUrl(QUrl("https://github.com/choscor/choscordb#readme")); });
    connect(addMenuItem("showKeyboardShortcuts", tr("Keyboard shortcuts…")), &QAction::triggered,
            this, [this] {
                if (allowDocumentChange())
                    preferences_->open(PreferencesPage::Keyboard);
            });
    connect(addMenuItem("exportDiagnostics", tr("Export diagnostics…")), &QAction::triggered, this,
            &MainWindow::showDiagnosticsExport);
    auto* recovery = new QMenu(tr("Workspace recovery"), this);
    recovery->setObjectName("workspaceRecoveryMenu");
    recovery->menuAction()->setVisible(false);
    auto* about = addMenuItem("aboutChoscorDB", tr("About ChoscorDB"));
    about->setMenuRole(QAction::AboutRole);
#ifdef Q_OS_MACOS
    about->setIcon(applicationMenuIcon("info.circle"));
#endif
    connect(about, &QAction::triggered, this, [this] {
        auto* dialog = findChild<ConfirmationDialog*>("aboutChoscorDBDialog");
        if (!dialog) {
            const auto version = QApplication::applicationVersion();
            const auto text = version.isEmpty() ? tr("ChoscorDB") : tr("ChoscorDB %1").arg(version);
            dialog = new ConfirmationDialog(QMessageBox::NoIcon, tr("About ChoscorDB"), text,
                                            QMessageBox::Ok, this);
            dialog->setObjectName("aboutChoscorDBDialog");
            dialog->showAppMark();
            dialog->setAttribute(Qt::WA_DeleteOnClose);
        }
        dialog->open();
        dialog->raise();
        dialog->activateWindow();
    });
}
void MainWindow::fillRowsMenu(QMenu& menu) {
    rowsMenu_ = &menu;
    menu.setObjectName("rowsMenu");
    menu.setToolTipsVisible(true);
    const auto command = [this](const char* name) {
        return findChild<QAction*>(name, Qt::FindDirectChildrenOnly);
    };
    for (const auto id : rowCommands) {
        if (id == GridCommand::ApplyEdits || id == GridCommand::RowPanel)
            menu.addSeparator();
        auto* action = menu.addAction(QString());
        action->setObjectName(QStringLiteral("rows_") + QueryWorkspace::gridCommandId(id));
        action->setData(static_cast<int>(id));
        connect(action, &QAction::triggered, this, [this, id] {
            if (auto* results = currentGridWorkspace())
                results->runGridCommand(id);
        });
    }
    menu.addActions({command("command_reload_tab"), command("command_next_page"),
                     command("command_previous_page")});
}
void MainWindow::syncRowsMenu(QMenu& menu) {
    const auto* results = documentTabShown() ? currentGridWorkspace() : nullptr;
    for (auto* action : menu.actions())
        if (action->data().isValid())
            (results ? results : workspace_)
                ->describeGridCommand(static_cast<GridCommand>(action->data().toInt()), *action,
                                      results != nullptr);
}
void MainWindow::enableNumberedTabs() {
    auto* numbers = findChild<QMenu*>("goToTabMenu", Qt::FindDirectChildrenOnly);
    QList<MenuCommand> numbered;
    for (int number = 1; number <= numberedTabs; ++number)
        numbered.append({numbers->actions().at(number - 1),
                         [this, number] { return number <= editors_->count(); }});
    enableWhileOpen(numbers, numbered);
}
namespace {
QStringList cursorCommands() {
    return {"command_select_next_occurrence", "command_select_all_occurrences",
            "command_add_cursor_above", "command_add_cursor_below"};
}
QList<QStringList> fileMenuCommands() {
    return {{"newQuery", "newConnection", "newFolder", "importConnections", "command_open_sql_file",
             "command_open_data_file"},
            {"saveSql", "saveSqlAs"},
            {"command_export_result"},
            {"closeWorkspaceTab", "closeOtherTabs"},
            {"preferences"},
            {"quit"}};
}
QList<QStringList> editMenuCommands() {
    return {{"command_undo", "command_redo"},
            {"command_cut", "command_copy", "command_paste", "command_select_all"},
            cursorCommands(),
            {"command_find", "command_replace", "command_find_next", "command_find_previous"}};
}
}

void MainWindow::arrangeMenus(const Ui& ui) {
    mirrorMenu(ui.rowLimit, "queryRowLimitMenu", this);
    mirrorMenu(ui.safetyLevel, "querySafetyLevelMenu", this);
    const auto action = [this](const QString& name) {
        return findChild<QAction*>(name, Qt::FindDirectChildrenOnly);
    };
    const auto fill = [this, action](QMenu* menu, const QString& name,
                                     const QList<QStringList>& groups) {
        menu->setObjectName(name);
        for (const auto& group : groups) {
            if (!menu->isEmpty())
                menu->addSeparator();
            for (const auto& item : group) {
                if (auto* submenu = findChild<QMenu*>(item, Qt::FindDirectChildrenOnly))
                    menu->addMenu(submenu);
                else if (auto* command = action(item))
                    menu->addAction(command);
            }
        }
        return menu;
    };
    auto* file = fill(menuBar()->addMenu(tr("&File")), "fileMenu", fileMenuCommands());
    auto* edit = fill(menuBar()->addMenu(tr("&Edit")), "editMenu", editMenuCommands());
    auto* view = fill(menuBar()->addMenu(tr("&View")), "viewMenu",
                      {{"quickSwitch", "command_next_area", "command_previous_area"},
                       {"toggleSidebar", "focusConnections", "showSaved", "showHistory"},
                       {"toggleResults", "tableViewMenu"},
                       {"toggleFullScreen", "resetLayout"},
                       {"openDesignSystemPreview"}});
    auto* query = fill(menuBar()->addMenu(tr("&Query")), "queryMenu",
                       {{"runStatement", "runAll", "explainStatement", "command_cancel_query"},
                        {"runSqlFile"},
                        {"completeSql", "command_format_sql", "command_minify_sql",
                         "command_toggle_line_comment", "command_toggle_block_comment"},
                        {"queryRowLimitMenu", "querySafetyLevelMenu", "stopOnFirstError"}});
    auto* rows = menuBar()->addMenu(tr("&Rows"));
    fillRowsMenu(*rows);
    auto* database =
        fill(menuBar()->addMenu(tr("&Database")), "databaseMenu",
             {{"command_switch_connection", "editConnection", "disconnectConnection"},
              {"command_switch_database", "command_manage_databases", "refreshSidebar"},
              {"searchData"},
              {"backupDatabase", "restoreDatabase"}});
    auto* window =
        fill(menuBar()->addMenu(tr("&Window")), "windowMenu",
             {{"minimizeWindow", "zoomWindow"},
              {"command_next_tab", "command_previous_tab", "listEditorTabs", "goToTabMenu"},
              {"bringAllWindowsToFront"}});
    fill(menuBar()->addMenu(tr("&Help")), "helpMenu",
         {{"openDocumentation", "showKeyboardShortcuts"},
          {"exportDiagnostics", "workspaceRecoveryMenu"},
          {"aboutChoscorDB"}});
    const auto sqlTab = [this] { return documentsEditable_ && currentEditor(); };
    const auto objectTab = [this] { return currentObject() != nullptr; };
    const auto anyTab = [this] { return documentsEditable_ && documentTabShown(); };
    const auto connected = [this] { return currentConnection().has_value(); };
    const auto severalTabs = [this] { return editors_->count() > 1; };
    for (const auto* name : {"newQuery", "command_open_sql_file", "command_open_data_file"})
        enableInTab(action(name), [this] { return documentsEditable_; });
    for (const auto* name :
         {"saveSqlAs", "command_replace", "command_find_next", "command_find_previous",
          "completeSql", "command_format_sql", "command_minify_sql", "command_toggle_line_comment",
          "command_toggle_block_comment", "command_switch_connection", "command_switch_database",
          "toggleResults"})
        enableInTab(action(name), sqlTab);
    for (const auto& name : cursorCommands())
        enableInTab(action(name), sqlTab);
    for (const auto* name : {"saveSql", "command_find"})
        enableInTab(action(name), anyTab);
    for (const auto* name : {"command_reload_tab", "command_next_pane", "command_previous_pane"})
        enableInTab(action(name), objectTab);
    enableInTab(findChild<QMenu*>("tableViewMenu")->menuAction(), objectTab);
    enableWhileOpen(file, {{action("command_export_result"),
                            [this] {
                                const auto* results = currentGridWorkspace();
                                return documentTabShown() && results && results->canExport();
                            }},
                           {action("closeWorkspaceTab"), [this] { return documentTabShown(); }},
                           {action("closeOtherTabs"), severalTabs}});
    enableWhileOpen(edit, editCommands_);
    enableWhileOpen(view, {});
    connect(view, &QMenu::aboutToShow, this, [this, fullScreen = action("toggleFullScreen")] {
        fullScreen->setChecked(isFullScreen());
    });
    enableWhileOpen(query, {{action("runSqlFile"), connected}});
    enableWhileOpen(rows, {{action("command_next_page"),
                            [this] {
                                const auto* results = currentGridWorkspace();
                                return documentTabShown() && results && results->canStepPage(true);
                            }},
                           {action("command_previous_page"), [this] {
                                const auto* results = currentGridWorkspace();
                                return documentTabShown() && results && results->canStepPage(false);
                            }}});
    enableWhileOpen(database,
                    {{action("editConnection"), [this] { return editableProfile().has_value(); }},
                     {action("disconnectConnection"), connected},
                     {action("command_manage_databases"), connected},
                     {action("searchData"), connected},
                     {action("backupDatabase"), connected},
                     {action("restoreDatabase"), connected}});
    enableWhileOpen(window, {{action("command_next_tab"), severalTabs},
                             {action("command_previous_tab"), severalTabs},
                             {action("listEditorTabs"), [this] { return editors_->count() > 0; }}});
    enableNumberedTabs();
    connect(editors_, &QTabWidget::currentChanged, this, &MainWindow::syncTabCommands);
    connect(screens_, &QStackedWidget::currentChanged, this, &MainWindow::syncTabCommands);
}
}
