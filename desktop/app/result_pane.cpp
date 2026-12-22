#include "app/result_pane.h"
#include "app/result_column_header.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/separator/separator.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLabel>
#include <QPlainTextEdit>
#include <QStackedWidget>
#include <QTabBar>
#include <QTableView>
#include <QVBoxLayout>
#include <utility>
namespace choscordb {
namespace {
QLabel* createEditReasonLabel(const char* name, QWidget* parent) {
    auto* label = new design::Text({}, parent);
    label->setTextStyle(design::TextStyle::Callout);
    label->setProperty("designRole", "description");
    label->setObjectName(name);
    label->setAccessibleName(QueryWorkspace::tr("Edit status"));
    label->hide();
    return label;
}
GridEditBar createGridEditBar(QWidget* parent, const GridEditBarNames& names) {
    auto* bar = new QWidget(parent);
    bar->setObjectName(names.bar);
    auto* layout = new QHBoxLayout(bar);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::One));
    layout->addWidget(design::createToolbarSeparator(bar));
    const auto button = [bar, layout](const QString& label, const char* name, design::Icon icon) {
        auto* button = new design::Button({}, bar);
        button->setObjectName(name);
        button->setAccessibleName(label);
        button->setToolTip(label);
        button->setDesignIcon(icon);
        button->setVariant(design::ButtonVariant::Outline);
        button->setButtonSize(design::ButtonSize::IconSmall);
        button->setEnabled(false);
        layout->addWidget(button);
        return button;
    };
    auto* addRow = button(QueryWorkspace::tr("Add row"), names.addRow, design::Icon::Add);
    auto* deleteRows =
        button(QueryWorkspace::tr("Delete rows"), names.deleteRows, design::Icon::Trash);
    auto* restoreRows =
        button(QueryWorkspace::tr("Restore rows"), names.restoreRows, design::Icon::Refresh);
    auto* setNull = button(QueryWorkspace::tr("Set NULL"), names.setNull, design::Icon::Prohibit);
    auto* undoEdit = button(QueryWorkspace::tr("Undo"), names.undoEdit, design::Icon::Undo);
    auto* redoEdit = button(QueryWorkspace::tr("Redo"), names.redoEdit, design::Icon::Redo);
    auto* discardEdits =
        button(QueryWorkspace::tr("Discard"), names.discardEdits, design::Icon::Cancel);
    auto* applyEdits = button(QueryWorkspace::tr("Apply…"), names.applyEdits, design::Icon::Check);
    bar->hide();
    return {bar,      addRow,   deleteRows,   restoreRows, setNull,
            undoEdit, redoEdit, discardEdits, applyEdits};
}

QTabBar* createTabs(QStackedWidget* views, const char* name, QWidget* parent) {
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
    pageLayout->addWidget(pane.grid, 1);
    pane.messages = createMessages(names.messages, text.messages, pane.views);
    pane.views->addWidget(page);
    pane.views->addWidget(pane.messages);

    pane.header = new QWidget(parent);
    pane.header->setObjectName(names.header);
    pane.headerLayout = new QHBoxLayout(pane.header);
    pane.headerLayout->setContentsMargins(
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One),
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One));
    pane.headerLayout->addWidget(createTabs(pane.views, names.tabs, pane.header));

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
    pane.visibleSize = label(names.visibleSize);
    pane.page = label(names.page);
    pane.rows = label(names.rows);
    const auto button = [](const char* name, const QString& title, QWidget* host) {
        auto* created = new design::Button({}, host);
        created->setObjectName(name);
        created->setAccessibleName(title);
        created->setToolTip(title);
        created->setEnabled(false);
        return created;
    };
    pane.previous = button(names.previous, QueryWorkspace::tr("Previous page"), pane.footer);
    pane.next = button(names.next, QueryWorkspace::tr("Next page"), pane.footer);
    pane.footer->configure({pane.summary, pane.outcome, pane.duration, pane.visibleSize, pane.page,
                            pane.rows, pane.previous, pane.next});
    pane.footer->setContent({{}, text.idle, {}, {}, {}, {}}, design::StatusLine::State::Neutral);

    auto* actions = actionParent ? actionParent : pane.header;
    pane.exportResult = button(names.exportResult, QueryWorkspace::tr("Export…"), actions);
    pane.exportResult->setVariant(design::ButtonVariant::Outline);
    pane.exportResult->setButtonSize(design::ButtonSize::IconSmall);
    pane.exportResult->setDesignIcon(design::Icon::Export);
    pane.edits = createGridEditBar(actions, names.edits);
    pane.editReason = createEditReasonLabel(names.editReason, actions);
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
            .addRow = edits.addRow,
            .deleteRows = edits.deleteRows,
            .setNull = edits.setNull,
            .applyEdits = edits.applyEdits,
            .discardEdits = edits.discardEdits,
            .restoreRows = edits.restoreRows,
            .outcome = outcome,
            .durationMetric = duration,
            .pageMetric = page,
            .rowsMetric = rows,
            .visibleSizeMetric = visibleSize,
            .editReason = editReason,
            .editBar = edits.bar,
            .undoEdit = edits.undoEdit,
            .redoEdit = edits.redoEdit};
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
