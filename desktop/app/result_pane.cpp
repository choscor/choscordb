#include "app/result_pane.h"
#include "app/result_filter_bar.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/pending_bar/pending_bar.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include "widgets/result_column_header/result_column_header.h"
#include "widgets/row_panel/row_panel.h"
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLabel>
#include <QPlainTextEdit>
#include <QSplitter>
#include <QStackedWidget>
#include <QTabBar>
#include <QTableView>
#include <QVBoxLayout>
#include <utility>
namespace choscordb {
namespace {
QLabel* createEditReasonLabel(const char* name, QWidget* parent) {
    auto* label = new design::Text(QueryWorkspace::tr("Read-only"), parent);
    label->setTextStyle(design::TextStyle::Callout);
    label->setProperty("designRole", "description");
    label->setObjectName(name);
    label->setAccessibleName(QueryWorkspace::tr("Edit status"));
    label->hide();
    return label;
}
design::Button* createAddRow(const char* name, QWidget* parent) {
    auto* button = new design::Button(QueryWorkspace::tr("Row"), parent);
    button->setObjectName(name);
    button->setAccessibleName(QueryWorkspace::tr("Add row"));
    button->setToolTip(button->accessibleName());
    button->setDesignIcon(design::Icon::Add);
    button->setVariant(design::ButtonVariant::Outline);
    button->setButtonSize(design::ButtonSize::Small);
    button->setEnabled(false);
    button->hide();
    return button;
}
GridEditBar createGridEditBar(design::StatusLine* footer, const GridEditBarNames& names) {
    auto* bar = new design::PendingBar(names.bar, names.summary, footer);
    footer->setPendingWidget(bar);
    auto* undoEdit = bar->addStep(QueryWorkspace::tr("Undo"), names.undoEdit, false);
    auto* redoEdit = bar->addStep(QueryWorkspace::tr("Redo"), names.redoEdit, true);
    auto* discardEdits = bar->addDiscard(names.discardEdits);
    return {bar, undoEdit, redoEdit, discardEdits, bar->addApply(names.applyEdits)};
}

}
QTabBar* createResultTabs(QStackedWidget* views, const char* name, QWidget* parent) {
    auto* tabs = new QTabBar(parent);
    tabs->setObjectName(name);
    tabs->setAccessibleName(QueryWorkspace::tr("Result panes"));
    tabs->setExpanding(false);
    tabs->addTab(QueryWorkspace::tr("Results"));
    tabs->addTab(QueryWorkspace::tr("Messages"));
    tabs->setCurrentIndex(views->currentIndex());
    QObject::connect(tabs, &QTabBar::currentChanged, views, &QStackedWidget::setCurrentIndex);
    QObject::connect(views, &QStackedWidget::currentChanged, tabs, &QTabBar::setCurrentIndex);
    return tabs;
}
namespace {
QTableView* createGrid(const char* name, const QString& label, QWidget* parent) {
    auto* grid = new QTableView(parent);
    grid->setObjectName(name);
    grid->setHorizontalHeader(new ResultColumnHeader(grid));
    grid->setAccessibleName(label);
    grid->setFrameShape(QFrame::NoFrame);
    design::configureResultTable(*grid);
    grid->setWordWrap(false);
    grid->verticalHeader()->setDefaultSectionSize(design::dimension(design::Dimension::TableRow));
    grid->horizontalHeader()->setFixedHeight(design::dimension(design::Dimension::Header));
    grid->horizontalHeader()->setStretchLastSection(false);
    return grid;
}
QPlainTextEdit* createMessages(const char* name, const QString& label, QWidget* parent) {
    auto* messages = new QPlainTextEdit(parent);
    messages->setObjectName(name);
    messages->setAccessibleName(label);
    messages->setReadOnly(true);
    messages->setProperty("designRole", "log");
    messages->setFont(
        design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced));
    return messages;
}
design::Button* createPaneButton(const QString& name, const QString& title, QWidget* parent) {
    auto* button = new design::Button({}, parent);
    button->setObjectName(name);
    button->setAccessibleName(title);
    button->setToolTip(title);
    button->setEnabled(false);
    return button;
}
QString rowPanelName(const ResultPaneNames& names) {
    return QLatin1String(names.rowCommands) + "RowPanel";
}
QSplitter* createSplitContent(ResultPaneWidgets& pane, const ResultPaneNames& names,
                              QWidget* parent) {
    auto* content = new QSplitter(Qt::Horizontal, parent);
    content->setObjectName(rowPanelName(names) + "Splitter");
    content->setChildrenCollapsible(false);
    content->addWidget(pane.grid);
    pane.rowPanel = new RowPanel(rowPanelName(names), content);
    content->addWidget(pane.rowPanel);
    content->setStretchFactor(0, 1);
    content->setStretchFactor(1, 0);
    return content;
}
void createPaneActions(ResultPaneWidgets& pane, const ResultPaneNames& names, QWidget* parent) {
    const auto action = [parent](const QString& name, const QString& title, design::Icon icon) {
        auto* button = createPaneButton(name, title, parent);
        button->setVariant(design::ButtonVariant::Outline);
        button->setButtonSize(design::ButtonSize::IconSmall);
        button->setDesignIcon(icon);
        return button;
    };
    pane.rowPanelToggle = action(rowPanelName(names) + "Toggle", QueryWorkspace::tr("Row panel"),
                                 design::Icon::SidePanel);
    pane.rowPanelToggle->setCheckable(true);
    pane.exportResult = action(QLatin1String(names.exportResult), QueryWorkspace::tr("Export…"),
                               design::Icon::Export);
}
}
void ResultPaneWidgets::addActionsTo(QBoxLayout& layout) const {
    layout.addWidget(rowPanelToggle);
    layout.addWidget(exportResult);
}
void ResultPaneWidgets::chainTabOrder(QList<QWidget*> leading) const {
    leading.append({rowPanelToggle, exportResult, grid, rowPanel});
    for (qsizetype index = 1; index < leading.size(); ++index)
        QWidget::setTabOrder(leading[index - 1], leading[index]);
}
ResultPaneWidgets createResultPane(const ResultPaneNames& names, const ResultPaneText& text,
                                   QWidget* parent, QWidget* actionParent) {
    ResultPaneWidgets pane;
    pane.views = new QStackedWidget(parent);
    pane.views->setObjectName(names.views);
    auto* page = new QWidget(pane.views);
    auto* pageLayout = new QVBoxLayout(page);
    pageLayout->setContentsMargins(0, 0, 0, 0);
    pageLayout->setSpacing(0);
    pane.grid = createGrid(names.grid, text.grid, page);
    pageLayout->addWidget(createSplitContent(pane, names, page), 1);
    pane.messages = createMessages(names.messages, text.messages, pane.views);
    pane.views->addWidget(page);
    pane.views->addWidget(pane.messages);

    pane.footer = new design::StatusLine(parent);
    pane.footer->setObjectName(names.footer);
    const auto label = [&pane](const char* name) {
        auto* created = new design::Text({}, pane.footer);
        created->setObjectName(name);
        return created;
    };
    pane.summary = label(names.summary);
    pane.outcome = label(names.outcome);
    pane.duration = label(names.duration);
    pane.page = label(names.page);
    pane.rows = label(names.rows);
    pane.previous =
        createPaneButton(names.previous, QueryWorkspace::tr("Previous page"), pane.footer);
    pane.next = createPaneButton(names.next, QueryWorkspace::tr("Next page"), pane.footer);
    pane.footer->configure({pane.summary, pane.outcome, pane.duration, pane.page, pane.rows,
                            pane.previous, pane.next});
    pane.footer->setContent({{}, text.idle, {}, {}, {}, {}}, design::StatusLine::State::Neutral);

    pane.rowCommands = names.rowCommands;
    pane.filter = new ResultFilterBar(actionParent);
    pane.editReason = createEditReasonLabel(names.editReason, actionParent);
    pane.addRow = createAddRow(names.addRow, actionParent);
    createPaneActions(pane, names, actionParent);
    pane.edits = createGridEditBar(pane.footer, names.edits);
    pane.edits.bar->returnFocusTo(pane.grid);
    return pane;
}
QueryWorkspace::Widgets ResultPaneWidgets::workspaceWidgets(
    QAction* run, QAction* runAll, QAction* cancel, QAction* newConnection,
    std::function<SqlEditor*()> currentEditor, QWidget* dialogParent) const {
    return {.run = run,
            .runAll = runAll,
            .cancel = cancel,
            .newConnection = newConnection,
            .nextPage = next,
            .summary = summary,
            .messages = messages,
            .grid = grid,
            .currentEditor = std::move(currentEditor),
            .dialogParent = dialogParent,
            .previousPage = previous,
            .exportResult = exportResult,
            .addRow = addRow,
            .applyEdits = edits.applyEdits,
            .discardEdits = edits.discardEdits,
            .outcome = outcome,
            .durationMetric = duration,
            .pageMetric = page,
            .rowsMetric = rows,
            .editReason = editReason,
            .pendingChanges = edits.bar,
            .undoEdit = edits.undoEdit,
            .redoEdit = edits.redoEdit,
            .filter = filter,
            .rowCommands = rowCommands,
            .rowPanel = rowPanel,
            .rowPanelToggle = rowPanelToggle};
}
void followExecutionPane(QueryWorkspace* workspace, QStackedWidget* views) {
    QObject::connect(workspace, &QueryWorkspace::executionStateChanged, views,
                     [views](QueryState state) {
                         const auto pane = EngineAdapter::queryPresentation(state).pane;
                         if (pane != ResultPane::Unchanged)
                             views->setCurrentIndex(pane == ResultPane::Messages ? 1 : 0);
                     });
}
}
