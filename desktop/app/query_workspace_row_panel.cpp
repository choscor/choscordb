#include "app/query_workspace.h"
#include "app/related_rows_controller.h"
#include "bridge/engine_adapter.h"
#include "design_system/menu/menu.h"
#include "design_system/table/table_style.h"
#include "widgets/row_panel/related_rows_view.h"
#include "widgets/row_panel/row_panel.h"
#include "widgets/value_detail_dialog/value_detail_dialog.h"

#include <QAction>
#include <QApplication>
#include <QMenu>
#include <QPointer>
#include <QPushButton>
#include <QTableView>
#include <QTimer>

namespace choscordb {
QTableView* QueryWorkspace::rowPanelFields() const {
    return widgets_.rowPanel ? widgets_.rowPanel->fields() : nullptr;
}
QModelIndex QueryWorkspace::modelIndex(const QTableView& view, const QModelIndex& index) const {
    return &view == widgets_.grid ? index : widgets_.rowPanel->sourceIndex(index);
}
void QueryWorkspace::setupCellView(QTableView& view) {
    if (auto* delegate = qobject_cast<design::ResultTableDelegate*>(view.itemDelegate()))
        connect(delegate, &design::ResultTableDelegate::refusalSettled, this,
                &QueryWorkspace::clearReport);
    view.installEventFilter(this);
    view.viewport()->installEventFilter(this);
    const auto detail = [this, &view](const QModelIndex& index) {
        openCellDetail(modelIndex(view, index));
    };
    connect(&view, &QTableView::doubleClicked, this, detail);
    connect(&view, &QTableView::activated, this, detail);
    view.setContextMenuPolicy(Qt::CustomContextMenu);
    connect(&view, &QTableView::customContextMenuRequested, this,
            [this, &view](const QPoint& point) { showCellMenu(view, point); });
}
void QueryWorkspace::setupRowPanel() {
    auto* panel = widgets_.rowPanel.data();
    if (!panel)
        return;
    auto* grid = widgets_.grid;
    panel->setSource(model_);
    panel->fields()->setEditTriggers(grid->editTriggers());
    setupCellView(*panel->fields());
    gridAction(GridCommand::RowPanel)->setCheckable(true);
    connect(panel, &RowPanel::linkActivated, this, &QueryWorkspace::activateForeignKey);
    connect(panel, &RowPanel::closeRequested, this, &QueryWorkspace::toggleRowPanel);
    connect(panel, &RowPanel::fieldChosen, this, [grid](const QModelIndex& index) {
        if (grid->currentIndex() != index)
            grid->setCurrentIndex(index);
    });
    connect(grid->selectionModel(), &QItemSelectionModel::currentChanged, panel, &RowPanel::choose);
    connect(model_, &QAbstractItemModel::modelAboutToBeReset, this, [this] {
        const auto current = widgets_.grid->currentIndex();
        if (widgets_.rowPanel->isOpen() && current.isValid())
            panelRow_ = model_->rowIdentity(current.row(), current.column());
    });
    connect(model_, &QAbstractItemModel::modelReset, this, &QueryWorkspace::restorePanelRow);
    related_ = new RelatedRowsController(adapter_, model_, panel->related(), this);
    connect(panel->related(), &RelatedRowsView::rowsRequested, this,
            [this](const RelatedTable& table, const QString& filter) {
                if (queryConnection_ && queryAvailable() && !stopping_)
                    emit foreignKeyRequested(*queryConnection_, table.object, table.qualifiedName,
                                             filter);
            });
    relatedSync_ = new QTimer(this);
    relatedSync_->setSingleShot(true);
    relatedSync_->setInterval(0);
    connect(relatedSync_, &QTimer::timeout, this, &QueryWorkspace::syncRelatedRows);
    connect(grid->selectionModel(), &QItemSelectionModel::currentChanged, relatedSync_,
            qOverload<>(&QTimer::start));
}
void QueryWorkspace::syncRelatedRows() {
    const auto current = widgets_.grid->currentIndex();
    if (!widgets_.rowPanel->isOpen() || !queryConnection_ || !query_) {
        related_->hide();
        return;
    }
    if (!workInFlight() && !cellMetadataToken_)
        related_->showRow(*queryConnection_, *query_, current);
}
void QueryWorkspace::showRelatedRows() {
    if (!widgets_.rowPanel->isOpen())
        toggleRowPanel();
    syncRelatedRows();
    widgets_.rowPanel->related()->setFocus(Qt::OtherFocusReason);
}
void QueryWorkspace::showCellViews(bool shown) {
    widgets_.grid->setVisible(shown);
    if (widgets_.rowPanel)
        widgets_.rowPanel->setAvailable(shown);
}
void QueryWorkspace::restorePanelRow() {
    if (!panelRow_ || !widgets_.rowPanel->isOpen())
        return;
    if (const auto row = model_->findRow(*panelRow_))
        widgets_.grid->setCurrentIndex(model_->index(*row, panelRow_->column));
}
void QueryWorkspace::toggleRowPanel() {
    auto* panel = widgets_.rowPanel.data();
    auto* grid = widgets_.grid;
    if (panel->isOpen()) {
        const auto* focus = QApplication::focusWidget();
        const bool focused = focus && panel->isAncestorOf(focus);
        panel->hideRow();
        panelRow_.reset();
        if (focused)
            grid->setFocus(Qt::OtherFocusReason);
    } else {
        if (!grid->currentIndex().isValid() && model_->rowCount())
            grid->setCurrentIndex(model_->index(0, 0));
        panel->open(grid->currentIndex());
    }
    syncRowPanelAction();
}
void QueryWorkspace::syncRowPanelAction() {
    const auto* panel = widgets_.rowPanel.data();
    const bool open = panel && panel->isOpen();
    const bool enabled = panel && (open || model_->columnCount() > 0);
    if (relatedSync_)
        relatedSync_->start();
    auto* action = gridAction(GridCommand::RowPanel);
    action->setEnabled(enabled);
    action->setChecked(open);
    if (auto* toggle = widgets_.rowPanelToggle) {
        toggle->setEnabled(enabled);
        toggle->setChecked(open);
    }
}
void QueryWorkspace::selectOnlyCurrentCell() {
    auto* selection = widgets_.grid->selectionModel();
    const auto current = selection->currentIndex();
    if (current.isValid() && selection->selection() != QItemSelection(current, current))
        selection->select(current, QItemSelectionModel::ClearAndSelect);
}
void QueryWorkspace::showCellMenu(QTableView& view, const QPoint& point) {
    QMenu menu(&view);
    menu.setToolTipsVisible(true);
    const bool current = widgets_.grid->model() == model_ && widgets_.grid->selectionModel() &&
                         widgets_.grid->selectionModel()->model() == model_;
    const bool selected = current && widgets_.grid->selectionModel()->hasSelection();
    const QPersistentModelIndex clicked = modelIndex(view, view.indexAt(point));
    menuTarget_ = current ? clicked : QPersistentModelIndex();
    updateGridActions();
    menu.addAction(gridAction(GridCommand::EditCell));
    if (widgets_.addRow)
        appendSetValueMenu(menu, clicked, current);
    appendQuickFilterActions(menu, clicked);
    menu.addSeparator();
    menu.addAction(gridAction(GridCommand::Copy));
    appendCopyMenu(menu, current, selected);
    if (widgets_.addRow) {
        menu.addAction(gridAction(GridCommand::PasteCells));
        menu.addSeparator();
        for (auto command : {GridCommand::AddRow, GridCommand::DuplicateRow,
                             GridCommand::DeleteRows, GridCommand::RestoreRows})
            menu.addAction(gridAction(command));
    }
    menu.addSeparator();
    if (widgets_.rowPanel)
        menu.addAction(gridAction(GridCommand::RowPanel));
    if (widgets_.rowPanel) {
        auto* related = menu.addAction(tr("Related rows"), this, &QueryWorkspace::showRelatedRows);
        related->setObjectName("relatedRows");
        related->setEnabled(current && clicked.isValid() &&
                            !model_->sourceObject(clicked.column()).isEmpty());
    }
    appendJsonViewActions(menu, clicked, current);
    if (widgets_.addRow)
        appendSaveValueAction(menu, clicked, current);
    const QPointer<QueryWorkspace> self(this);
    design::execContextMenu(menu, view.viewport()->mapToGlobal(point));
    if (!self)
        return;
    menuTarget_.reset();
    updateGridActions();
}
void QueryWorkspace::openCellDetail(const QModelIndex& index) {
    if (index.model() != model_)
        return;
    const auto cell = model_->cellValue(index);
    if (!cell)
        return;
    if (const auto* fallback = std::get_if<FallbackText>(&*cell)) {
        if (!detail_)
            detail_ = new ValueDetailDialog(adapter_, widgets_.dialogParent);
        if (const auto error = detail_->openInlineValue(
                fallback->text.toUtf8(), tr("Read-only text · %1").arg(fallback->databaseType),
                false);
            !error.isEmpty())
            reportFailure(tr("Could not open the value"), error, RecoveryHint::Retry);
        return;
    }
    if (const auto* binary = std::get_if<QByteArray>(&*cell)) {
        if (!detail_)
            detail_ = new ValueDetailDialog(adapter_, widgets_.dialogParent);
        const auto type =
            model_->headerData(index.column(), Qt::Horizontal, ResultTableModel::HeaderTypeRole)
                .toString();
        if (const auto error = detail_->openInlineValue(*binary, tr("Binary · %1").arg(type), true);
            !error.isEmpty())
            reportFailure(tr("Could not open the value"), error, RecoveryHint::Retry);
        return;
    }
    if (!query_ || !queryAvailable())
        return;
    const auto value = model_->deferredValue(index);
    if (!value)
        return explainLockedCell(index);
    if (!detail_)
        detail_ = new ValueDetailDialog(adapter_, widgets_.dialogParent);
    detail_->openValue(*query_, value->handle,
                       value->fallback ? tr("Read-only text · %1").arg(value->type) : value->type,
                       value->bytes);
}
}
