#include "app/object_structure_mode.h"
#include "app/object_pane_tabs.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/metrics/metrics.h"
#include "design_system/pending_bar/pending_bar.h"
#include "design_system/toast_region/toast_region.h"
#include "models/navigator_model.h"
#include "widgets/sql_review_dialog/sql_review_dialog.h"
#include "widgets/structure_editor/structure_editor.h"
#include "widgets/structure_editor/structure_grid_editing.h"
#include <QAction>
#include <QTableView>
#include <QVBoxLayout>
#include <utility>

namespace choscordb {
namespace {
std::optional<ObjectInspectionPane> structurePane(int index) {
    for (const auto pane :
         {ObjectInspectionPane::Columns, ObjectInspectionPane::Indexes, ObjectInspectionPane::Keys})
        if (index == int(pane))
            return pane;
    return std::nullopt;
}
}
ObjectStructureMode::ObjectStructureMode(EngineAdapter* adapter, ObjectPaneTabs* panes,
                                         QTableView* grid, QStandardItemModel* model,
                                         QWidget* parent)
    : QWidget(parent), adapter_(adapter), panes_(panes),
      grid_(new StructureGridEditing(grid, model, this)), table_(grid) {
    setObjectName("objectStructureMode");
    connect(grid_, &StructureGridEditing::failed, this,
            [this](const QString& message) { emit statusChanged(message, true, false); });
    connect(grid_, &StructureGridEditing::edited, this,
            [this] { emit statusChanged({}, false, false); });
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::Two),
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::Two));
    edit_ = new design::Button(tr("Edit structure"), parent);
    edit_->setObjectName("objectStructureEdit");
    edit_->setVariant(design::ButtonVariant::Outline);
    edit_->setButtonSize(design::ButtonSize::Small);
    pending_ = new design::PendingBar("objectStructurePending", "objectStructureSummary", parent);
    undo_ = pending_->addStep(tr("Undo"), "objectStructureUndo", false);
    redo_ = pending_->addStep(tr("Redo"), "objectStructureRedo", true);
    pending_->returnFocusTo(grid);
    discard_ = pending_->addDiscard("objectStructureDiscard");
    discard_->setToolTip(tr("Leave structure editing and discard the staged changes."));
    review_ = pending_->addApply("objectStructureReview");
    review_->setToolTip(tr("Review the SQL of the staged structure changes before you apply it."));
    connect(edit_, &QPushButton::clicked, this, [this, grid] {
        grid->setFocus();
        if (const auto reason = begin(); !reason.isEmpty())
            emit statusChanged(reason, true, false);
    });
    connect(undo_, &QPushButton::clicked, this, [this] { step(false); });
    connect(redo_, &QPushButton::clicked, this, [this] { step(true); });
    connect(discard_, &QPushButton::clicked, this, [this] { resolvePendingChanges(); });
    connect(review_, &QPushButton::clicked, this, &ObjectStructureMode::review);
    reviewAction_ = new QAction(review_->accessibleName(), this);
    reviewAction_->setObjectName("objectStructureReviewAction");
    discardAction_ = new QAction(discard_->accessibleName(), this);
    discardAction_->setObjectName("objectStructureDiscardAction");
    for (auto* action : {reviewAction_, discardAction_}) {
        action->setShortcutContext(Qt::WidgetWithChildrenShortcut);
        addAction(action);
    }
    connect(reviewAction_, &QAction::triggered, this, &ObjectStructureMode::review);
    connect(discardAction_, &QAction::triggered, this, [this] { resolvePendingChanges(); });
    connect(panes_, &ObjectPaneTabs::currentChanged, this, &ObjectStructureMode::refresh);
    refresh();
}
void ObjectStructureMode::setDriverResolver(std::function<QString(quint64)> resolver) {
    driverResolver_ = std::move(resolver);
}
QString ObjectStructureMode::driver(quint64 connection) const {
    return driverResolver_ ? driverResolver_(connection) : QString();
}
void ObjectStructureMode::setShortcuts(const QList<QKeySequence>& review,
                                       const QList<QKeySequence>& discard) {
    reviewAction_->setShortcuts(review);
    discardAction_->setShortcuts(discard);
}
bool ObjectStructureMode::hasPendingChanges() const {
    return editor_ && editor_->hasChanges();
}
bool ObjectStructureMode::accepts(const QWidget* target) const {
    return editor_ && isVisible() && (!target || target == table_ || isAncestorOf(target));
}
bool ObjectStructureMode::canStep(bool redo) const {
    return editor_ && !editor_->isApplying() &&
           !(redo ? editor_->redoLabel() : editor_->undoLabel()).isEmpty();
}
void ObjectStructureMode::step(bool redo) {
    if (canStep(redo))
        redo ? editor_->redo() : editor_->undo();
}
void ObjectStructureMode::reviewChanges() {
    reviewAction_->trigger();
}
void ObjectStructureMode::setObject(std::optional<quint64> connection, const QString& objectId,
                                    const QString& kind, const QVariantList& properties,
                                    bool blocked) {
    if (editor_ && objectId != objectId_)
        end();
    connection_ = connection;
    objectId_ = objectId;
    blocked_ = blocked;
    relation_ = EngineAdapter::objectKindTraits(kind).relation;
    unavailable_ = EngineAdapter::structureUnavailableReason(
        connection ? driver(*connection) : QString(), kind,
        NavigatorModel::relationSubtype(properties));
    refresh();
}
QString ObjectStructureMode::unavailableReason() const {
    if (!connection_)
        return tr("Reconnect this object's connection to edit its structure.");
    if (blocked_)
        return tr("Finish or cancel the active Data operation.");
    if (!driverResolver_)
        return tr("The driver of this connection is not known.");
    return unavailable_;
}
QString ObjectStructureMode::begin() {
    if (!editor_) {
        if (const auto reason = unavailableReason(); !reason.isEmpty())
            return reason;
        StructureTable table;
        const auto connection = connection_.value_or(0);
        table.driver = driver(connection);
        if (table.driver.isEmpty())
            return tr("The driver of this connection is not known.");
        editor_ = new StructureEditor(adapter_, connection, std::move(table), objectId_, this);
        editor_->setObjectName("objectStructureEditor");
        layout()->addWidget(editor_);
        connect(editor_, &StructureEditor::stateChanged, this, &ObjectStructureMode::refresh);
        connect(editor_, &StructureEditor::statusChanged, this,
                &ObjectStructureMode::statusChanged);
        connect(editor_, &StructureEditor::applyFailed, this,
                [this](quint64 connection) { emit structureChanged(connection); });
        connect(editor_, &StructureEditor::applied, this, [this](quint64 connection) {
            const auto count = int(editor_->changeCount());
            end();
            emit structureChanged(connection);
            if (auto* toast = windowToast(this))
                toast->showToast(
                    tr("Structure changed"),
                    tr("Applied %1.").arg(EngineAdapter::changeCountText(quint64(count))),
                    ToastVariant::Success);
        });
        editor_->load();
        grid_->setEditor(editor_);
    }
    if (!structurePane(panes_->currentIndex()))
        panes_->setCurrentIndex(int(ObjectInspectionPane::Columns));
    refresh();
    return {};
}
bool ObjectStructureMode::resolvePendingChanges() {
    if (!editor_)
        return true;
    if (editor_->isApplying()) {
        emit statusChanged(tr("Wait for the structure changes to finish."), true, false);
        return false;
    }
    if (editor_->hasChanges() &&
        !ConfirmationDialog::confirm(window(), tr("Discard structure changes?"),
                                     tr("The staged structure changes are not applied."),
                                     tr("Discard changes"),
                                     ConfirmationDialog::Consequence::Destructive))
        return false;
    end();
    return true;
}
void ObjectStructureMode::end() {
    if (!editor_)
        return;
    grid_->setEditor(nullptr);
    editor_->disconnect(this);
    editor_->hide();
    editor_->deleteLater();
    editor_ = nullptr;
    refresh();
}
void ObjectStructureMode::review() {
    if (!editor_ || blocked_)
        return;
    const QPointer<StructureEditor> editor(editor_);
    const auto sql = editor->plannedSql();
    if (!editor->canApply())
        return;
    const auto plan = editor->plan();
    const bool accepted = confirmSqlReview(
        window(), {QStringLiteral("structureChange"),
                   tr("Review structure changes"),
                   tr("Close structure change review"),
                   plan.note,
                   sql,
                   tr("Apply changes"),
                   {},
                   plan.deletesData ? SqlReviewDefault::Cancel : SqlReviewDefault::Accept});
    if (accepted && editor && editor == editor_ && !blocked_)
        editor->apply(sql);
}
void ObjectStructureMode::refresh() {
    const auto pane = structurePane(panes_->currentIndex());
    const auto reason = unavailableReason();
    const bool editing = editor_ != nullptr;
    edit_->setVisible(relation_ && pane.has_value() && !editing);
    edit_->setEnabled(reason.isEmpty());
    edit_->setToolTip(reason.isEmpty() ? tr("Edit the columns, indexes and keys of this table.")
                                       : reason);
    for (auto [button, redo] : {std::pair{undo_, false}, {redo_, true}}) {
        const auto label = !editing ? QString()
                           : redo   ? editor_->redoLabel()
                                    : editor_->undoLabel();
        button->setEnabled(canStep(redo));
        button->setToolTip(!label.isEmpty() ? label : redo ? tr("Redo") : tr("Undo"));
    }
    if (std::exchange(pendingChanges_, hasPendingChanges()) != hasPendingChanges())
        emit pendingChangesChanged();
    discard_->setEnabled(editing && !editor_->isApplying());
    review_->setEnabled(editing && !blocked_ && editor_->canApply());
    reviewAction_->setEnabled(review_->isEnabled() && pane.has_value());
    discardAction_->setEnabled(discard_->isEnabled() && pane.has_value());
    if (editing) {
        editor_->setPane(pane);
        pending_->setSummary(EngineAdapter::changeCountText(editor_->changeCount()));
    }
    pending_->setVisible(editing && pane.has_value());
    setVisible(editing && pane.has_value());
}
}
