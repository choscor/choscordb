#include "app/main_window.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/panel_state/panel_state.h"
#include "design_system/toolbar/bar_layout.h"

#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/main_window_ui_connection.h"
#include "app/main_window_ui_pins.h"
#include "app/main_window_widgets.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/result_filter_bar.h"
#include "app/result_pane.h"
#include "design_system/button/button.h"
#include "design_system/button_group/button_group.h"
#include "design_system/history_row/history_row.h"
#include "design_system/icons.h"
#include "design_system/menu/menu.h"
#include "design_system/navigation_profile_row/navigation_profile_row.h"
#include "design_system/separator/separator.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/tabs/segmented_control.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "design_system/tree/navigation_tree_view.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/saved_sql_tree/saved_sql_tree.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sidebar_section/sidebar_section.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemModel>
#include <QAction>
#include <QApplication>
#include <QDockWidget>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QPalette>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QSignalBlocker>
#include <QSplitter>
#include <QStackedWidget>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QToolBar>
#include <QToolButton>
#include <QTreeView>
#include <QVBoxLayout>
#include <algorithm>
#ifdef CHOSCORDB_DEVELOPMENT_PREVIEW
#include "tools/preview/preview_window.h"
#endif

namespace choscordb {
using namespace main_window_detail;
namespace {
design::Button* addClearHistory(SidebarSection& section) {
    auto* clear = new design::Button({}, &section);
    clear->setObjectName("clearHistory");
    clear->setAccessibleName(MainWindow::tr("Clear history"));
    clear->setToolTip(MainWindow::tr("Clear history…"));
    clear->setVariant(design::ButtonVariant::Ghost);
    clear->setButtonSize(design::ButtonSize::IconSmall);
    clear->setDesignIcon(design::Icon::Trash);
    clear->setEnabled(false);
    section.addAction(clear);
    return clear;
}

QLabel* addHistoryRecordingOff(SidebarSection& section) {
    auto* note = design::createDescription(EngineAdapter::historyRecordingOffNote(), &section);
    note->setObjectName("sidebarHistoryRecordingOff");
    note->hide();
    section.contentLayout()->addWidget(note);
    return note;
}

design::Text* addHistoryStatus(SidebarSection& section) {
    auto* status = design::createPanelStateText({}, &section);
    status->setObjectName("sidebarHistoryStatus");
    section.contentLayout()->addWidget(status);
    return status;
}

QListWidget* createHistoryItems(QWidget* parent) {
    auto* items = new QListWidget(parent);
    items->setObjectName("sidebarHistoryItems");
    items->setAccessibleName(MainWindow::tr("Query history"));
    items->setItemDelegate(new design::RecentHistoryRowDelegate(items));
    items->setMouseTracking(true);
    items->setSpacing(design::spacing(design::Spacing::Half));
    items->setProperty("designSurface", "sidebar");
    return items;
}
}

QWidget* MainWindow::makeStartScreen() {
    auto* start = new QWidget;
    start->setObjectName("startScreen");
    start->setProperty("designSurface", "panel");
    start->setAttribute(Qt::WA_StyledBackground);
    auto* startLayout = new QVBoxLayout(start);
    startLayout->setContentsMargins(0, 0, 0, 0);
    startLayout->addStretch();
    auto* startHint = design::createPanelStateText({}, start);
    startHint->setObjectName("startHint");
    auto* startState = design::createIconPanelState(design::Icon::Database, startHint, start);
    startState->setObjectName("startState");
    startLayout->addWidget(startState);
    auto* startAction = new design::Button({}, start);
    startAction->setObjectName("startAction");
    start->setFocusProxy(startAction);
    startAction->setButtonSize(design::ButtonSize::Default);
    startLayout->addWidget(startAction, 0, Qt::AlignHCenter);
    startLayout->addStretch();
    auto* startFooter = new design::StatusLine(start);
    startFooter->setObjectName("startFooter");
    auto* startStatus = new design::Text({}, startFooter);
    startFooter->configure({nullptr, startStatus}, true);
    startLayout->addWidget(startFooter);
    connect(startAction, &QPushButton::clicked, this, [this] {
        const auto shown = EngineAdapter::startScreen(!workspace_->liveConnections().isEmpty());
        findChild<QAction*>(shown.newQuery ? "newQuery" : "newConnection")->trigger();
    });
    showStart_ = [this, startHint, startAction, startFooter] {
        const auto shown =
            EngineAdapter::startScreen(workspace_ && !workspace_->liveConnections().isEmpty());
        design::showPanelState(startHint, design::PanelStateKind::Empty, shown.message);
        startAction->setText(shown.action);
        startFooter->setContent({{}, shown.status, {}, {}, {}, {}},
                                design::StatusLine::State::Neutral);
    };
    showStart_();
    return start;
}
MainWindow::Ui MainWindow::buildUi() {
    resize(design::layoutMetrics().defaultWorkspaceWidth,
           design::layoutMetrics().defaultWorkspaceHeight);
    setMinimumSize(design::layoutMetrics().minimumWorkspaceWidth,
                   design::layoutMetrics().minimumWorkspaceHeight);
    auto* newQuery = addCommand("new_query", tr("New query"), QKeySequence::New, "newQuery");
    auto* newConnection = addMenuItem("newConnection", tr("New connection…"));
    addConnectionCommands();
    auto* open = addOpenCommands();
    auto* save = addCommand("save_sql_file", tr("Save"), QKeySequence::Save, "saveSql");
    auto* saveAs = addMenuItem("saveSqlAs", tr("Save as…"));
    addTabCommands();
    addEditCommands();
    addDatabaseCommands();
    addWindowCommands();
    addHelpCommands();
    auto* quickSwitch =
        addCommand("quick_search", tr("Quick search…"), QKeySequence("Ctrl+P"), "quickSwitch");
    connect(quickSwitch, &QAction::triggered, this, &MainWindow::showQuickSearch);
#ifdef CHOSCORDB_DEVELOPMENT_PREVIEW
    auto* previewAction = addMenuItem("openDesignSystemPreview", tr("Design system preview…"));
    previewAction->setObjectName("openDesignSystemPreview");
    connect(previewAction, &QAction::triggered, this, [this] {
        auto* preview = findChild<design::PreviewWindow*>(QString{}, Qt::FindDirectChildrenOnly);
        if (!preview) {
            preview = new design::PreviewWindow(this);
            preview->setAttribute(Qt::WA_DeleteOnClose);
        }
        preview->show();
        preview->raise();
        preview->activateWindow();
    });
#endif
    auto* navigator = new QDockWidget(tr("Connections"), this);
    navigator->setObjectName("navigator");
    navigator->setFeatures(QDockWidget::NoDockWidgetFeatures);
    navigator->setAllowedAreas(Qt::LeftDockWidgetArea);
    navigator->setTitleBarWidget(new QWidget(navigator));
    auto* navBody = new QWidget(navigator);
    navBody->setObjectName("navigatorBody");
    navBody->setProperty("designSurface", "sidebar");
    navBody->setAttribute(Qt::WA_StyledBackground);
    auto* navLayout = new QVBoxLayout(navBody);
    auto* connectionSection = new SidebarSection(tr("Connections"), navBody);
    connectionSection->titleLabel()->setObjectName("navigatorTitle");
    auto* addConnection = new design::Button(tr("+"), navBody);
    addConnection->setObjectName("navigatorAddConnection");
    addConnection->setAccessibleName(tr("New connection…"));
    addConnection->setToolTip(tr("New connection…"));
    auto* refreshNavigator = new design::Button(tr("↻"), navBody);
    refreshNavigator->setObjectName("navigatorRefresh");
    refreshNavigator->setAccessibleName(tr("Refresh"));
    refreshNavigator->setToolTip(tr("Refresh"));
    refreshNavigator->setEnabled(false);
    for (auto* button : {addConnection, refreshNavigator}) {
        button->setText({});
        button->setVariant(design::ButtonVariant::Ghost);
        button->setButtonSize(design::ButtonSize::IconSmall);
    }
    navLayout->setContentsMargins(0, design::spacing(design::Spacing::One), 0,
                                  design::spacing(design::Spacing::Two));
    navLayout->setSpacing(design::spacing(design::Spacing::One));
    auto* sidebarTabs = new design::SegmentedControl(navBody);
    sidebarTabs->setObjectName("sidebarTabs");
    const int sidebarInset = design::spacing(design::Spacing::OneHalf);
    auto* sidebarPanels = new QStackedWidget(navBody);
    sidebarPanels->setObjectName("sidebarPanels");
    for (const auto& tab : {QPair{QStringLiteral("sidebarConnections"), tr("Connections")},
                            QPair{QStringLiteral("sidebarSaved"), tr("Saved queries")},
                            QPair{QStringLiteral("sidebarHistory"), tr("Query history")}}) {
        auto* button = new design::Button({}, sidebarTabs);
        button->setObjectName(tab.first);
        button->setAccessibleName(tab.second);
        button->setToolTip(tab.second);
        button->setDesignIcon(tab.first == "sidebarConnections" ? design::Icon::Database
                              : tab.first == "sidebarSaved"     ? design::Icon::File
                                                                : design::Icon::Code);
        const int index = sidebarTabs->segmentCount();
        connect(button, &QPushButton::clicked, sidebarPanels, [sidebarPanels, navBody, index] {
            sidebarPanels->setCurrentIndex(index);
            for (auto* other : navBody->findChildren<QPushButton*>()) {
                if (other->objectName().startsWith("sidebar"))
                    other->setChecked(
                        other->objectName() ==
                        QStringList{"sidebarConnections", "sidebarSaved", "sidebarHistory"}.at(
                            index));
            }
        });
        sidebarTabs->addSegment(button);
    }
    auto* sidebarTabsRow = new QHBoxLayout;
    sidebarTabsRow->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    sidebarTabsRow->addWidget(sidebarTabs);
    navLayout->addLayout(sidebarTabsRow);
    auto* connectionsPanel = new QWidget(sidebarPanels);
    connectionsPanel->setObjectName("connectionsPanel");
    auto* connectionsScroll =
        design::DialogSections::createFormScroll(connectionsPanel, sidebarPanels);
    connectionsScroll->setObjectName("connectionsScroll");
    connectionsScroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    auto* connectionsLayout = new QVBoxLayout(connectionsPanel);
    connectionsLayout->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    connectionsLayout->setSpacing(design::spacing(design::Spacing::Four));
    connectionSection->addAction(refreshNavigator);
    connectionSection->addAction(addConnection);
    connectionsLayout->addWidget(connectionSection);
    auto* savedConnections = new ConnectionTree(navBody);
    savedConnections->setObjectName("savedConnections");
    savedConnections->setAccessibleName(tr("Saved database connections"));
    savedConnections->setProperty("designSurface", "sidebar");
    savedConnections->setMouseTracking(true);
    savedConnections->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Fixed);
    savedConnections->setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    savedConnections->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    new SidebarConnectionTreeScroll(savedConnections, connectionsScroll);
    new SidebarWheelForwarder(connectionsScroll, savedConnections->viewport());
    auto* connectionsEmpty = design::createPanelStateText(
        EngineAdapter::panelPresentation(PanelKind::Connections, PanelState::Empty).message,
        connectionSection);
    connectionsEmpty->setObjectName("sidebarConnectionsEmpty");
    connectionSection->contentLayout()->addWidget(connectionsEmpty);
    const auto updateConnectionsEmpty = [savedConnections, connectionsEmpty] {
        connectionsEmpty->setVisible(savedConnections->topLevelItemCount() == 0);
    };
    connect(savedConnections, &ConnectionTree::contentsReplaced, connectionsEmpty,
            updateConnectionsEmpty);
    connectionSection->contentLayout()->addWidget(savedConnections);
    const auto pinned = buildPinnedSidebar(navBody, connectionsLayout);
    auto* pinnedSection = pinned.section;
    auto* pinnedList = pinned.list;
    auto* pinnedEmpty = pinned.empty;
    auto* objectSection = new SidebarSection(tr("Schema & objects"), navBody);
    objectSection->setObjectName("sidebarObjectsSection");
    connectionsLayout->addWidget(objectSection);
    connectionsLayout->addStretch(1);
    auto* filter = new FilterField;
    filter->setObjectName("navigatorFilter");
    filter->setPlaceholderText(tr("Filter objects…"));
    filter->setAccessibleName(tr("Filter database objects"));
    objectSection->contentLayout()->addWidget(filter);
    auto* tree = new design::NavigationTreeView;
    tree->setObjectName("databaseNavigator");
    auto* navigatorIcons = new NavigatorIconDelegate(tree);
    navigatorIcons->connectionIcon = [this](quint64 connection) {
        const auto driver = workspace_ ? workspace_->driverForConnection(connection) : QString{};
        return design::driverIcon(driver);
    };
    tree->setItemDelegate(navigatorIcons);
    tree->setAccessibleName(tr("Database navigator"));
    tree->setHeaderHidden(true);
    tree->setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    tree->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    tree->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Fixed);
    tree->setUniformRowHeights(true);
    new SidebarWheelForwarder(connectionsScroll, pinnedList->viewport());
    new SidebarWheelForwarder(connectionsScroll, tree->viewport());
    auto* objectsEmpty = design::createPanelStateText({}, objectSection);
    objectsEmpty->setObjectName("sidebarObjectsEmpty");
    objectSection->contentLayout()->addWidget(objectsEmpty);
    objectSection->contentLayout()->addWidget(tree);
    objectSection->contentLayout()->addStretch(1);
    connectionsScroll->setWidget(connectionsPanel);
    sidebarPanels->addWidget(connectionsScroll);
    auto* savedPanel = new QWidget(sidebarPanels);
    savedPanel->setObjectName("savedPanel");
    auto* savedLayout = new QVBoxLayout(savedPanel);
    savedLayout->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    auto* savedSection = new SidebarSection(tr("Saved queries"), savedPanel);
    savedSection->setObjectName("sidebarSavedSection");
    savedLayout->addWidget(savedSection);
    auto* savedSearch = new FilterField(savedSection);
    savedSearch->setObjectName("sidebarSavedSearch");
    savedSearch->setPlaceholderText(tr("Filter saved queries…"));
    savedSearch->setAccessibleName(tr("Filter saved queries"));
    savedSection->contentLayout()->addWidget(savedSearch);
    auto* savedStatus = design::createPanelStateText({}, savedSection);
    savedStatus->setObjectName("sidebarSavedStatus");
    savedSection->contentLayout()->addWidget(savedStatus);
    auto* savedFiles = new SavedSqlTree(savedSection);
    savedFiles->setObjectName("sidebarSavedFiles");
    savedFiles->setAccessibleName(tr("Saved queries"));
    savedFiles->setHeaderHidden(true);
    savedFiles->setItemDelegate(new NavigatorIconDelegate(savedFiles));
    savedSection->contentLayout()->addWidget(savedFiles, 1);
    sidebarPanels->addWidget(savedPanel);
    auto* historyPanel = new QWidget(sidebarPanels);
    historyPanel->setObjectName("historyPanel");
    auto* historyLayout = new QVBoxLayout(historyPanel);
    historyLayout->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    auto* historySection = new SidebarSection(tr("Query history"), historyPanel);
    historySection->setObjectName("sidebarHistorySection");
    auto* clearHistory = addClearHistory(*historySection);
    historyLayout->addWidget(historySection);
    const auto alignSidebarHeadings = [connectionSection, savedSection, historySection,
                                       addConnection] {
        for (auto* section : {connectionSection, savedSection, historySection})
            section->titleLabel()->setMinimumHeight(addConnection->sizeHint().height());
    };
    alignSidebarHeadings();
    auto* historySearch = new FilterField(historySection);
    historySearch->setObjectName("sidebarHistorySearch");
    historySearch->setPlaceholderText(tr("Filter query history…"));
    historySearch->setAccessibleName(tr("Filter query history"));
    historySection->contentLayout()->addWidget(historySearch);
    auto* historyRecordingOff = addHistoryRecordingOff(*historySection);
    auto* historyStatus = addHistoryStatus(*historySection);
    auto* historyItems = createHistoryItems(historySection);
    historySection->contentLayout()->addWidget(historyItems, 1);
    sidebarPanels->addWidget(historyPanel);
    navLayout->addWidget(sidebarPanels, 1);
    navBody->findChild<QPushButton*>("sidebarConnections")->setChecked(true);
    navigator->setWidget(navBody);
    addDockWidget(Qt::LeftDockWidgetArea, navigator);
    resizeDocks({navigator}, {static_cast<int>(AppearanceLayout{}.navigatorWidth)}, Qt::Horizontal);
    auto* toggleSidebar =
        addCommand("toggle_sidebar", tr("Show sidebar"), QKeySequence("Ctrl+B"), "toggleSidebar");
    toggleSidebar->setCheckable(true);
    toggleSidebar->setChecked(true);
    connect(toggleSidebar, &QAction::toggled, navigator, &QWidget::setVisible);
    const auto showPanel = [toggleSidebar, navBody](const QString& panel) {
        toggleSidebar->setChecked(true);
        navBody->findChild<QPushButton*>(panel)->click();
    };
    connect(addMenuItem("focusConnections", tr("Connections")), &QAction::triggered, tree,
            [showPanel, tree] {
                showPanel("sidebarConnections");
                tree->setFocus();
            });
    connect(addMenuItem("showSaved", tr("Saved queries")), &QAction::triggered, savedFiles,
            [showPanel, savedFiles] {
                showPanel("sidebarSaved");
                savedFiles->setFocus();
            });
    connect(addMenuItem("showHistory", tr("Query history")), &QAction::triggered, historyItems,
            [showPanel, historyItems] {
                showPanel("sidebarHistory");
                historyItems->setFocus();
            });
    addScreenCommands();
    auto* resetLayout = addMenuItem("resetLayout", tr("Reset layout"));
    auto* central = new QWidget;
    central->setObjectName("sqlScreen");
    central->setProperty("designSurface", "panel");
    auto* layout = new QVBoxLayout(central);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    auto* toolbar = new QToolBar(tr("Query controls"));
    toolbar->setObjectName("queryToolbar");
    toolbar->setProperty("designToolbarVariant", "workspace");
    toolbar->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
    auto* run = addCommand("run_statement", tr("Run"), QKeySequence("Ctrl+Return"), "runStatement");
    run->setEnabled(false);
    auto* runAll =
        addCommand("run_all", tr("Run all"), QKeySequence("Ctrl+Shift+Return"), "runAll");
    runAll->setEnabled(false);
    auto* explain = addCommand("explain_statement", tr("Explain"), QKeySequence("Ctrl+Alt+E"),
                               "explainStatement");
    explain->setEnabled(false);
    auto* runGroup = new design::ButtonGroup(Qt::Horizontal, toolbar);
    auto* runButton = new design::Button(tr("Run"), runGroup);
    runButton->setDesignIcon(design::Icon::Run);
    runButton->setVariant(design::ButtonVariant::Default);
    runButton->setObjectName("runStatementButton");
    runButton->setAccessibleName(run->text());
    runButton->setButtonSize(design::ButtonSize::Small);
    runButton->setEnabled(false);
    auto* runMode = new design::Button({}, runGroup);
    runMode->setDesignIcon(design::Icon::CaretDown);
    runMode->setVariant(design::ButtonVariant::Default);
    runMode->setObjectName("runModeButton");
    runMode->setAccessibleName(tr("Run options"));
    runMode->setToolTip(tr("Run options"));
    runMode->setButtonSize(design::ButtonSize::IconSmall);
    runMode->setEnabled(false);
    auto* runMenu = new QMenu(runMode);
    runMenu->setObjectName("runModeMenu");
    runMenu->addAction(run);
    runMenu->addAction(runAll);
    runMenu->addAction(explain);
    runMenu->addSeparator();
    auto* stopOnFirstError = addMenuItem("stopOnFirstError", tr("Stop on first error"));
    runMenu->addAction(stopOnFirstError);
    stopOnFirstError->setCheckable(true);
    stopOnFirstError->setEnabled(false);
    runMode->setMenu(runMenu);
    runGroup->addButton(runButton);
    runGroup->addButton(runMode);
    auto* runSlot = toolbar->addWidget(runGroup);
    connect(runButton, &QPushButton::clicked, run, &QAction::trigger);
    connect(run, &QAction::changed, runButton, [run, runButton, runMode] {
        runButton->setEnabled(run->isEnabled());
        runMode->setEnabled(run->isEnabled());
        runButton->setToolTip(run->text() + " · " +
                              run->shortcut().toString(QKeySequence::NativeText));
    });
    auto* cancel = addCommand("cancel_query", tr("Stop"), QKeySequence(Qt::CTRL | Qt::Key_Period));
    cancel->setEnabled(false);
    auto* cancelButton = new design::Button(tr("Stop"), toolbar);
    cancelButton->setDesignIcon(design::Icon::Cancel);
    cancelButton->setToolTip(cancel->text());
    cancelButton->setObjectName("cancelQueryButton");
    cancelButton->setAccessibleName(cancel->text());
    cancelButton->setButtonSize(design::ButtonSize::Small);
    cancelButton->setVariant(design::ButtonVariant::Outline);
    cancelButton->setMinimumWidth(runGroup->sizeHint().width());
    cancelButton->setEnabled(false);
    auto* cancelSlot = toolbar->addWidget(cancelButton);
    const auto connectionToolbar = buildConnectionToolbar(toolbar);
    connectionButton_ = connectionToolbar.connection;
    cancelSlot->setVisible(false);
    connect(cancelButton, &QPushButton::clicked, cancel, &QAction::trigger);
    connect(cancel, &QAction::changed, cancelButton, [cancel, cancelButton, cancelSlot, runSlot] {
        cancelButton->setEnabled(cancel->isEnabled());
        runSlot->setVisible(!cancel->isEnabled());
        cancelSlot->setVisible(cancel->isEnabled());
        cancelButton->setAccessibleName(cancel->text());
        cancelButton->setToolTip(cancel->text() + " · " +
                                 cancel->shortcut().toString(QKeySequence::NativeText));
    });
    auto* querySettings = addMenuItem("querySettings", tr("Query settings…"));
    const auto refreshIcons = [this, addConnection, refreshNavigator, toolbar] {
        const auto resolved = theme_->resolvedTheme();
        toolbar->setIconSize(QSize(design::dimension(design::Dimension::Icon),
                                   design::dimension(design::Dimension::Icon)));
        setWindowIcon(design::themedIcon(design::Icon::AppMark, resolved.colors.brand,
                                         design::dimension(design::Dimension::Icon)));
        refreshNavigator->setDesignIcon(design::Icon::Refresh);
        addConnection->setDesignIcon(design::Icon::Add);
    };
    connect(theme_, &design::ThemeManager::themeChanged, this, refreshIcons);
    refreshIcons();
    auto* splitter = new QSplitter(Qt::Vertical);
    splitter->setObjectName("workspaceSplitter");
    splitter->setChildrenCollapsible(false);
    auto* workspaceTabs = new WorkspaceTabs;
    editors_ = workspaceTabs;
    editors_->setObjectName("editorTabs");
    connect(theme_, &design::ThemeManager::themeChanged, editors_, [this] {
        for (int index = 0; index < editors_->count(); ++index) {
            const auto* explorer = qobject_cast<ObjectExplorer*>(editors_->widget(index));
            const auto kind = explorer ? explorer->property("objectType").toString() : QString{};
            const auto role = explorer ? objectKindIcon(kind) : design::Icon::Code;
            editors_->setTabIcon(index,
                                 design::themedIcon(role, theme_->resolvedTheme().colors.textSubtle,
                                                    design::dimension(design::Dimension::Icon)));
        }
    });
    connect(editors_, &QTabWidget::currentChanged, this, [this, workspaceTabs] {
        if (activeDocument_ && editors_->currentWidget() != activeDocument_ &&
            !allowDocumentChange()) {
            const QSignalBlocker blocker(editors_);
            editors_->setCurrentWidget(activeDocument_);
            activeDocument_->setFocus();
            return;
        }
        activeDocument_ = editors_->currentWidget();
        if (auto* object = qobject_cast<ObjectExplorer*>(editors_->currentWidget())) {
            lastObjectTab_ = object;
            object->activateRestoredObject();
        }
        const bool sql = qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr;
        if (sql)
            lastSqlDocument_ = qobject_cast<SqlEditor*>(editors_->currentWidget());
        workspaceTabs->workspaceBar()->setHeaderVisible(
            sql || workspaceTabs->workspaceBar()->property("recoveryActive").toBool());
        if (sqlResultArea_)
            sqlResultArea_->setVisible(sql && !resultsHidden_);
        if (search_ && !sql)
            search_->hide();
        completion_->setEditor(qobject_cast<SqlEditor*>(editors_->currentWidget()));
        if (workspace_)
            workspace_->documentChanged();
    });
    editors_->setTabsClosable(true);
    editors_->setMovable(true);
    editors_->setDocumentMode(true);
    connect(workspaceTabs->addButton(), &QPushButton::clicked, newQuery, &QAction::trigger);
    editors_->tabBar()->setUsesScrollButtons(true);
    editors_->tabBar()->setExpanding(false);
    editors_->tabBar()->setElideMode(Qt::ElideMiddle);
    editors_->tabBar()->setProperty("designTabVariant", "document");
    new HoveredTabCloseVisibility(editors_->tabBar());
    new DocumentTabGestures(editors_);
    editors_->tabBar()->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(editors_->tabBar(), &QWidget::customContextMenuRequested, this,
            [this](const QPoint& position) {
                auto* bar = editors_->tabBar();
                const int clicked = bar->tabAt(position);
                if (clicked < 0)
                    return;
                auto* menu = new QMenu(this);
                menu->setObjectName("editorTabContextMenu");
                menu->setAttribute(Qt::WA_DeleteOnClose);
                const auto addCloseAction = [this, menu](const QString& label,
                                                         const QList<QPointer<QWidget>>& targets) {
                    auto* action = menu->addAction(label);
                    action->setEnabled(!targets.isEmpty());
                    connect(action, &QAction::triggered, this,
                            [this, targets] { closeTabs(targets); });
                };
                QList<QPointer<QWidget>> all, right;
                for (int index = editors_->count() - 1; index >= 0; --index) {
                    all.append(editors_->widget(index));
                    if (index > clicked)
                        right.append(editors_->widget(index));
                }
                addCloseAction(tr("Close"), {editors_->widget(clicked)});
                addCloseAction(tr("Close others"), otherTabs(clicked));
                addCloseAction(tr("Close all"), all);
                addCloseAction(tr("Close tabs to the right"), right);
                if (auto* editor = qobject_cast<SqlEditor*>(editors_->widget(clicked));
                    editor && workspace_) {
                    menu->addSeparator();
                    auto* change = menu->addMenu(tr("Switch connection"));
                    change->setObjectName("changeConnectionMenu");
                    const auto& live = workspace_->liveConnections();
                    change->menuAction()->setEnabled(!live.isEmpty());
                    const QPointer<SqlEditor> target(editor);
                    for (const auto& connection : live) {
                        auto* action = change->addAction(design::literalText(connection.label));
                        action->setCheckable(true);
                        action->setChecked(editor->connectionTarget() == connection.id);
                        connect(action, &QAction::triggered, this, [this, target, connection] {
                            if (target)
                                workspace_->changeDocumentConnection(target, connection.id);
                        });
                    }
                }
                design::popupContextMenu(*menu, bar->mapToGlobal(position));
            });
    addNavigationCommands();
    auto* editorPane = new QWidget;
    auto* editorPaneLayout = new QVBoxLayout(editorPane);
    editorPaneLayout->setContentsMargins(0, 0, 0, 0);
    editorPaneLayout->setSpacing(0);
    editorPaneLayout->addWidget(editors_, 1);
    auto* toolbarHost = new QWidget;
    toolbarHost->setObjectName("queryToolbarContainer");
    toolbarHost->setProperty("designToolbarSurface", "workspace");
    auto* toolbarLayout = new QVBoxLayout(toolbarHost);
    toolbarLayout->setContentsMargins(
        design::spacing(design::Spacing::One), design::spacing(design::Spacing::One),
        design::spacing(design::Spacing::One), design::spacing(design::Spacing::One));
    toolbarLayout->setSpacing(0);
    toolbarLayout->addWidget(toolbar);
    workspaceTabs->workspaceBar()->setHeader(toolbarHost);
    splitter->addWidget(editorPane);
    auto* resultArea = new QWidget;
    auto* resultAreaLayout = new QVBoxLayout(resultArea);
    resultAreaLayout->setContentsMargins(0, 0, 0, 0);
    resultAreaLayout->setSpacing(0);
    auto* header = new QWidget(resultArea);
    header->setObjectName("sqlResultPaneHeader");
    const auto pane = createResultPane(
        {.views = "sqlResultViews",
         .grid = "queryResults",
         .messages = "queryMessages",
         .footer = "sqlResultFooter",
         .summary = "executionSummary",
         .outcome = "executionStateCompact",
         .duration = "executionDuration",
         .page = "executionPage",
         .rows = "executionRows",
         .previous = "previousPage",
         .next = "nextPage",
         .exportResult = "exportResult",
         .editReason = "queryResultEditReason",
         .addRow = "queryResultAddRow",
         .rowCommands = "queryResult",
         .edits = {"queryResultEditBar", "queryResultEditSummary", "queryResultUndoEdit",
                   "queryResultRedoEdit", "queryResultDiscardEdits", "queryResultApplyEdits"}},
        {tr("Query results"), tr("Query messages"), tr("Disconnected")}, resultArea, header);
    pane.summary->setAccessibleName(
        tr("Execution status: %1").arg(EngineAdapter::queryPresentation(QueryState::Idle).message));
    pane.outcome->setText(tr("Disconnected"));
    pane.grid->horizontalHeader()->setResizeContentsPrecision(50);
    pane.grid->verticalHeader()->setResizeContentsPrecision(50);
    auto* resultTabs = createResultTabs(pane.views, "sqlResultPaneTabs", header);
    auto* statementResults = new QTabBar(header);
    statementResults->setObjectName("sqlStatementResultTabs");
    statementResults->setAccessibleName(tr("Statement results"));
    statementResults->setExpanding(false);
    auto* headerLayout = new design::BarLayout(header);
    headerLayout->setContentsMargins(
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One),
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One));
    headerLayout->setSpacing(design::spacing(design::Spacing::Two));
    headerLayout->addWidget(resultTabs);
    headerLayout->addWidget(statementResults);
    headerLayout->addWidget(pane.filter, 1);
    headerLayout->addSpacerItem(new QSpacerItem(0, 0, QSizePolicy::Expanding));
    headerLayout->addWidget(pane.editReason);
    headerLayout->addWidget(pane.addRow);
    pane.addActionsTo(*headerLayout);
    pane.chainTabOrder({resultTabs, statementResults, pane.filter, pane.addRow});
    resultAreaLayout->addWidget(header);
    resultAreaLayout->addWidget(pane.views, 1);
    const auto footerRow = buildResultFooterRow(pane.footer);
    resultAreaLayout->addWidget(footerRow.row);
    splitter->addWidget(resultArea);
    sqlResultArea_ = resultArea;
    splitter->setSizes({design::layoutMetrics().initialEditorHeight,
                        design::layoutMetrics().initialResultsHeight});
    layout->addWidget(splitter);
    search_ = new SearchPanel(
        [this] { return qobject_cast<SqlEditor*>(editors_->currentWidget()); }, this);
    editorPaneLayout->addWidget(search_);
    addSearchCommands();
    addQueryCommands();
    const auto shared = [this](const char* name) { return findChild<QAction*>(name); };
    editorContextActions_ = {run,
                             runAll,
                             nullptr,
                             shared("command_undo"),
                             shared("command_redo"),
                             nullptr,
                             shared("command_cut"),
                             shared("command_copy"),
                             shared("command_paste"),
                             nullptr,
                             shared("command_find"),
                             shared("command_replace"),
                             shared("completeSql")};
    connectionToolbar.queryOptions->addMenu(connectionToolbar.rowLimit);
    connectionToolbar.queryOptions->addSeparator();
    connectionToolbar.queryOptions->addAction(shared("command_switch_database"));
    connectionToolbar.queryOptions->addMenu(connectionToolbar.safetyLevel);
    connectionToolbar.queryOptions->addSeparator();
    connectionToolbar.queryOptions->addAction(querySettings);
    connect(editors_, &QTabWidget::currentChanged, search_, &SearchPanel::editorChanged);
    screens_ = new QStackedWidget(this);
    screens_->setObjectName("centralScreens");
    screens_->addWidget(makeStartScreen());
    screens_->addWidget(central);
    auto* object = new QWidget;
    object->setObjectName("objectScreen");
    auto* objectLayout = new QVBoxLayout(object);
    auto* objectHint = design::createPanelStateText(
        EngineAdapter::panelPresentation(PanelKind::ObjectSelection, PanelState::Empty).message,
        object);
    objectLayout->addWidget(objectHint);
    screens_->addWidget(object);
    auto* centralHost = new QWidget(this);
    auto* centralHostLayout = new QVBoxLayout(centralHost);
    centralHostLayout->setContentsMargins(0, 0, 0, 0);
    centralHostLayout->setSpacing(0);
    toast_ = new ToastRegion;
    auto* toast = toast_;
    centralHostLayout->addWidget(screens_, 1);
    setCentralWidget(centralHost);
    toast_->attachTo(this);
    return {
        .newQuery = newQuery,
        .open = open,
        .save = save,
        .saveAs = saveAs,
        .newConnection = newConnection,
        .navigator = navigator,
        .addConnection = addConnection,
        .refreshNavigator = refreshNavigator,
        .sidebarPanels = sidebarPanels,
        .savedConnections = savedConnections,
        .pinnedSection = pinnedSection,
        .pinnedList = pinnedList,
        .pinnedEmpty = pinnedEmpty,
        .filter = filter,
        .tree = tree,
        .objectsEmpty = objectsEmpty,
        .objectSection = objectSection,
        .savedSearch = savedSearch,
        .savedSection = savedSection,
        .savedStatus = savedStatus,
        .savedFiles = savedFiles,
        .historySearch = historySearch,
        .historySection = historySection,
        .historyStatus = historyStatus,
        .historyRecordingOff = historyRecordingOff,
        .historyItems = historyItems,
        .clearHistory = clearHistory,
        .resetLayout = resetLayout,
        .toolbar = toolbar,
        .run = run,
        .runAll = runAll,
        .cancel = cancel,
        .cancelButton = cancelButton,
        .querySettings = querySettings,
        .splitter = splitter,
        .workspaceTabs = workspaceTabs,
        .toolbarHost = toolbarHost,
        .result = pane,
        .resultHeader = header,
        .statementResults = statementResults,
        .stopOnFirstError = stopOnFirstError,
        .rowLimit = connectionToolbar.rowLimit,
        .safetyLevel = connectionToolbar.safetyLevel,
        .explain = explain,
        .connectionTag = footerRow.connectionTag,
        .connectionToneLine = footerRow.connectionToneLine,
        .toast = toast,
    };
}
}
