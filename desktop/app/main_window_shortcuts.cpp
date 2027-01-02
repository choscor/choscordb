#include "app/editor_preferences.h"
#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/object_explorer.h"
#include "app/object_pane_tabs.h"
#include "app/query_workspace.h"
#include "app/window_areas.h"
#include "bridge/quick_search.h"
#include "bridge/text_filter.h"
#include "design_system/button/button.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QMenu>
#include <QTabBar>
#include <QTabWidget>
#include <QWidget>

namespace choscordb {
namespace {
constexpr QLatin1StringView reconnectChoice("reconnect");
}
QueryWorkspace* MainWindow::currentGridWorkspace() const {
    if (!editors_)
        return nullptr;
    const auto* object = qobject_cast<ObjectExplorer*>(editors_->currentWidget());
    if (!object)
        return workspace_;
    const auto* table = object->findChild<ObjectDataWorkspace*>();
    return table && table->isVisibleTo(object) ? table->results() : nullptr;
}
void MainWindow::addNavigationCommands() {
#ifdef Q_OS_MACOS
    const QKeySequence nextPage("Ctrl+Alt+Right"), previousPage("Ctrl+Alt+Left"),
        toggleResults("Meta+`");
#else
    const QKeySequence nextPage("Alt+PgDown"), previousPage("Alt+PgUp"), toggleResults("Ctrl+`");
#endif
    auto* switchConnection =
        addCommand("switch_connection", tr("Switch connection…"), QKeySequence("Ctrl+Shift+K"));
    connect(switchConnection, &QAction::triggered, this, &MainWindow::showConnectionPicker);
    connect(connectionButton_, &QPushButton::clicked, switchConnection, &QAction::trigger);
    const auto describe = [this, switchConnection] {
        connectionButton_->setToolTip(
            tr("Switch connection") + " · " +
            switchConnection->shortcut().toString(QKeySequence::NativeText));
    };
    connect(switchConnection, &QAction::changed, connectionButton_, describe);
    describe();
    connect(addCommand("reload_tab", tr("Refresh rows"), QKeySequence("Ctrl+R")),
            &QAction::triggered, this, [this] {
                if (auto* object = currentObject())
                    if (const auto reason = object->reload(); !reason.isEmpty())
                        reportNotice(reason);
            });
    const auto gridCommand = [this](const QString& id, const QString& text,
                                    const QKeySequence& shortcut, auto handler) {
        connect(addCommand(id, text, shortcut), &QAction::triggered, this, [this, handler] {
            if (auto* results = documentTabShown() ? currentGridWorkspace() : nullptr)
                handler(*results);
        });
    };
    gridCommand("next_page", tr("Next page"), nextPage,
                [](QueryWorkspace& results) { results.stepResultPage(true); });
    gridCommand("previous_page", tr("Previous page"), previousPage,
                [](QueryWorkspace& results) { results.stepResultPage(false); });
    gridCommand("export_result", tr("Export result…"), QKeySequence("Ctrl+Shift+E"),
                [](QueryWorkspace& results) { results.exportResult(); });
    auto* results =
        addCommand("toggle_results", tr("Show results"), toggleResults, "toggleResults");
    results->setCheckable(true);
    results->setChecked(true);
    connect(results, &QAction::toggled, this, [this](bool shown) {
        resultsHidden_ = !shown;
        if (sqlResultArea_)
            sqlResultArea_->setVisible(shown &&
                                       qobject_cast<SqlEditor*>(editors_->currentWidget()));
    });
    addTableViewMenu();
    addAreaCommands();
}
QList<QWidget*> MainWindow::areas() const {
    QList<QWidget*> areas = {findChild<QWidget*>("navigator"),
                             findChild<QWidget*>("queryToolbarContainer"), editors_->tabBar()};
    if (const auto* object = currentObject())
        appendAreasOf(areas, *object);
    else
        areas.append(editors_->currentWidget());
    areas.append(search_);
    appendAreasOf(areas, *sqlResultArea_);
    areas.removeAll(nullptr);
    return areas;
}
void MainWindow::addAreaCommands() {
    const auto command = [this](const QString& id, const QString& text, const char* shortcut,
                                int step) {
        connect(addCommand(id, text, QKeySequence(shortcut)), &QAction::triggered, this,
                [this, step] { focusNextArea(areas(), step); });
    };
    command("next_area", tr("Next area"), "F6", 1);
    command("previous_area", tr("Previous area"), "Shift+F6", -1);
}
void MainWindow::addTableViewMenu() {
    auto* menu = new QMenu(tr("Table view"), this);
    menu->setObjectName("tableViewMenu");
    const QList<std::pair<QString, QString>> names = {{"tableViewData", tr("Data")},
                                                      {"tableViewStructure", tr("Structure")},
                                                      {"tableViewDdl", tr("DDL")},
                                                      {"tableViewErd", tr("ERD")}};
    QList<QAction*> views;
    for (const auto& [name, text] : names) {
        auto* action = menu->addAction(text);
        action->setObjectName(name);
        action->setCheckable(true);
        connect(action, &QAction::triggered, this, [this, view = int(views.size())] {
            if (auto* object = currentObject())
                object->paneTabs()->viewTabs()->setCurrentIndex(view);
        });
        views.append(action);
    }
    menu->addSeparator();
    const auto step = [this, menu](const QString& id, const QString& text, const char* shortcut,
                                   int delta) {
        auto* action = addCommand(id, text, QKeySequence(shortcut));
        menu->addAction(action);
        connect(action, &QAction::triggered, this, [this, delta] {
            if (auto* object = currentObject())
                object->stepPane(delta);
        });
    };
    step("next_pane", tr("Next view"), "Ctrl+Alt+]", 1);
    step("previous_pane", tr("Previous view"), "Ctrl+Alt+[", -1);
    connect(menu, &QMenu::aboutToShow, this, [this, views] {
        const auto* object = currentObject();
        for (int view = 0; object && view < views.size(); ++view) {
            const auto* tabs = object->paneTabs()->viewTabs();
            views[view]->setText(tabs->tabText(view));
            views[view]->setEnabled(tabs->isTabVisible(view));
            views[view]->setChecked(tabs->currentIndex() == view);
        }
    });
}
QString MainWindow::reconnectName(const SqlEditor& editor) const {
    const auto target = editor.connectionTarget();
    if (target && workspace_->liveConnectionLabel(*target))
        return {};
    return savedConnectionName(editor.property("profileId").toString());
}
QString MainWindow::savedConnectionName(const QString& profileId) const {
    const auto* item =
        savedConnectionsList_ ? savedConnectionsList_->connectionItem(profileId) : nullptr;
    return item ? ConnectionTree::profile(*item).name : QString();
}
void MainWindow::nameConnectionsOfTabs() {
    for (int i = 0; i < editors_->count(); ++i)
        if (auto* explorer = qobject_cast<ObjectExplorer*>(editors_->widget(i)))
            explorer->showReconnect();
}
void MainWindow::syncConnectionButton() {
    const auto* editor = qobject_cast<SqlEditor*>(editors_->currentWidget());
    if (!editor)
        return;
    const auto target = editor->connectionTarget();
    const auto label = target ? workspace_->liveConnectionLabel(*target) : std::nullopt;
    const auto lost = label ? QString() : reconnectName(*editor);
    const auto text = !lost.isEmpty() ? tr("Reconnect to %1…").arg(lost)
                                      : label.value_or(tr("Choose connection"));
    if (connectionButton_->text() == text)
        return;
    connectionButton_->setText(text);
    connectionButton_->setAccessibleName(label ? tr("Connection: %1").arg(*label) : text);
    connectionButton_->updateGeometry();
}
void MainWindow::showConnectionPicker() {
    auto* editor = qobject_cast<SqlEditor*>(editors_->currentWidget());
    if (!editor)
        return;
    if (!connectionPicker_) {
        connectionPicker_ = new design::QuickSearchDialog(this, maxQuickSearchCharacters());
        connectionPicker_->setObjectName("connectionPicker");
        connectionPicker_->setPurpose(tr("Switch connection"), tr("Search connections…"));
        connect(connectionPicker_, &design::QuickSearchDialog::queryChanged, this,
                &MainWindow::renderConnectionPicker);
        connect(connectionPicker_, &design::QuickSearchDialog::activated, this,
                [this](const QString& id) {
                    connectionPicker_->close();
                    auto* target = qobject_cast<SqlEditor*>(editors_->currentWidget());
                    if (target && id == reconnectChoice) {
                        reconnectProfile_(target->property("profileId").toString());
                        return;
                    }
                    if (target)
                        workspace_->changeDocumentConnection(target, id.toULongLong());
                });
    }
    renderConnectionPicker();
    connectionPicker_->openSearch();
}
void MainWindow::renderConnectionPicker() {
    const TextFilter filter(connectionPicker_->query().trimmed());
    const auto* current = qobject_cast<SqlEditor*>(editors_->currentWidget());
    const auto& live = workspace_->liveConnections();
    QList<design::QuickSearchResult> rows;
    const auto lost = current ? reconnectName(*current) : QString();
    if (!lost.isEmpty() && filter.matches(lost))
        rows.append({tr("Connection"),
                     tr("Reconnect to %1").arg(lost),
                     {},
                     QString(reconnectChoice),
                     design::Icon::Refresh});
    for (const auto& connection : live)
        if (filter.matches(connection.label))
            rows.append({tr("Connection"), connection.label,
                         current && current->connectionTarget() == connection.id ? tr("Current")
                                                                                 : QString{},
                         QString::number(connection.id), design::Icon::Database});
    connectionPicker_->setResults(rows);
    using Kind = design::PanelStateKind;
    if (!rows.isEmpty())
        connectionPicker_->setSearchState(Kind::Hidden, {}, false);
    else if (live.isEmpty())
        connectionPicker_->setSearchState(
            Kind::Empty, tr("No open connections.\nOpen a connection from the sidebar."), false);
    else
        connectionPicker_->setSearchState(Kind::NoMatch, tr("No matching connections."), false);
}
}
