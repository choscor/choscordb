#include "app/query_workspace.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/table/table_style.h"

#include <QAction>
#include <QApplication>
#include <QKeyEvent>
#include <QMessageBox>
#include <QPointer>
#include <QPushButton>
#include <QTableView>
#include <QTimer>
namespace choscordb {
namespace {
using GridCommand = QueryWorkspace::GridCommand;
struct GridCommandSpec {
    const char* id = nullptr;
    const char* label = nullptr;
    const char* sequence = nullptr;
    const char* name = nullptr;
    bool configurable = true;
};
#ifdef Q_OS_MACOS
constexpr auto chooseColumnsKey = "Ctrl+Alt+C";
#else
constexpr auto chooseColumnsKey = "Ctrl+Alt+F";
#endif
constexpr std::array<GridCommandSpec, QueryWorkspace::GridCommandCount> gridCommands = {{
    {"grid_add_row", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Add row"), "Ctrl+Shift+N",
     nullptr},
    {"grid_duplicate_row", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Duplicate row"),
     "Ctrl+D", "duplicateRow"},
    {"grid_delete_rows", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Delete rows"),
     "Ctrl+Alt+-", "DeleteRows"},
    {"grid_restore_rows", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Restore rows"),
     "Ctrl+Alt+=", "RestoreRows"},
    {"grid_set_null", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Set NULL"), "Del", "SetNull"},
    {"grid_edit_cell", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Edit cell…"), "Shift+Return",
     "editCell"},
    {"grid_apply_edits", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Apply changes…"),
     "Ctrl+Shift+S", nullptr},
    {"grid_discard_edits", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Discard changes…"),
     "Ctrl+Shift+Backspace", nullptr},
    {"grid_choose_columns", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Choose columns…"),
     chooseColumnsKey, "chooseColumns"},
    {"grid_paste_cells", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Paste"), "Ctrl+V",
     "pasteCells"},
    {"grid_undo", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Undo"), "Ctrl+Z", nullptr},
    {"grid_redo", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Redo"), "Ctrl+Shift+Z", nullptr},
    {"grid_copy", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Copy"), "Ctrl+C",
     "copySelectedCells", false},
    {"grid_row_panel", QT_TRANSLATE_NOOP("choscordb::QueryWorkspace", "Row panel"), "Space",
     "rowPanel"},
}};
constexpr auto setNullAlternate = "Backspace";
constexpr auto applyEditsAlternate = "Ctrl+Shift+P";
QString gridLabel(std::size_t command) {
    return QueryWorkspace::tr(gridCommands[command].label);
}
QList<QKeyCombination> keyCandidates(QKeyCombination key) {
    auto modifiers = key.keyboardModifiers() & ~Qt::KeypadModifier;
    const auto code = key.key() == Qt::Key_Enter ? Qt::Key_Return : key.key();
    QList<QKeyCombination> candidates{QKeyCombination(modifiers, code)};
    const bool symbol = code >= Qt::Key_Exclam && code <= Qt::Key_AsciiTilde &&
                        !(code >= Qt::Key_A && code <= Qt::Key_Z) &&
                        !(code >= Qt::Key_0 && code <= Qt::Key_9);
    if (symbol && modifiers.testFlag(Qt::ShiftModifier))
        candidates.append(QKeyCombination(modifiers & ~Qt::ShiftModifier, code));
    return candidates;
}
}
QList<ShortcutDescriptor> QueryWorkspace::gridShortcuts() {
    QList<ShortcutDescriptor> rows;
    for (std::size_t i = 0; i < gridCommands.size(); ++i)
        rows.append({gridCommands[i].id, gridLabel(i), gridCommands[i].sequence,
                     gridCommands[i].configurable, ShortcutScope::ResultGrid});
    rows.append({"grid_set_null_alternate", tr("Set NULL (alternate)"), setNullAlternate, false,
                 ShortcutScope::ResultGrid});
    rows.append({"grid_apply_edits_alternate", tr("Review changes (alternate)"),
                 applyEditsAlternate, false, ShortcutScope::ResultGrid});
    rows.append({"grid_open_reference", tr("Open referenced row"),
                 QKeySequence(design::OpenReferenceKey).toString(QKeySequence::PortableText), false,
                 ShortcutScope::ResultGrid});
    return rows;
}
void QueryWorkspace::setGridShortcut(const QString& id, const QKeySequence& primary) {
    for (std::size_t i = 0; i < gridCommands.size(); ++i) {
        if (id != QLatin1String(gridCommands[i].id))
            continue;
        QList<QKeySequence> keys;
        if (!primary.isEmpty())
            keys.append(primary);
        if (static_cast<GridCommand>(i) == GridCommand::SetNull)
            keys.append(QKeySequence::fromString(setNullAlternate, QKeySequence::PortableText));
        if (static_cast<GridCommand>(i) == GridCommand::ApplyEdits)
            keys.append(QKeySequence::fromString(applyEditsAlternate, QKeySequence::PortableText));
        gridActions_[i]->setShortcuts(keys);
    }
    updateShortcutToolTips();
    emit gridShortcutsChanged();
}
QString QueryWorkspace::gridActionName(GridCommand command) const {
    const auto name = QString::fromLatin1(gridCommands[static_cast<std::size_t>(command)].name);
    const bool rowCommand = command == GridCommand::DeleteRows ||
                            command == GridCommand::RestoreRows || command == GridCommand::SetNull;
    return rowCommand ? widgets_.rowCommands + name : name;
}
QList<QKeySequence> QueryWorkspace::gridShortcutKeys(GridCommand command) const {
    return gridAction(command)->shortcuts();
}
void QueryWorkspace::setupGridCommands() {
    const std::array<QPushButton*, GridCommandCount> buttons = {widgets_.addRow,
                                                                nullptr,
                                                                nullptr,
                                                                nullptr,
                                                                nullptr,
                                                                nullptr,
                                                                widgets_.applyEdits,
                                                                widgets_.discardEdits,
                                                                nullptr,
                                                                nullptr,
                                                                widgets_.undoEdit,
                                                                widgets_.redoEdit,
                                                                nullptr,
                                                                widgets_.rowPanelToggle};
    for (std::size_t i = 0; i < gridActions_.size(); ++i) {
        const auto command = static_cast<GridCommand>(i);
        auto* action = new QAction(gridLabel(i), widgets_.grid);
        action->setObjectName(buttons[i] ? buttons[i]->objectName() : gridActionName(command));
        action->setShortcutContext(Qt::WidgetWithChildrenShortcut);
        widgets_.grid->addAction(action);
        connect(action, &QAction::triggered, this, [this, command] { runGridCommand(command); });
        if (buttons[i])
            connect(buttons[i], &QPushButton::clicked, this,
                    [this, command] { runGridCommand(command); });
        gridActions_[i] = action;
    }
    for (const auto& command : gridCommands)
        setGridShortcut(command.id,
                        QKeySequence::fromString(command.sequence, QKeySequence::PortableText));
    connect(widgets_.grid->selectionModel(), &QItemSelectionModel::currentChanged, this,
            &QueryWorkspace::updateGridActions);
}
QAction* QueryWorkspace::gridAction(GridCommand command) const {
    return gridActions_[static_cast<std::size_t>(command)];
}
QModelIndex QueryWorkspace::gridTarget() const {
    return menuTarget_ ? QModelIndex(*menuTarget_) : widgets_.grid->currentIndex();
}
void QueryWorkspace::updateGridActions() {
    const auto mirror = [this](GridCommand command, const QPushButton* button) {
        gridAction(command)->setEnabled(button && button->isEnabled());
    };
    mirror(GridCommand::AddRow, widgets_.addRow);
    mirror(GridCommand::ApplyEdits, widgets_.applyEdits);
    mirror(GridCommand::DiscardEdits, widgets_.discardEdits);
    mirror(GridCommand::Undo, widgets_.undoEdit);
    mirror(GridCommand::Redo, widgets_.redoEdit);
    const auto target = gridTarget();
    gridAction(GridCommand::DuplicateRow)
        ->setEnabled(gridAction(GridCommand::AddRow)->isEnabled() && target.isValid() &&
                     target.model() == model_);
    gridAction(GridCommand::EditCell)->setEnabled(cellEditEligible(target));
    gridAction(GridCommand::PasteCells)->setEnabled(cellEditEligible(target));
    gridAction(GridCommand::ChooseColumns)->setEnabled(model_->columnCount() > 0);
    syncRowPanelAction();
    for (std::size_t i = 0; i < gridActions_.size(); ++i) {
        auto* action = gridActions_[i];
        const auto reason =
            action->isEnabled() ? QString() : gridBlockedReason(static_cast<GridCommand>(i));
        action->setToolTip(reason.isEmpty() ? gridLabel(i) : reason);
    }
}
void QueryWorkspace::updateShortcutToolTips() {
    const auto describe = [this](GridCommand command, QPushButton* button, const QString& name,
                                 const QString& blocked = {}) {
        const auto key = gridAction(command)->shortcut().toString(QKeySequence::NativeText);
        if (button)
            button->setToolTip(!blocked.isEmpty() ? blocked
                               : key.isEmpty()    ? name
                                                  : name + " · " + key);
    };
    describe(GridCommand::AddRow, widgets_.addRow,
             gridLabel(static_cast<std::size_t>(GridCommand::AddRow)),
             model_->canInsert() ? QString() : readOnlyReason());
    if (auto* apply = widgets_.applyEdits)
        describe(GridCommand::ApplyEdits, apply, apply->accessibleName(),
                 editTransactionGuard().applyEdits);
    const auto describeStep = [&](GridCommand command, QPushButton* button, const QString& step) {
        const auto name = step.isEmpty() ? gridLabel(static_cast<std::size_t>(command)) : step;
        gridAction(command)->setText(name);
        describe(command, button, name);
    };
    describe(GridCommand::RowPanel, widgets_.rowPanelToggle,
             gridLabel(static_cast<std::size_t>(GridCommand::RowPanel)));
    describeStep(GridCommand::Undo, widgets_.undoEdit,
                 model_->undoLabel().isEmpty() && canUndoAppliedEdits()
                     ? tr("Undo applied changes…")
                     : model_->undoLabel());
    describeStep(GridCommand::Redo, widgets_.redoEdit, model_->redoLabel());
}
void QueryWorkspace::showAddedRow() {
    const int row = model_->rowCount() - 1;
    int column = 0;
    while (column + 1 < model_->columnCount() &&
           (widgets_.grid->isColumnHidden(column) ||
            !model_->flags(model_->index(row, column)).testFlag(Qt::ItemIsEditable)))
        ++column;
    const auto added = model_->index(row, column);
    widgets_.grid->setCurrentIndex(added);
    widgets_.grid->setFocus(Qt::OtherFocusReason);
    QTimer::singleShot(0, widgets_.grid,
                       [grid = widgets_.grid, added = QPersistentModelIndex(added)] {
                           if (added.isValid())
                               grid->scrollTo(added);
                       });
}
void QueryWorkspace::replayGridEdit(GridCommand command) {
    if (command == GridCommand::Undo && model_->undoLabel().isEmpty()) {
        if (canUndoAppliedEdits())
            undoAppliedEdits();
        return;
    }
    const auto target = command == GridCommand::Undo ? model_->undoEdit() : model_->redoEdit();
    if (!model_->hasPendingEdits() &&
        EngineAdapter::gridEditTransition(gridEdit_, GridEditEvent::Discard).allowed)
        stepGridEdit(GridEditEvent::Discard);
    if (!target.isValid())
        return;
    widgets_.grid->setCurrentIndex(target);
    widgets_.grid->scrollTo(target);
}
QString QueryWorkspace::gridCommandId(GridCommand command) {
    return QLatin1String(gridCommands[static_cast<std::size_t>(command)].id);
}
bool QueryWorkspace::gridCommandEnabled(GridCommand command) const {
    return gridAction(command)->isEnabled();
}
void QueryWorkspace::describeGridCommand(GridCommand command, QAction& action,
                                         bool available) const {
    const auto* source = gridAction(command);
    const auto label = gridLabel(static_cast<std::size_t>(command));
    const auto keys = source->shortcut();
#ifdef Q_OS_MACOS
    const bool shown = !keys.isEmpty() && keys[0].keyboardModifiers().testAnyFlags(
                                              Qt::ControlModifier | Qt::MetaModifier);
#else
    const bool shown = !keys.isEmpty();
#endif
    action.setText(shown ? label + '\t' + keys.toString(QKeySequence::NativeText) : label);
    action.setCheckable(source->isCheckable());
    action.setChecked(available && source->isChecked());
    action.setEnabled(available && source->isEnabled());
    action.setToolTip(available ? source->toolTip() : label);
}
void QueryWorkspace::reviewEdits() {
    auto* focus = QApplication::focusWidget();
    if (!insideCellEditor(focus) || commitInlineEditor(focus))
        runGridCommand(GridCommand::ApplyEdits);
}
QString QueryWorkspace::gridBlockedReason(GridCommand command) const {
    if (workInFlight() || editabilityPlanning_)
        return {};
    const auto* selection = widgets_.grid->selectionModel();
    const bool selected = selection && selection->hasSelection();
    const auto target = gridTarget();
    switch (command) {
    case GridCommand::AddRow:
    case GridCommand::DuplicateRow:
        if (model_->columnCount() > 0 && !model_->canInsert())
            return readOnlyReason();
        return {};
    case GridCommand::DeleteRows:
        if (model_->columnCount() > 0 && !model_->canDelete() && !model_->hasInsertedRows())
            return readOnlyReason();
        return {};
    case GridCommand::SetNull:
        return selected && !model_->hasEditableCell(selection->selection()) ? editReason_
                                                                            : QString();
    case GridCommand::EditCell:
    case GridCommand::PasteCells:
        return target.isValid() && !(model_->flags(target) & Qt::ItemIsEditable) ? editReason_
                                                                                 : QString();
    case GridCommand::ApplyEdits:
        return model_->hasPendingEdits() ? editTransactionGuard().applyEdits : QString();
    case GridCommand::RestoreRows:
    case GridCommand::DiscardEdits:
    case GridCommand::ChooseColumns:
    case GridCommand::Undo:
    case GridCommand::Redo:
    case GridCommand::Copy:
    case GridCommand::RowPanel:
        return {};
    }
    return {};
}
void QueryWorkspace::explainLockedCell(const QModelIndex& index) {
    if (!index.isValid() || !model_->canInsert() || workInFlight() ||
        model_->flags(index).testFlag(Qt::ItemIsEditable))
        return;
    reportBlocked(editReason_.isEmpty() ? EngineAdapter::gridEditNote(GridEditNote::LockedCell)
                                        : editReason_);
}
void QueryWorkspace::runGridCommand(GridCommand command) {
    if (!gridAction(command)->isEnabled()) {
        if (const auto reason = gridBlockedReason(command); !reason.isEmpty())
            reportBlocked(reason);
        return;
    }
    const auto target = gridTarget();
    const auto* selection = widgets_.grid->selectionModel();
    switch (command) {
    case GridCommand::AddRow:
        if (model_->addRow())
            showAddedRow();
        break;
    case GridCommand::DuplicateRow:
        duplicateRow(target);
        break;
    case GridCommand::DeleteRows:
    case GridCommand::RestoreRows:
        if (selection)
            model_->markRowsDeleted(model_->selectedRows(selection->selection()),
                                    command == GridCommand::DeleteRows);
        break;
    case GridCommand::SetNull:
        if (selection)
            model_->setNull(selection->selection());
        break;
    case GridCommand::EditCell:
        openCellEditor(target);
        break;
    case GridCommand::ApplyEdits:
        applyStagedEdits();
        break;
    case GridCommand::DiscardEdits:
        discardStagedEdits();
        break;
    case GridCommand::ChooseColumns:
        showColumnChooser();
        break;
    case GridCommand::PasteCells:
        pasteCells(target);
        break;
    case GridCommand::Undo:
    case GridCommand::Redo:
        replayGridEdit(command);
        break;
    case GridCommand::Copy:
        copyResult(0);
        break;
    case GridCommand::RowPanel:
        toggleRowPanel();
        break;
    }
}
void QueryWorkspace::duplicateRow(const QModelIndex& index) {
    if (!index.isValid() || index.model() != model_)
        return;
    QString error;
    const bool duplicated = editDuplicable_.size() == static_cast<size_t>(model_->columnCount())
                                ? model_->duplicateRow(index.row(), editDuplicable_, &error)
                                : model_->duplicateRow(index.row(), &error);
    if (!duplicated && !error.isEmpty())
        reportBlocked(error);
}
void QueryWorkspace::discardStagedEdits() {
    ConfirmationDialog box(QMessageBox::Warning, tr("Discard grid changes?"),
                           tr("The staged grid changes are not applied."), QMessageBox::Cancel,
                           widgets_.dialogParent);
    auto* discard =
        box.addActionButton(tr("Discard changes"), ConfirmationDialog::Consequence::Destructive);
    const QPointer<QueryWorkspace> self(this);
    box.exec();
    if (self && box.clickedButton() == discard &&
        gridAction(GridCommand::DiscardEdits)->isEnabled())
        discardGridEdits();
}
std::optional<QueryWorkspace::GridCommand>
QueryWorkspace::gridCommandForKey(QKeyCombination key) const {
    for (const auto candidate : keyCandidates(key))
        for (std::size_t i = 0; i < gridActions_.size(); ++i)
            for (const auto& sequence : gridActions_[i]->shortcuts())
                if (sequence.count() == 1 && sequence[0] == candidate)
                    return static_cast<GridCommand>(i);
    return std::nullopt;
}
QTableView* QueryWorkspace::cellView(const QObject* part) const {
    const auto* widget = qobject_cast<const QWidget*>(part);
    for (auto* view : {widgets_.grid, rowPanelFields()})
        if (view && widget && (widget == view || view->isAncestorOf(widget)))
            return view;
    return nullptr;
}
bool QueryWorkspace::insideCellEditor(const QWidget* part) const {
    const auto* view = cellView(part);
    return view && part != view->viewport() && view->viewport()->isAncestorOf(part);
}
bool QueryWorkspace::commitInlineEditor(QWidget* part) {
    auto* view = cellView(part);
    const auto* editor = view ? view->indexWidget(view->currentIndex()) : nullptr;
    return editor && (editor == part || editor->isAncestorOf(part)) &&
           design::commitCellEditor(*view, design::RejectedDraft::KeepOpen);
}
bool QueryWorkspace::eventFilter(QObject* watched, QEvent* event) {
    auto* view = cellView(watched);
    if (!view)
        return QObject::eventFilter(watched, event);
    if (watched == view->viewport() && event->type() == QEvent::ChildPolished)
        if (auto* editor = qobject_cast<QWidget*>(static_cast<QChildEvent*>(event)->child())) {
            editor->installEventFilter(this);
            for (auto* part : editor->findChildren<QWidget*>())
                part->installEventFilter(this);
        }
    if (watched == rowPanelFields() && event->type() == QEvent::FocusIn)
        selectOnlyCurrentCell();
    if (event->type() != QEvent::ShortcutOverride && event->type() != QEvent::KeyPress)
        return QObject::eventFilter(watched, event);
    if (event->type() == QEvent::KeyPress && watched == view &&
        static_cast<QKeyEvent*>(event)->key() == Qt::Key_F2)
        explainLockedCell(modelIndex(*view, view->currentIndex()));
    const auto command = gridCommandForKey(static_cast<QKeyEvent*>(event)->keyCombination());
    if (!command)
        return QObject::eventFilter(watched, event);
    if (event->type() == QEvent::ShortcutOverride) {
        event->accept();
        return true;
    }
    if (watched != view && watched != view->viewport()) {
        if (*command != GridCommand::ApplyEdits)
            return false;
        if (commitInlineEditor(static_cast<QWidget*>(watched)))
            runGridCommand(GridCommand::ApplyEdits);
        return true;
    }
    if (!insideCellEditor(QApplication::focusWidget()))
        runGridCommand(*command);
    return true;
}
}
