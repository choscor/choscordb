#include "tools/preview/preview_standard.h"
#include "tools/preview/preview_states.h"

#include "design_system/button/button.h"
#include "design_system/button_group/button_group.h"
#include "design_system/dock/dock_style.h"
#include "design_system/field/field.h"
#include "design_system/icons.h"
#include "design_system/menu/menu.h"
#include "design_system/meter_cell/meter_cell.h"
#include "design_system/metrics/metrics.h"
#include "design_system/navigation_profile_row/navigation_profile_row.h"
#include "design_system/panel_state/panel_state.h"
#include "design_system/pending_bar/pending_bar.h"
#include "design_system/separator/separator.h"
#include "design_system/status_line/status_line.h"
#include "design_system/switch/switch.h"
#include "design_system/tabs/tab_add_corner.h"
#include "design_system/tabs/tabs_style.h"
#include "design_system/text/text.h"
#include "design_system/text_area/text_area_style.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include "design_system/tree/navigation_tree_view.h"

#include <QApplication>
#include <QCheckBox>
#include <QDateTimeEdit>
#include <QDockWidget>
#include <QDoubleSpinBox>
#include <QFrame>
#include <QHash>
#include <QHelpEvent>
#include <QKeySequenceEdit>
#include <QMainWindow>
#include <QPlainTextEdit>
#include <QRadioButton>
#include <QScrollArea>
#include <QSpinBox>
#include <QSplitter>
#include <QStandardItemModel>
#include <QTabBar>
#include <QTabWidget>
#include <QTextEdit>
#include <QToolBar>
#include <QToolButton>
#include <memory>

#include <QComboBox>
#include <QEvent>
#include <QFormLayout>
#include <QHBoxLayout>
#include <QLabel>
#include <QListWidget>
#include <QMenu>
#include <QPushButton>
#include <QTreeView>
#include <QVBoxLayout>

namespace choscordb::design::preview_detail {
namespace {
class PreviewDocumentTabs final : public QTabWidget {
  public:
    explicit PreviewDocumentTabs(QWidget* parent) : QTabWidget(parent) {
        setTabBar(new DocumentTabBar(this));
    }
};
}

namespace {
QString navigationProfileToolTip(const QString& driver) {
    static const QHash<QString, QString> tips{
        {"mysql", "MySQL · Dolphin icon"},
        {"mariadb", "MariaDB · Seal icon"},
        {"oracle", "Oracle · O mark icon"},
        {"sqlserver", "SQL Server · Lattice icon"},
        {"duckdb", "DuckDB · Duck icon"},
        {"clickhouse", "ClickHouse · Bars icon"},
        {"mongodb", "MongoDB · Leaf icon"},
        {"redis", "Redis · Stack icon"},
        {"valkey", "Valkey · Key hexagon icon"},
        {"cassandra", "Cassandra · Eye icon"},
        {"scylladb", "ScyllaDB · Monster icon"},
        {"influxdb", "InfluxDB · Cube icon"},
        {"elasticsearch", "Elasticsearch · Three bands icon"},
        {"dynamodb", "Amazon DynamoDB · Drum icon"},
    };
    return tips.value(driver);
}
void populateListsNavigation(QWidget* host, QVBoxLayout* layout) {
    auto* list = new QListWidget(host);
    list->addItems({"First item", "Second item", "Việt Nam · 日本語",
                    "Long navigation label that remains selectable in narrow layouts",
                    "Disabled item"});
    list->item(4)->setFlags(list->item(4)->flags() & ~Qt::ItemIsEnabled);
    list->setCurrentRow(1);
    layout->addWidget(list, 1);
    auto* sidebarList = new QListWidget(host);
    sidebarList->setObjectName("previewSidebarList");
    sidebarList->setProperty("designSurface", "sidebar");
    sidebarList->setProperty("designNavigationItem", true);
    sidebarList->setMouseTracking(true);
    sidebarList->addItems({"Pinned table", "Pinned view"});
    sidebarList->setFixedHeight(2 * dimension(Dimension::Row) + 2 * spacing(Spacing::Two));
    layout->addWidget(sidebarList);
    auto* tree = new NavigationTreeView(host);
    tree->setObjectName("previewNavigationTree");
    auto* model = new QStandardItemModel(tree);
    auto* parent = new QStandardItem("Navigation group");
    auto* child = new QStandardItem("Nested item");
    child->setIcon(themedIcon(Icon::Table, resolvedThemeForWidget(*host).colors.textSubtle,
                              dimension(Dimension::IconSmall)));
    parent->appendRow(child);
    model->appendRow(parent);
    tree->setModel(model);
    tree->setHeaderHidden(true);
    tree->setExpandsOnDoubleClick(false);
    tree->setEditTriggers(QAbstractItemView::NoEditTriggers);
    QObject::connect(tree, &QTreeView::clicked, tree, [tree](const QModelIndex& index) {
        if (tree->model()->hasChildren(index))
            tree->setExpanded(index, !tree->isExpanded(index));
    });
    tree->setContextMenuPolicy(Qt::CustomContextMenu);
    QObject::connect(tree, &QTreeView::customContextMenuRequested, tree,
                     [tree](const QPoint& point) {
                         const QModelIndex index = tree->indexAt(point);
                         if (!index.isValid())
                             return;
                         auto* menu = new QMenu(tree);
                         menu->setAttribute(Qt::WA_DeleteOnClose);
                         QObject::connect(menu->addAction("Rename"), &QAction::triggered, tree,
                                          [tree, index] { tree->edit(index); });
                         popupContextMenu(*menu, tree->viewport()->mapToGlobal(point));
                     });
    tree->expandAll();
    tree->setCurrentIndex(model->index(0, 0));
    layout->addWidget(tree, 1);
}
void populateNavigationProfiles(QWidget* host, QVBoxLayout* layout) {
    auto* list = new QListWidget(host);
    list->setObjectName("previewNavigationProfiles");
    list->setAccessibleName("Saved database connections");
    list->setItemDelegate(new NavigationProfileDelegate(list));
    list->setProperty("designSurface", "sidebar");
    list->setMouseTracking(true);
    list->setSelectionMode(QAbstractItemView::MultiSelection);
    for (const auto& driver :
         {QStringLiteral("sqlite"), QStringLiteral("postgres"), QStringLiteral("mysql"),
          QStringLiteral("mariadb"), QStringLiteral("oracle"), QStringLiteral("sqlserver"),
          QStringLiteral("duckdb"), QStringLiteral("clickhouse"), QStringLiteral("mongodb"),
          QStringLiteral("redis"), QStringLiteral("valkey"), QStringLiteral("cassandra"),
          QStringLiteral("scylladb"), QStringLiteral("influxdb"), QStringLiteral("elasticsearch"),
          QStringLiteral("dynamodb")}) {
        auto* item = new QListWidgetItem(QStringLiteral("test %1").arg(driver), list);
        item->setData(NavigationProfileDelegate::DriverRole, driver);
        item->setToolTip(navigationProfileToolTip(driver));
        if (driver == "mariadb")
            item->setData(NavigationProfileDelegate::ToneRole, int(StatusTone::Danger));
    }
    auto* folder = new QListWidgetItem(QStringLiteral("Folder"), list);
    folder->setData(NavigationProfileDelegate::FolderRole, true);
    list->setCurrentRow(1);
    list->item(0)->setSelected(true);
    list->setFixedHeight(list->count() * dimension(Dimension::Row) + spacing(Spacing::One));
    layout->addWidget(list);
    layout->addStretch();
}

void populateMeterCells(QWidget* host, QVBoxLayout* layout) {
    constexpr int shareRole = Qt::UserRole + 1;
    constexpr int highlightRole = Qt::UserRole + 2;
    auto* table = new QTreeView(host);
    table->setObjectName("previewMeterCells");
    table->setAccessibleName("Time of each step");
    table->setRootIsDecorated(false);
    auto* model = new QStandardItemModel(table);
    model->setHorizontalHeaderLabels({"Step", "Time"});
    struct Example {
        const char* step;
        const char* time;
        QVariant share;
        bool highlighted;
    };
    for (const auto& example :
         {Example{"Sort", "4.10 ms", 0.03, false}, Example{"Hash Join", "38 ms", 0.27, false},
          Example{"Seq Scan", "98 ms", 0.70, true}, Example{"Limit", "0.00 ms", 0.0, false},
          Example{"Materialize", "Did not run", {}, false}}) {
        auto* time = new QStandardItem(QString::fromLatin1(example.time));
        time->setTextAlignment(Qt::AlignRight | Qt::AlignVCenter);
        time->setData(example.share, shareRole);
        time->setData(example.highlighted, highlightRole);
        model->appendRow({new QStandardItem(QString::fromLatin1(example.step)), time});
    }
    table->setModel(model);
    table->setItemDelegateForColumn(1, new MeterCellDelegate(shareRole, highlightRole, table));
    table->setFixedHeight(8 * dimension(Dimension::Row));
    layout->addWidget(table);
}
}

static void addUndoToastButton(QHBoxLayout* actions, choscordb::ToastRegion* toast) {
    auto* button = new Button("Show undo toast");
    button->setObjectName("previewToast_action");
    QObject::connect(button, &QPushButton::clicked, toast, [toast] {
        toast->showToast("Import complete", "Imported 2 connections.",
                         choscordb::ToastVariant::Success, {"Undo", [] {}});
    });
    actions->addWidget(button);
    actions->addStretch();
}

void populateStandard(const QString& id, QWidget* host, QVBoxLayout* layout) {
    if (id == "numeric-fields") {
        auto* form = new QFormLayout;
        for (const auto& name : {"Minimum", "Maximum", "Disabled", "Invalid"}) {
            auto* number = new QSpinBox(host);
            number->setRange(0, 65535);
            number->setValue(QString(name) == "Maximum" ? 65535 : 0);
            number->setEnabled(QString(name) != "Disabled");
            number->setProperty("invalid", QString(name) == "Invalid");
            form->addRow(name, number);
        }
        auto* decimal = new QDoubleSpinBox(host);
        decimal->setDecimals(2);
        decimal->setValue(12.5);
        form->addRow("Decimal", decimal);
        auto* moment = new QDateTimeEdit(QDateTime(QDate(2026, 11, 15), QTime(9, 30)), host);
        moment->setObjectName("previewDateTimeField");
        moment->setDisplayFormat("yyyy-MM-dd HH:mm:ss");
        form->addRow("Date and time", moment);
        layout->addLayout(form);
    } else if (id == "selects") {
        auto* select = new QComboBox(host);
        select->addItems(
            {"First option", "Second option", "Long Unicode value · Việt Nam · 日本語"});
        select->setAccessibleName("Synthetic selection");
        layout->addWidget(select);
        auto* fitted = new QComboBox(host);
        fitted->setObjectName("previewSelectPopupFit");
        fitted->addItems({"Verify server identity", "Verify certificate authority",
                          "Require encryption", "Prefer TLS"});
        fitted->setCurrentIndex(fitted->count() - 1);
        layout->addWidget(fitted);
        auto* status = new QLabel(
            "The dropdown stays inside this window. Scroll over the field to keep its selection; "
            "open the list to choose another option.",
            host);
        status->setWordWrap(true);
        layout->addWidget(status);
        QObject::connect(select, &QComboBox::currentTextChanged, status,
                         [status](const QString& value) { status->setText("Selected: " + value); });
        auto* disabled = new QComboBox(host);
        disabled->addItem("Disabled select");
        disabled->setEnabled(false);
        layout->addWidget(disabled);
        auto* invalid = new QComboBox(host);
        invalid->setObjectName("select-invalid");
        invalid->addItems({"Choose an option", "Available option"});
        auto* validated = new FieldValidation(invalid, host);
        validated->setObjectName("select-validation");
        validated->setError("Select an option.");
        layout->addWidget(validated);
    } else if (id == "switches") {
        for (const bool checked : {false, true}) {
            auto* control = createSwitch(checked ? "Switch on" : "Switch off", host);
            control->setObjectName(checked ? "previewSwitchOn" : "previewSwitchOff");
            control->setChecked(checked);
            layout->addWidget(control);
        }
    } else if (id == "checks-toggles") {
        for (auto state : {Qt::Unchecked, Qt::PartiallyChecked, Qt::Checked}) {
            auto* check = new QCheckBox(state == Qt::Unchecked ? "Unchecked"
                                        : state == Qt::Checked ? "Checked"
                                                               : "Mixed",
                                        host);
            check->setTristate(state == Qt::PartiallyChecked);
            check->setCheckState(state);
            layout->addWidget(check);
        }
        auto* disabled = new QCheckBox("Disabled checked", host);
        disabled->setChecked(true);
        disabled->setEnabled(false);
        layout->addWidget(disabled);
        auto* lineNumbers = createSwitch("Line numbers", host);
        lineNumbers->setChecked(true);
        layout->addWidget(lineNumbers);
        auto* radio = new QRadioButton("Radio option", host);
        radio->setChecked(true);
        layout->addWidget(radio);
        auto* toggle = new Button("Toggle wrapping", host);
        toggle->setVariant(ButtonVariant::Outline);
        toggle->setCheckable(true);
        layout->addWidget(toggle);
    } else if (id == "textareas") {
        auto* text = new QPlainTextEdit(host);
        text->setPlaceholderText("Detailed diagnostics appear here…");
        text->setPlainText(
            "Read-only multiline text\n\nA short paragraph with Unicode: Việt Nam · 日本語.\n"
            "Longer content can be scrolled and selected.");
        text->setReadOnly(true);
        layout->addWidget(text, 1);
        auto* code = new QPlainTextEdit(host);
        code->setObjectName("previewCodePreview");
        configureCodePreview(*code);
        code->setPlainText("CREATE TABLE example (id INTEGER PRIMARY KEY);");
        layout->addWidget(code, 1);
        auto* richText = new QTextEdit(host);
        configureRichTextArea(*richText);
        richText->setHtml("<p><b>Rich text</b> and editable content</p>");
        layout->addWidget(richText, 1);
    } else if (id == "shortcuts") {
        auto* form = new QFormLayout;
        auto* shortcut = new QKeySequenceEdit(QKeySequence("Ctrl+Return"), host);
        auto* empty = new QKeySequenceEdit(host);
        form->addRow("Primary action", shortcut);
        form->addRow("Unassigned", empty);
        layout->addLayout(form);
        auto* status =
            new QLabel("Click a field and press a shortcut. Changes remain local.", host);
        status->setWordWrap(true);
        layout->addWidget(status);
        QObject::connect(empty, &QKeySequenceEdit::keySequenceChanged, status,
                         [shortcut, status](const QKeySequence& sequence) {
                             status->setText(sequence == shortcut->keySequence()
                                                 ? "Conflict: already assigned to Primary action."
                                                 : "Shortcut available.");
                         });
    } else if (id == "interaction-states") {
        populateInteractionStates(host, layout);
    } else if (id == "lists-navigation") {
        populateListsNavigation(host, layout);
    } else if (id == "meter-cell") {
        populateMeterCells(host, layout);
    } else if (id == "navigation-profile-row") {
        populateNavigationProfiles(host, layout);
    } else if (id == "dock") {
        auto* dock = new QDockWidget("Dock title", host);
        dock->setWidget(new QLabel("Dock content", dock));
        styleDockWidget(*dock, resolvedThemeForWidget(*host));
        layout->addWidget(dock);
    } else if (id == "tabs") {
        auto* tabs = new PreviewDocumentTabs(host);
        new TabAddCorner(tabs);
        tabs->tabBar()->setProperty("designTabVariant", "document");
        tabs->tabBar()->setElideMode(Qt::ElideRight);
        tabs->tabBar()->setExpanding(false);
        tabs->setTabsClosable(true);
        tabs->setMovable(true);
        for (int i = 0; i < 8; ++i) {
            const auto icon = i >= 1 && i <= 3 ? Icon::Table : Icon::Code;
            tabs->addTab(new QLabel("Neutral document chrome", tabs),
                         themedIcon(icon, resolvedThemeForWidget(*host).colors.textSubtle,
                                    dimension(Dimension::Icon)),
                         i == 0   ? "Untitled query 1"
                         : i == 1 ? "orders"
                         : i == 2 ? "customers"
                         : i == 3 ? "order_items"
                                  : QString("History query %1 · 日本語").arg(i));
        }
        auto* documentBar = static_cast<DocumentTabBar*>(tabs->tabBar());
        documentBar->setTabTag(0, StatusTone::Danger, "Production");
        documentBar->setTabTag(4, StatusTone::Success, "Development");
        QObject::connect(tabs, &QTabWidget::tabCloseRequested, tabs, [tabs](int index) {
            auto* page = tabs->widget(index);
            tabs->removeTab(index);
            delete page;
        });
        layout->addWidget(tabs, 1);
        auto* objectTabs = new QTabBar(host);
        objectTabs->setObjectName("previewObjectTabs");
        for (const auto* label : {"Columns", "Indexes", "Keys", "DDL", "Data"})
            objectTabs->addTab(label);
        objectTabs->setExpanding(false);
        objectTabs->setCurrentIndex(3);
        layout->addWidget(objectTabs, 0, Qt::AlignLeft);
    } else if (id == "toolbar") {
        auto* toolbarBar = new QWidget(host);
        toolbarBar->setProperty("designToolbarSurface", "workspace");
        auto* toolbarLayout = new QVBoxLayout(toolbarBar);
        const auto inset = spacing(Spacing::One);
        toolbarLayout->setContentsMargins(inset, inset, inset, inset);
        auto* workspaceToolbar = new QToolBar("Workspace controls", toolbarBar);
        workspaceToolbar->setObjectName("previewWorkspaceToolbar");
        workspaceToolbar->setProperty("designToolbarVariant", "workspace");
        workspaceToolbar->addWidget(new QLabel("Query controls", workspaceToolbar));
        toolbarLayout->addWidget(workspaceToolbar);
        layout->addWidget(toolbarBar);
        layout->addStretch();
    } else if (id == "scrolling") {
        auto* scroll = new QScrollArea(host);
        auto* content = new QWidget(scroll);
        auto* rows = new QVBoxLayout(content);
        for (int i = 0; i < 40; ++i)
            rows->addWidget(new QLabel(
                QString("Synthetic row %1 · scroll vertically and horizontally").arg(i), content));
        content->setMinimumWidth(2 * dimension(Dimension::SheetWidth));
        scroll->setWidget(content);
        scroll->setWidgetResizable(true);
        layout->addWidget(scroll, 1);
    } else if (id == "separators-splitters") {
        auto* dockHost = new QMainWindow(host);
        dockHost->setObjectName("previewDockResizeHost");
        auto* dock = new QDockWidget("Connections", dockHost);
        dock->setObjectName("previewResizableSidebar");
        dock->setWidget(new QLabel("Navigator objects", dock));
        dockHost->addDockWidget(Qt::LeftDockWidgetArea, dock);
        dockHost->setCentralWidget(new QLabel("Drag the sidebar boundary", dockHost));
        layout->addWidget(dockHost, 1);
        auto* splitter = new QSplitter(Qt::Vertical, host);
        splitter->setObjectName("previewEditorResultsSplit");
        splitter->addWidget(new QPlainTextEdit("SELECT 1;", splitter));
        splitter->addWidget(new QLabel("Results · drag to resize", splitter));
        splitter->setSizes(
            {layoutMetrics().initialEditorHeight, layoutMetrics().initialResultsHeight});
        splitter->setStretchFactor(0, 1);
        splitter->setStretchFactor(1, 1);
        layout->addWidget(splitter, 1);
        auto* line = new QFrame(host);
        line->setFrameShape(QFrame::HLine);
        layout->addWidget(line);
        layout->addWidget(createToolbarSeparator(host));
        auto* tone = createToneLine(host);
        tone->setObjectName("previewToneLine");
        setToneLine(tone, StatusTone::Danger);
        layout->addWidget(tone);
    } else if (id == "button-groups") {
        for (const auto orientation : {Qt::Horizontal, Qt::Vertical}) {
            auto* group = new ButtonGroup(orientation, host);
            for (const auto& label : {"Previous", "1", "2", "Next"}) {
                auto* button = new Button(label, group);
                button->setVariant(ButtonVariant::Outline);
                group->addButton(button);
            }
            layout->addWidget(group);
        }
    } else if (id == "tool-buttons") {
        auto* bar = new QToolBar(host);
        bar->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
        bar->addAction("Primary action");
        auto* disabled = bar->addAction("Disabled action");
        disabled->setEnabled(false);
        auto* overflow = new QToolButton(bar);
        overflow->setProperty("designRole", "menuButton");
        overflow->setObjectName("previewMoreButton");
        overflow->setToolButtonStyle(Qt::ToolButtonTextOnly);
        overflow->setText("More");
        auto* menu = new QMenu(overflow);
        menu->addAction("Another action");
        overflow->setMenu(menu);
        overflow->setPopupMode(QToolButton::InstantPopup);
        bar->addWidget(overflow);
        layout->addWidget(bar);
    } else if (id == "status-line") {
        auto* available = new StatusLine(host);
        available->setObjectName("previewStatusAvailable");
        auto* source = new Text({}, available);
        auto* outcome = new Text({}, available);
        auto* duration = new Text({}, available);
        auto* page = new Text({}, available);
        auto* rows = new Text({}, available);
        auto* previous = new Button({}, available);
        auto* next = new Button({}, available);
        previous->setObjectName("previewStatusPrevious");
        previous->setAccessibleName("Previous page");
        next->setObjectName("previewStatusNext");
        next->setAccessibleName("Next page");
        available->configure({source, outcome, duration, page, rows, previous, next});
        available->setContent(
            {"orders", "Completed", "Executed in 12 ms", "4 KiB visible", "Page 1", "25 rows"},
            StatusLine::State::Success);
        layout->addWidget(available);
        auto* unavailable = new StatusLine(host);
        unavailable->setObjectName("previewStatusUnavailable");
        auto* error = new Text({}, unavailable);
        unavailable->configure({nullptr, error});
        unavailable->setContent(
            {{}, "Failed: relation orders is unavailable [Code: 42P01]", {}, {}, {}, {}},
            StatusLine::State::Error);
        layout->addWidget(unavailable);
        auto* neutral = new StatusLine(host);
        neutral->setObjectName("previewStatusNeutral");
        auto* instruction = new Text({}, neutral);
        neutral->configure({nullptr, instruction}, true);
        neutral->setContent({{}, "Choose a connection to get started", {}, {}, {}, {}},
                            StatusLine::State::Neutral);
        layout->addWidget(neutral);
        auto* tagged = new StatusLine(host);
        tagged->setObjectName("previewStatusTagged");
        auto* taggedText = new Text({}, tagged);
        tagged->configure({nullptr, taggedText});
        auto* tag = new QLabel("Production", tagged);
        tag->setProperty("designRole", "badge");
        tag->setProperty("variant", "error");
        tagged->setLeadingWidget(tag);
        tagged->setContent({{}, "Completed", {}, {}, {}, {}}, StatusLine::State::Success);
        layout->addWidget(tagged);
        auto* pending = new StatusLine(host);
        pending->setObjectName("previewStatusPending");
        auto* pendingOutcome = new Text({}, pending);
        auto* pendingRows = new Text({}, pending);
        pending->configure({nullptr, pendingOutcome, nullptr, nullptr, pendingRows});
        auto* changes = new PendingBar("previewPendingBar", "previewPendingSummary", pending);
        changes->addStep("Undo", "previewPendingUndo", false)->setEnabled(true);
        changes->addStep("Redo", "previewPendingRedo", true);
        changes->addDiscard("previewPendingDiscard")->setEnabled(true);
        changes->addApply("previewPendingApply")->setEnabled(true);
        changes->setSummary("2 changes · 1 edited, 1 deleted");
        changes->show();
        pending->setPendingWidget(changes);
        pending->setContent({{}, "Completed", {}, {}, {}, "6 rows"}, StatusLine::State::Success);
        layout->addWidget(pending);
        auto* loading = new StatusLine(host);
        loading->setObjectName("previewStatusLoading");
        loading->setNeutral();
        loading->setMessage("orders · Loading rows…");
        loading->setBusy(true);
        layout->addWidget(loading);
        auto* notice = new StatusLine(host);
        notice->setObjectName("previewStatusNotice");
        notice->setNeutral();
        notice->showNotice("Copied 3 rows.", 0);
        layout->addWidget(notice);
        auto* detail = new StatusLine(host);
        detail->setObjectName("previewStatusLongError");
        detail->setState(StatusLine::State::Error);
        detail->setMessage(
            QString("Storage could not finish. Retry after checking permissions. ").repeated(20));
        layout->addWidget(detail);
    } else if (id == "panel-state") {
        auto* welcome =
            createPanelStateText("Welcome to the gallery\nChoose a specimen in the list.", host);
        welcome->setObjectName("previewPanelIconText");
        auto* withIcon = createIconPanelState(Icon::Database, welcome, host);
        withIcon->setObjectName("previewPanelIcon");
        layout->addWidget(withIcon);
        auto* empty = createPanelStateText("No saved queries yet.", host);
        empty->setObjectName("previewPanelEmpty");
        layout->addWidget(empty);
        auto* noMatch = createPanelStateText({}, host);
        noMatch->setObjectName("previewPanelNoMatch");
        showPanelState(noMatch, PanelStateKind::NoMatch,
                       "No matching saved queries.\nTry a different filter or clear the search.");
        layout->addWidget(noMatch);
        auto* failed = createPanelStateText({}, host);
        failed->setObjectName("previewPanelFailed");
        showPanelState(failed, PanelStateKind::Failed,
                       "Could not load saved queries: Permission denied. Refresh to try again.");
        layout->addWidget(failed);
    } else if (id == "feedback") {
        auto* badges = new QHBoxLayout;
        badges->setSpacing(spacing(Spacing::Two));
        for (const auto* variant :
             {"default", "secondary", "outline", "error", "success", "warning"}) {
            auto* badge = new QLabel(QString::fromLatin1(variant), host);
            badge->setObjectName(QStringLiteral("previewBadge_%1").arg(variant));
            badge->setProperty("designRole", "badge");
            if (QLatin1String(variant) != QLatin1String("default"))
                badge->setProperty("variant", variant);
            badges->addWidget(badge);
        }
        auto* logo = new QLabel(host);
        logo->setObjectName("previewDriverLogo");
        logo->setPixmap(themedIcon(Icon::PostgreSQL,
                                   resolvedThemeForWidget(*host).colors.textDefault,
                                   dimension(Dimension::Icon))
                            .pixmap(dimension(Dimension::Icon), dimension(Dimension::Icon)));
        badges->addWidget(logo);
        auto* driver = new QLabel("PostgreSQL", host);
        driver->setObjectName("previewDriverBadge");
        driver->setProperty("designRole", "badge");
        driver->setProperty("variant", "outline");
        badges->addWidget(driver);
        badges->addStretch();
        layout->addLayout(badges);
        auto* viewport = host->parentWidget();
        auto* toast = new choscordb::ToastRegion;
        toast->attachTo(viewport);
        layout->addWidget(new QLabel("Success notices reserve reading time; warnings and errors "
                                     "stay until dismissed. New notices wait in order.",
                                     host));
        auto* duration = new QSpinBox(host);
        duration->setObjectName("previewToastSeconds");
        duration->setRange(10, 60);
        duration->setValue(10);
        duration->setSuffix(" s");
        auto* durationRow = new QFormLayout;
        durationRow->addRow("Success reading time (minimum)", duration);
        layout->addLayout(durationRow);
        auto* actions = new QHBoxLayout;
        const struct {
            const char* name;
            const char* title;
            const char* body;
            choscordb::ToastVariant variant;
        } examples[] = {
            {"success", "Saved", "Your changes have been saved.", choscordb::ToastVariant::Success},
            {"warning", "Warning",
             "Suggestions do not include every name, because this catalog is large.",
             choscordb::ToastVariant::Warning},
            {"danger", "Could not save", "Please try again.", choscordb::ToastVariant::Danger},
        };
        for (const auto& example : examples) {
            auto* button = new Button(QString("Show %1 toast").arg(example.name), host);
            button->setObjectName(QString("previewToast_%1").arg(example.name));
            QObject::connect(button, &QPushButton::clicked, toast, [toast, duration, example] {
                toast->showToast(example.title, example.body, example.variant,
                                 duration->value() * 1000);
            });
            actions->addWidget(button);
        }
        auto* progress = new Button("Show progress", host);
        progress->setObjectName("previewToast_progress");
        QObject::connect(progress, &QPushButton::clicked, viewport, [viewport] {
            progressToast(viewport)->showProgress("Exporting", "Writing rows…");
        });
        actions->addWidget(progress);
        auto* finish = new Button("Complete progress", host);
        finish->setObjectName("previewToast_progressDone");
        QObject::connect(finish, &QPushButton::clicked, viewport,
                         [viewport] { clearProgressToast(viewport); });
        actions->addWidget(finish);
        addUndoToastButton(actions, toast);
        layout->addLayout(actions);
        layout->addWidget(new QLabel(
            "A pinned recovery failure stays visible while ordinary notifications wait.", host));
        auto* pinnedActions = new QHBoxLayout;
        auto* showPinned = new Button("Show pinned recovery failure", host);
        showPinned->setObjectName("previewToast_pinned");
        QObject::connect(showPinned, &QPushButton::clicked, toast, [toast] {
            toast->showPinnedToast("Workspace recovery failed", "invalid command input",
                                   choscordb::ToastVariant::Danger);
        });
        pinnedActions->addWidget(showPinned);
        auto* resolvePinned = new Button("Resolve recovery failure", host);
        resolvePinned->setObjectName("previewToast_resolvePinned");
        QObject::connect(resolvePinned, &QPushButton::clicked, toast,
                         [toast] { toast->clearPinnedToast(); });
        pinnedActions->addWidget(resolvePinned);
        auto* replacing = new Button("Show background failure", host);
        replacing->setObjectName("previewToast_replacing");
        QObject::connect(
            replacing, &QPushButton::clicked, toast, [toast, failures = std::make_shared<int>(0)] {
                toast->showReplacingToast(
                    "Error", QString("Pin rebind failed: connection refused (%1)").arg(++*failures),
                    choscordb::ToastVariant::Danger);
            });
        pinnedActions->addWidget(replacing);
        pinnedActions->addStretch();
        layout->addLayout(pinnedActions);
    } else if (id == "tooltip-popover") {
        layout->addWidget(
            new QLabel("Tooltips stay inside this window without taking focus.", host));
        auto* help = new Button("Show tooltip", host);
        help->setToolTip("Synthetic help text · Unicode Việt Nam · no external operation.");
        help->setObjectName("previewOpenTooltip");
        QObject::connect(help, &QPushButton::clicked, help, [help] {
            QHelpEvent event(QEvent::ToolTip, QPoint(0, help->height()),
                             help->mapToGlobal(QPoint(0, help->height())));
            QApplication::sendEvent(help, &event);
        });
        layout->addWidget(help);
        auto* items = new QListWidget(host);
        items->setObjectName("previewTooltipItems");
        auto* item = new QListWidgetItem("Example Postgres", items);
        item->setToolTip("Example Postgres");
        items->setFixedHeight(2 * dimension(Dimension::Row) + spacing(Spacing::Two));
        layout->addWidget(items);
    }
    layout->addStretch();
}
}
