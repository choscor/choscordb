#include "app/error_feedback.h"
#include "app/main_window.h"
#include "design_system/panel_state/panel_state.h"

#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/main_window_ui_connection.h"
#include "app/main_window_ui_pins.h"
#include "app/main_window_widgets.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/result_column_header.h"
#include "app/result_pane_tabs.h"
#include "design_system/button/button.h"
#include "design_system/button_group/button_group.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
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
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/saved_sql_tree/saved_sql_tree.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sidebar_section/sidebar_section.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemModel>
#include <QAction>
#include <QApplication>
#include <QComboBox>
#include <QDesktopServices>
#include <QDockWidget>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QKeySequence>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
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
#include <QUrl>
#include <QVBoxLayout>
#include <algorithm>
#ifdef CHOSCORDB_DEVELOPMENT_PREVIEW
#include "tools/preview/preview_window.h"
#endif

namespace choscordb {
using namespace main_window_detail;

MainWindow::Ui MainWindow::buildUi() {
    resize(design::layoutMetrics().defaultWorkspaceWidth,
           design::layoutMetrics().defaultWorkspaceHeight);
    setMinimumSize(design::layoutMetrics().minimumWorkspaceWidth,
                   design::layoutMetrics().minimumWorkspaceHeight);
    auto* fileMenu = menuBar()->addMenu(tr("&File"));
    auto* newQuery = fileMenu->addAction(tr("New query"));
    newQuery->setObjectName("newQuery");
    newQuery->setShortcut(QKeySequence::New);
    auto* newConnection = fileMenu->addAction(tr("New connection…"));
    auto* open = fileMenu->addAction(tr("Open SQL file…"));
    open->setShortcut(QKeySequence::Open);
    auto* save = fileMenu->addAction(tr("Save SQL file…"));
    save->setObjectName("saveSql");
    auto* saveAs = fileMenu->addAction(tr("Save SQL file as…"));
    saveAs->setObjectName("saveSqlAs");
    addRunSqlFileAction(fileMenu);
    save->setShortcut(QKeySequence::Save);
    auto* closeTab = fileMenu->addAction(tr("Close tab"));
    closeTab->setObjectName("closeWorkspaceTab");
    closeTab->setShortcut(QKeySequence::Close);
    connect(closeTab, &QAction::triggered, this, [this] {
        if (editors_ && editors_->currentIndex() >= 0)
            emit editors_->tabCloseRequested(editors_->currentIndex());
    });
    fileMenu->addSeparator();
    auto* quit =
        fileMenu->addAction(tr("Quit"), QKeySequence::Quit, qApp, &QApplication::closeAllWindows);
    quit->setObjectName("quit");
    quit->setMenuRole(QAction::QuitRole);
    preferences_->addAction("quit", quit, false);
    preferences_->addAction("new_query", newQuery);
    preferences_->addAction("open_sql_file", open);
    preferences_->addAction("save_sql_file", save);
    preferences_->addAction("close_tab", closeTab);
    auto* editMenu = menuBar()->addMenu(tr("&Edit"));
    QList<QAction*> editingActions;
    auto editorAction = [this, editMenu, &editingActions](const QString& id, const QString& title,
                                                          QKeySequence shortcut, auto method) {
        auto* action = editMenu->addAction(title);
        action->setShortcut(shortcut);
        preferences_->addAction(id, action);
        editingActions.append(action);
        action->setShortcutContext(Qt::WidgetWithChildrenShortcut);
        connect(action, &QAction::triggered, this, [this, method] {
            if (!editors_->isEnabled())
                return;
            if (auto* e = qobject_cast<SqlEditor*>(editors_->currentWidget());
                e && showScreen(Screen::Sql))
                (e->*method)();
        });
    };
    editorAction("undo", tr("Undo"), QKeySequence::Undo, &SqlEditor::undo);
    editorAction("redo", tr("Redo"), QKeySequence::Redo, &SqlEditor::redo);
    editMenu->addSeparator();
    editorAction("cut", tr("Cut"), QKeySequence::Cut, &SqlEditor::cut);
    editorAction("copy", tr("Copy"), QKeySequence::Copy, &SqlEditor::copy);
    editorAction("paste", tr("Paste"), QKeySequence::Paste, &SqlEditor::paste);
    auto* queryMenu = menuBar()->addMenu(tr("&Query"));

    auto* viewMenu = menuBar()->addMenu(tr("&View"));
    viewMenu->setObjectName("viewMenu");
#ifdef Q_OS_MACOS
    auto* windowMenu = menuBar()->addMenu(tr("&Window"));
    windowMenu->setObjectName("windowMenu");
#else
    auto* windowMenu = new QMenu(this);
#endif
    auto* minimizeWindow = windowMenu->addAction(tr("Minimize"));
    minimizeWindow->setObjectName("minimizeWindow");
    minimizeWindow->setShortcut(QKeySequence(Qt::CTRL | Qt::Key_M));
    connect(minimizeWindow, &QAction::triggered, this, &QWidget::showMinimized);
    preferences_->addAction("minimize_window", minimizeWindow);
    auto* zoomWindow = windowMenu->addAction(tr("Zoom"));
    zoomWindow->setObjectName("zoomWindow");
    connect(zoomWindow, &QAction::triggered, this, [this] {
        if (isMaximized())
            showNormal();
        else
            showMaximized();
    });
    windowMenu->addSeparator();
    auto* bringAllWindowsToFront = windowMenu->addAction(tr("Bring all to front"));
    bringAllWindowsToFront->setObjectName("bringAllWindowsToFront");
    connect(bringAllWindowsToFront, &QAction::triggered, this, [this] {
        auto* active = QApplication::activeWindow();
        for (auto* window : QApplication::topLevelWidgets()) {
            if (window->isVisible() && !window->isMinimized())
                window->raise();
        }
        (active ? active : this)->activateWindow();
    });
#ifndef Q_OS_MACOS
    addActions(windowMenu->actions());
#endif
    auto* helpMenu = menuBar()->addMenu(tr("&Help"));
    helpMenu->setObjectName("helpMenu");
    auto* documentation = helpMenu->addAction(tr("ChoscorDB help"));
    documentation->setObjectName("openDocumentation");
    documentation->setMenuRole(QAction::NoRole);
    connect(documentation, &QAction::triggered, this,
            [] { QDesktopServices::openUrl(QUrl("https://github.com/choscor/choscordb#readme")); });
    helpMenu->addSeparator();
    auto* diagnostics = helpMenu->addAction(tr("Export diagnostics…"));
    diagnostics->setObjectName("exportDiagnostics");
    connect(diagnostics, &QAction::triggered, this, &MainWindow::showDiagnosticsExport);
    auto* about = helpMenu->addAction(tr("About ChoscorDB"));
    about->setObjectName("aboutChoscorDB");
    about->setMenuRole(QAction::AboutRole);
    connect(about, &QAction::triggered, this, [this] {
        auto* dialog = findChild<ConfirmationDialog*>("aboutChoscorDBDialog");
        if (!dialog) {
            const auto version = QApplication::applicationVersion();
            const auto text = version.isEmpty() ? tr("ChoscorDB") : tr("ChoscorDB %1").arg(version);
            dialog = new ConfirmationDialog(QMessageBox::Information, tr("About ChoscorDB"), text,
                                            QMessageBox::Ok, this);
            dialog->setObjectName("aboutChoscorDBDialog");
            dialog->setAttribute(Qt::WA_DeleteOnClose);
        }
        dialog->open();
        dialog->raise();
        dialog->activateWindow();
    });
    const QList<QPair<QString, QString>> screenNames = {{"showStart", tr("Start page")},
                                                        {"showSql", tr("SQL workspace")},
                                                        {"showObjects", tr("Object explorer")},
                                                        {"showHistory", tr("Query history")}};
    for (int i = 0; i < screenNames.size(); ++i) {
        auto* action = viewMenu->addAction(screenNames[i].second);
        action->setObjectName(screenNames[i].first);
        connect(action, &QAction::triggered, this,
                [this, i] { showScreen(static_cast<Screen>(i)); });
    }
    auto* quickSwitch = viewMenu->addAction(tr("Quick search…"));
    quickSwitch->setObjectName("quickSwitch");
    quickSwitch->setShortcut(QKeySequence("Ctrl+P"));
    preferences_->addAction("quick_search", quickSwitch);
    connect(quickSwitch, &QAction::triggered, this, &MainWindow::showQuickSearch);
#ifdef CHOSCORDB_DEVELOPMENT_PREVIEW
    auto* previewAction = viewMenu->addAction(tr("Design system preview…"));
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
    QList<QAbstractButton*> sidebarTabButtons;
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
        const int index = int(sidebarTabButtons.size());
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
        sidebarTabButtons.append(button);
    }
    new ArrowKeyTabs(sidebarTabButtons, navBody);
    auto* sidebarTabsRow = new QHBoxLayout;
    sidebarTabsRow->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    sidebarTabsRow->addWidget(sidebarTabs);
    navLayout->addLayout(sidebarTabsRow);
    auto* connectionsPanel = new QWidget(sidebarPanels);
    connectionsPanel->setObjectName("connectionsPanel");
    auto* connectionsScroll = new QScrollArea(sidebarPanels);
    connectionsScroll->setObjectName("connectionsScroll");
    connectionsScroll->setWidgetResizable(true);
    connectionsScroll->setFrameShape(QFrame::NoFrame);
    connectionsScroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    auto* connectionsLayout = new QVBoxLayout(connectionsPanel);
    connectionsLayout->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    connectionsLayout->setSpacing(design::spacing(design::Spacing::Four));
    connectionSection->addAction(refreshNavigator);
    connectionSection->addAction(addConnection);
    connectionsLayout->addWidget(connectionSection);
    auto* savedConnections = new QListWidget(navBody);
    savedConnections->setObjectName("savedConnections");
    savedConnections->setAccessibleName(tr("Saved database connections"));
    savedConnections->setSelectionMode(QAbstractItemView::MultiSelection);
    savedConnections->setItemDelegate(new design::NavigationProfileDelegate(savedConnections));
    savedConnections->setProperty("designSurface", "sidebar");
    savedConnections->setMouseTracking(true);
    savedConnections->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Fixed);
    savedConnections->setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    savedConnections->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    new SidebarConnectionListScroll(savedConnections, connectionsScroll);
    new SidebarWheelForwarder(connectionsScroll, savedConnections->viewport());
    auto* connectionsEmpty = design::createPanelStateText(
        EngineAdapter::panelPresentation(PanelKind::Connections, PanelState::Empty).message,
        connectionSection);
    connectionsEmpty->setObjectName("sidebarConnectionsEmpty");
    connectionSection->contentLayout()->addWidget(connectionsEmpty);
    const auto updateConnectionsEmpty = [savedConnections, connectionsEmpty] {
        connectionsEmpty->setVisible(savedConnections->count() == 0);
    };
    connect(savedConnections->model(), &QAbstractItemModel::rowsInserted, connectionsEmpty,
            updateConnectionsEmpty);
    connect(savedConnections->model(), &QAbstractItemModel::rowsRemoved, connectionsEmpty,
            updateConnectionsEmpty);
    connect(savedConnections->model(), &QAbstractItemModel::modelReset, connectionsEmpty,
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
    savedFiles->setProperty("designSurface", "sidebar");
    savedSection->contentLayout()->addWidget(savedFiles, 1);
    sidebarPanels->addWidget(savedPanel);
    auto* historyPanel = new QWidget(sidebarPanels);
    historyPanel->setObjectName("historyPanel");
    auto* historyLayout = new QVBoxLayout(historyPanel);
    historyLayout->setContentsMargins(sidebarInset, 0, sidebarInset, 0);
    auto* historySection = new SidebarSection(tr("Query history"), historyPanel);
    historySection->setObjectName("sidebarHistorySection");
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
    auto* historyStatus = design::createPanelStateText({}, historySection);
    historyStatus->setObjectName("sidebarHistoryStatus");
    historySection->contentLayout()->addWidget(historyStatus);
    auto* historyItems = new QListWidget(historySection);
    historyItems->setObjectName("sidebarHistoryItems");
    historyItems->setAccessibleName(tr("Query history"));
    historyItems->setItemDelegate(new design::RecentHistoryRowDelegate(historyItems));
    historyItems->setMouseTracking(true);
    historyItems->setSpacing(design::spacing(design::Spacing::Half));
    historyItems->setProperty("designSurface", "sidebar");
    historySection->contentLayout()->addWidget(historyItems, 1);
    sidebarPanels->addWidget(historyPanel);
    navLayout->addWidget(sidebarPanels, 1);
    navBody->findChild<QPushButton*>("sidebarConnections")->setChecked(true);
    navigator->setWidget(navBody);
    addDockWidget(Qt::LeftDockWidgetArea, navigator);
    resizeDocks({navigator}, {static_cast<int>(AppearanceLayout{}.navigatorWidth)}, Qt::Horizontal);
    auto* focusConnections = viewMenu->addAction(tr("Connections"));
    focusConnections->setObjectName("focusConnections");
    connect(focusConnections, &QAction::triggered, tree, [tree] { tree->setFocus(); });
    auto* toggleSidebar = viewMenu->addAction(tr("Show sidebar"));
    toggleSidebar->setObjectName("toggleSidebar");
    toggleSidebar->setCheckable(true);
    toggleSidebar->setChecked(true);
    toggleSidebar->setShortcut(QKeySequence("Ctrl+B"));
    connect(toggleSidebar, &QAction::toggled, navigator, &QWidget::setVisible);
    preferences_->addAction("toggle_sidebar", toggleSidebar);
    auto* resetLayout = viewMenu->addAction(tr("Reset layout"));
    resetLayout->setObjectName("resetLayout");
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
    auto* run = queryMenu->addAction(tr("Run"));
    run->setObjectName("runStatement");
    run->setShortcut(QKeySequence("Ctrl+Return"));
    run->setEnabled(false);
    auto* runAll = queryMenu->addAction(tr("Run all"));
    runAll->setObjectName("runAll");
    runAll->setShortcut(QKeySequence("Ctrl+Shift+Return"));
    runAll->setEnabled(false);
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
    auto* stopOnFirstError = runMenu->addAction(tr("Stop on first error"));
    stopOnFirstError->setObjectName("stopOnFirstError");
    stopOnFirstError->setCheckable(true);
    stopOnFirstError->setEnabled(false);
    runMode->setMenu(runMenu);
    runGroup->addButton(runButton);
    runGroup->addButton(runMode);
    toolbar->addWidget(runGroup);
    connect(runButton, &QPushButton::clicked, run, &QAction::trigger);
    connect(run, &QAction::changed, runButton, [run, runButton, runMode] {
        runButton->setEnabled(run->isEnabled());
        runMode->setEnabled(run->isEnabled());
        runButton->setToolTip(run->text() + " · " +
                              run->shortcut().toString(QKeySequence::NativeText));
    });
    auto* cancel = queryMenu->addAction(tr("Cancel query"));
    cancel->setShortcut(QKeySequence(Qt::CTRL | Qt::Key_Period));
    cancel->setEnabled(false);
    auto* cancelButton = new design::Button({}, toolbar);
    cancelButton->setDesignIcon(design::Icon::Cancel);
    cancelButton->setToolTip(cancel->text());
    cancelButton->setObjectName("cancelQueryButton");
    cancelButton->setAccessibleName(cancel->text());
    cancelButton->setButtonSize(design::ButtonSize::IconSmall);
    cancelButton->setVariant(design::ButtonVariant::Outline);
    cancelButton->setEnabled(false);
    auto* cancelSlot = toolbar->addWidget(cancelButton);
    const auto connectionToolbar = buildConnectionToolbar(toolbar, queryMenu);
    cancelSlot->setVisible(false);
    connect(cancelButton, &QPushButton::clicked, cancel, &QAction::trigger);
    connect(cancel, &QAction::changed, cancelButton, [cancel, cancelButton, cancelSlot] {
        cancelButton->setEnabled(cancel->isEnabled());
        cancelSlot->setVisible(cancel->isEnabled());
        cancelButton->setAccessibleName(cancel->text());
        cancelButton->setToolTip(cancel->text());
    });
    const auto addToolbarAction = [toolbar](QAction* action, const char* name, design::Icon icon) {
        auto* button = new design::Button({}, toolbar);
        button->setObjectName(name);
        button->setAccessibleName(action->text());
        button->setToolTip(action->text());
        button->setDesignIcon(icon);
        button->setVariant(design::ButtonVariant::Outline);
        button->setButtonSize(design::ButtonSize::IconSmall);
        button->setEnabled(action->isEnabled());
        toolbar->addWidget(button);
        connect(button, &QPushButton::clicked, action, &QAction::trigger);
        connect(action, &QAction::changed, button,
                [button, action] { button->setEnabled(action->isEnabled()); });
    };
    auto* querySettings = queryMenu->addAction(tr("Query preferences…"));
    querySettings->setObjectName("querySettings");
    addToolbarAction(querySettings, "toolbarQuerySettings", design::Icon::Settings);
    preferences_->addAction("run_statement", run);
    preferences_->addAction("run_all", runAll);
    preferences_->addAction("cancel_query", cancel);
    preferences_->addAction("explain_statement", connectionToolbar.explain);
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
    for (auto* action : editingActions)
        editors_->addAction(action);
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
                    connect(action, &QAction::triggered, this, [this, targets] {
                        for (const auto& target : targets) {
                            if (!target)
                                continue;
                            const int index = editors_->indexOf(target);
                            if (index < 0)
                                continue;
                            emit editors_->tabCloseRequested(index);
                            if (target && editors_->indexOf(target) >= 0)
                                break;
                        }
                    });
                };
                QList<QPointer<QWidget>> others, all, right;
                for (int index = editors_->count() - 1; index >= 0; --index) {
                    auto* document = editors_->widget(index);
                    all.append(document);
                    if (index != clicked)
                        others.append(document);
                    if (index > clicked)
                        right.append(document);
                }
                addCloseAction(tr("Close"), {editors_->widget(clicked)});
                addCloseAction(tr("Close others"), others);
                addCloseAction(tr("Close all"), all);
                addCloseAction(tr("Close tabs to the right"), right);
                if (auto* editor = qobject_cast<SqlEditor*>(editors_->widget(clicked));
                    editor && workspace_) {
                    menu->addSeparator();
                    auto* change = menu->addMenu(tr("Change connection"));
                    change->setObjectName("changeConnectionMenu");
                    const auto& live = workspace_->liveConnections();
                    change->menuAction()->setEnabled(!live.isEmpty());
                    const QPointer<SqlEditor> target(editor);
                    for (const auto& connection : live) {
                        auto* action = change->addAction(connection.label);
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
    auto* listTabs = viewMenu->addAction(tr("Editor tabs…"));
    listTabs->setObjectName("listEditorTabs");
    listTabs->setShortcut(QKeySequence("Ctrl+Shift+L"));
    preferences_->addAction("editor_tabs", listTabs);
    addNavigationShortcuts(viewMenu);
    connect(listTabs, &QAction::triggered, this, [this] {
        auto* menu = new QMenu(this);
        menu->setObjectName("editorTabOverflow");
        menu->setAccessibleName(tr("Open editor tab"));
        menu->setAttribute(Qt::WA_DeleteOnClose);
        for (int index = 0; index < editors_->count(); ++index) {
            auto* action = menu->addAction(editors_->tabText(index));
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
    });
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
    auto* results = new QStackedWidget;
    results->setObjectName("sqlResultViews");
    auto* resultBody = new QWidget;
    auto* resultLayout = new QVBoxLayout(resultBody);
    resultLayout->setContentsMargins(0, 0, 0, 0);
    resultLayout->setSpacing(0);
    auto* empty = new design::Text;
    empty->setObjectName("executionSummary");
    empty->setAccessibleName(
        tr("Execution status: %1").arg(EngineAdapter::queryPresentation(QueryState::Idle).message));
    auto* grid = new QTableView;
    grid->setObjectName("queryResults");
    grid->setHorizontalHeader(new ResultColumnHeader(grid));
    grid->setAccessibleName(tr("Query results"));
    grid->setFrameShape(QFrame::NoFrame);
    design::configureResultTable(*grid);
    grid->setWordWrap(false);
    grid->horizontalHeader()->setStretchLastSection(false);
    grid->horizontalHeader()->setResizeContentsPrecision(50);
    grid->verticalHeader()->setResizeContentsPrecision(50);
    grid->verticalHeader()->setDefaultSectionSize(design::dimension(design::Dimension::TableRow));
    grid->horizontalHeader()->setFixedHeight(design::dimension(design::Dimension::Header));
    resultLayout->addWidget(grid, 1);
    auto* resultFooter = new design::StatusLine;
    resultFooter->setObjectName("sqlResultFooter");
    auto* compactState = new design::Text(tr("Disconnected"), resultFooter);
    compactState->setObjectName("executionStateCompact");
    const auto addMetric = [](const char* name) {
        auto* label = new design::Text;
        label->setObjectName(QString::fromLatin1(name));
        return label;
    };
    auto* durationMetric = addMetric("executionDuration");
    auto* pageMetric = addMetric("executionPage");
    auto* rowsMetric = addMetric("executionRows");
    auto* visibleSizeMetric = addMetric("executionVisibleSize");
    auto* previousPage = new design::Button({});
    previousPage->setAccessibleName(tr("Previous page"));
    previousPage->setToolTip(tr("Previous page"));
    previousPage->setObjectName("previousPage");
    previousPage->setEnabled(false);
    auto* nextPage = new design::Button({});
    nextPage->setAccessibleName(tr("Next page"));
    nextPage->setToolTip(tr("Next page"));
    nextPage->setObjectName("nextPage");
    nextPage->setEnabled(false);
    auto* exportResult = new design::Button({});
    exportResult->setButtonSize(design::ButtonSize::IconSmall);
    exportResult->setVariant(design::ButtonVariant::Outline);
    exportResult->setAccessibleName(tr("Export…"));
    exportResult->setToolTip(tr("Export…"));
    exportResult->setObjectName("exportResult");
    exportResult->setEnabled(false);
    exportResult->setDesignIcon(design::Icon::Export);
    resultFooter->configure({empty, compactState, durationMetric, visibleSizeMetric, pageMetric,
                             rowsMetric, previousPage, nextPage});
    resultFooter->setContent({{}, tr("Disconnected"), {}, {}, {}, {}},
                             design::StatusLine::State::Neutral);
    toolbar->addWidget(design::createToolbarSeparator(toolbar));
    const auto addGridAction = [toolbar](const QString& label, const char* name,
                                         design::Icon icon) {
        auto* button = new design::Button({}, toolbar);
        button->setAccessibleName(label);
        button->setToolTip(label);
        button->setDesignIcon(icon);
        button->setObjectName(name);
        button->setButtonSize(design::ButtonSize::IconSmall);
        button->setVariant(design::ButtonVariant::Outline);
        button->setEnabled(false);
        toolbar->addWidget(button);
        return button;
    };
    auto* addResultRow = addGridAction(tr("Add row"), "queryResultAddRow", design::Icon::Add);
    auto* deleteResultRows =
        addGridAction(tr("Delete rows"), "queryResultDeleteRows", design::Icon::Trash);
    auto* restoreResultRows =
        addGridAction(tr("Restore rows"), "queryResultRestoreRows", design::Icon::Refresh);
    auto* nullResultCell =
        addGridAction(tr("Set NULL"), "queryResultSetNull", design::Icon::Prohibit);
    auto* discardResultEdits =
        addGridAction(tr("Discard"), "queryResultDiscardEdits", design::Icon::Cancel);
    auto* applyResultEdits =
        addGridAction(tr("Apply…"), "queryResultApplyEdits", design::Icon::Check);
    toolbar->addWidget(exportResult);
    auto* messages = new QPlainTextEdit;
    messages->setObjectName("queryMessages");
    messages->setReadOnly(true);
    messages->setProperty("designRole", "log");
    messages->setFont(
        design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced));
    messages->setAccessibleName(tr("Query messages"));
    results->addWidget(resultBody);
    results->addWidget(messages);
    auto* paneHeader = new QWidget;
    paneHeader->setObjectName("sqlResultPaneHeader");
    auto* paneHeaderLayout = new QHBoxLayout(paneHeader);
    paneHeaderLayout->setContentsMargins(
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One),
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One));
    paneHeaderLayout->addWidget(createResultPaneTabs(results, "sqlResultPaneTabs"));
    auto* statementResults = new QTabBar(paneHeader);
    statementResults->setObjectName("sqlStatementResultTabs");
    statementResults->setAccessibleName(tr("Statement results"));
    statementResults->setExpanding(false);
    paneHeaderLayout->addWidget(statementResults);
    paneHeaderLayout->addStretch(1);
    auto* resultEditReason = createEditReasonLabel("queryResultEditReason", paneHeader);
    paneHeaderLayout->addWidget(resultEditReason);
    resultAreaLayout->addWidget(paneHeader);
    resultAreaLayout->addWidget(results, 1);
    const auto footerRow = buildResultFooterRow(resultFooter);
    resultAreaLayout->addWidget(footerRow.row);
    splitter->addWidget(resultArea);
    sqlResultArea_ = resultArea;
    splitter->setSizes({design::layoutMetrics().initialEditorHeight,
                        design::layoutMetrics().initialResultsHeight});
    layout->addWidget(splitter);
    search_ = new SearchPanel(
        [this] { return qobject_cast<SqlEditor*>(editors_->currentWidget()); }, this);
    editorPaneLayout->addWidget(search_);
    editMenu->addSeparator();
    QList<QAction*> searchActions;
    auto searchAction = [this, editMenu, &searchActions](const QString& id, const QString& text,
                                                         QKeySequence shortcut, auto method) {
        auto* action = editMenu->addAction(text);
        action->setShortcut(shortcut);
        searchActions.append(action);
        preferences_->addAction(id, action);
        connect(action, &QAction::triggered, this, [this, method] {
            if (editors_->isEnabled() && editors_->currentWidget() && showScreen(Screen::Sql))
                (search_->*method)();
        });
    };
    searchAction("find", tr("Find…"), QKeySequence::Find, &SearchPanel::showFind);
    searchAction("replace", tr("Replace…"), replaceShortcut(), &SearchPanel::showReplace);
    searchAction("find_next", tr("Find next"), QKeySequence::FindNext, &SearchPanel::findNext);
    searchAction("find_previous", tr("Find previous"), QKeySequence::FindPrevious,
                 &SearchPanel::findPrevious);
    editMenu->addSeparator();
    auto* completeAction = editMenu->addAction(tr("Complete SQL"));
    completeAction->setObjectName("completeSql");
#ifdef Q_OS_MAC
    completeAction->setShortcut(QKeySequence(Qt::META | Qt::Key_Space));
#else
    completeAction->setShortcut(QKeySequence(Qt::CTRL | Qt::Key_Space));
#endif
    preferences_->addAction("complete", completeAction, false);
    searchActions.append(completeAction);
    editorContextActions_ = {run,
                             runAll,
                             nullptr,
                             editingActions.at(0),
                             editingActions.at(1),
                             nullptr,
                             editingActions.at(2),
                             editingActions.at(3),
                             editingActions.at(4),
                             nullptr,
                             searchActions.at(0),
                             searchActions.at(1),
                             completeAction};
    connect(completeAction, &QAction::triggered, this, [this] {
        if (editors_->isEnabled() && editors_->currentWidget() && showScreen(Screen::Sql))
            completion_->requestCompletion();
    });
    addSqlTextActions(editMenu, connectionToolbar.switchDatabase);
    editMenu->addSeparator();
    auto* preferencesAction = editMenu->addAction(tr("Preferences…"));
    preferencesAction->setObjectName("preferences");
    preferencesAction->setMenuRole(QAction::PreferencesRole);
    preferencesAction->setShortcut(QKeySequence::Preferences);
    preferences_->addAction("preferences", preferencesAction, false);
    connect(preferencesAction, &QAction::triggered, this, [this] {
        if (allowDocumentChange())
            preferences_->open(PreferencesPage::Appearance);
    });
    connect(editors_, &QTabWidget::currentChanged, search_, &SearchPanel::editorChanged);
    screens_ = new QStackedWidget(this);
    screens_->setObjectName("centralScreens");
    auto* start = new QWidget;
    start->setObjectName("startScreen");
    start->setProperty("designSurface", "panel");
    start->setAttribute(Qt::WA_StyledBackground);
    auto* startLayout = new QVBoxLayout(start);
    startLayout->setContentsMargins(0, 0, 0, 0);
    startLayout->addStretch();
    auto* startIcon = new QLabel(start);
    startIcon->setObjectName("startDatabaseIcon");
    startIcon->setAlignment(Qt::AlignCenter);
    const auto colorStartIcon = [this, startIcon] {
        const int size = design::dimension(design::Dimension::Icon);
        startIcon->setPixmap(design::themedIcon(design::Icon::Database,
                                                theme_->resolvedTheme().colors.textSubtle, size)
                                 .pixmap(size, size));
    };
    colorStartIcon();
    connect(theme_, &design::ThemeManager::themeChanged, startIcon, colorStartIcon);
    startLayout->addWidget(startIcon);
    auto* startHint = design::createPanelStateText(
        EngineAdapter::panelPresentation(PanelKind::Welcome, PanelState::Empty).message, start);
    startHint->setObjectName("startHint");
    startLayout->addWidget(startHint);
    startLayout->addStretch();
    auto* startFooter = new design::StatusLine(start);
    startFooter->setObjectName("startFooter");
    auto* startStatus = new design::Text({}, startFooter);
    startFooter->configure({nullptr, startStatus}, true);
    startFooter->setContent({{}, tr("Choose a connection to get started"), {}, {}, {}, {}},
                            design::StatusLine::State::Neutral);
    startLayout->addWidget(startFooter);
    screens_->addWidget(start);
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
    errorFeedback_ = new ErrorFeedback(this, toast_);
    setCentralWidget(centralHost);
    toast_->attachTo(this);
    return {
        .fileMenu = fileMenu,
        .newQuery = newQuery,
        .open = open,
        .save = save,
        .saveAs = saveAs,
        .quit = quit,
        .editMenu = editMenu,
        .queryMenu = queryMenu,
        .newConnection = newConnection,
        .viewMenu = viewMenu,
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
        .historyItems = historyItems,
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
        .results = results,
        .empty = empty,
        .grid = grid,
        .resultFooter = resultFooter,
        .compactState = compactState,
        .durationMetric = durationMetric,
        .pageMetric = pageMetric,
        .rowsMetric = rowsMetric,
        .visibleSizeMetric = visibleSizeMetric,
        .previousPage = previousPage,
        .nextPage = nextPage,
        .exportResult = exportResult,
        .addResultRow = addResultRow,
        .deleteResultRows = deleteResultRows,
        .restoreResultRows = restoreResultRows,
        .nullResultCell = nullResultCell,
        .discardResultEdits = discardResultEdits,
        .applyResultEdits = applyResultEdits,
        .resultEditReason = resultEditReason,
        .statementResults = statementResults,
        .stopOnFirstError = stopOnFirstError,
        .rowLimit = connectionToolbar.rowLimit,
        .safetyLevel = connectionToolbar.safetyLevel,
        .explain = connectionToolbar.explain,
        .connectionTag = footerRow.connectionTag,
        .connectionToneLine = footerRow.connectionToneLine,
        .messages = messages,
        .searchActions = searchActions,
        .toast = toast,
    };
}
}
