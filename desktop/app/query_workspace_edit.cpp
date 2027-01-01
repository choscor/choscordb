#include "app/query_workspace.h"
#include "app/query_workspace_p.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/sql_review_dialog/sql_review_dialog.h"
#include <QFutureWatcher>
#include <QPointer>
#include <QtConcurrentRun>
#include <algorithm>
#include <memory>
#include <utility>

namespace choscordb {
using query_workspace_detail::nextEditRequestToken;
using query_workspace_detail::text;
namespace {
GridEditRequest editRequest(const QString& driver, const QString& qualifiedName,
                            const QString& parameterStyle, const QString& reason,
                            bool objectReadOnly, const std::vector<ResultColumn>& resultColumns,
                            const std::vector<ResultCellMetadata>& metadata,
                            const std::vector<QString>& names, const std::vector<bool>& keys,
                            const std::vector<bool>& generated, const ResultTableModel& model) {
    GridEditRequest request;
    request.driver = driver;
    request.qualifiedName = qualifiedName;
    request.parameterStyle = parameterStyle;
    request.reason = reason;
    request.objectReadOnly = objectReadOnly;
    if (names.size() != resultColumns.size() || names.size() != keys.size() ||
        names.size() != generated.size())
        return request;
    for (size_t index = 0; index < names.size(); ++index) {
        GridEditColumn column;
        column.name = names[index];
        column.resultName = resultColumns[index].name;
        column.databaseType = resultColumns[index].databaseType;
        column.key = keys[index];
        column.generated = generated[index];
        if (index < metadata.size()) {
            column.enumSourceColumn = metadata[index].sourceColumn;
            column.enumChoices = metadata[index].enumChoices;
        }
        request.columns.push_back(std::move(column));
    }
    const auto& rows = model.rows();
    const auto originalCount = model.originalRowCount();
    const auto& inserted = model.inserted();
    const auto& deleted = model.deleted();
    if (rows.size() != inserted.size() || rows.size() != deleted.size())
        return request;
    for (size_t index = 0; index < rows.size(); ++index) {
        if (!inserted[index] && index >= originalCount)
            return request;
        request.rows.push_back(
            {rows[index], inserted[index] ? ResultTableModel::Row{} : model.originalRow(index),
             model.touchedRow(index), model.expressionRow(index), inserted[index], deleted[index]});
    }
    return request;
}
}
void QueryWorkspace::configureEditability() {
    const auto generation = ++editPolicyGeneration_;
    const auto job = ++editabilityJobToken_;
    if (widgets_.objectReadOnly && model_->columnCount() == static_cast<int>(editKey_.size()))
        model_->setKeyColumns(editKey_);
    if (!queryConnection_ || model_->columnCount() != static_cast<int>(editColumnNames_.size())) {
        editabilityPlanning_ = false;
        updateActions();
        return;
    }
    const auto connection = *queryConnection_;
    model_->setDriver(driverForConnection(connection));
    const auto query = query_;
    const auto targetToken = editTargetToken_;
    const auto qualifiedName = editQualifiedName_;
    auto request = editRequest(driverForConnection(*queryConnection_), editQualifiedName_,
                               editParameterStyle_, editReason_, widgets_.objectReadOnly, columns_,
                               cellMetadata_, editColumnNames_, editKey_, editGenerated_, *model_);
    editabilityPlanning_ = true;
    updateActions();
    auto* watcher = new QFutureWatcher<GridEditEligibility>(this);
    connect(watcher, &QFutureWatcher<GridEditEligibility>::finished, this,
            [this, watcher, job, generation, connection, query, targetToken, qualifiedName] {
                auto eligibility = watcher->result();
                watcher->deleteLater();
                if (job != editabilityJobToken_)
                    return;
                editabilityPlanning_ = false;
                if (generation != editPolicyGeneration_ || queryConnection_ != connection ||
                    query_ != query || editTargetToken_ != targetToken ||
                    editQualifiedName_ != qualifiedName || stopping_ ||
                    !connectionAvailable(connection)) {
                    updateActions();
                    return;
                }
                if (!eligibility.reason.isEmpty())
                    editReason_ = eligibility.reason;
                if (eligibility.canInsert)
                    model_->setEditableColumns(std::move(eligibility.editable),
                                               eligibility.canInsert, eligibility.canDelete,
                                               std::move(eligibility.insertEditable));
                updateActions();
            });
    watcher->setFuture(QtConcurrent::run(
        [request = std::move(request)] { return EngineAdapter::gridEditability(request); }));
}
QString QueryWorkspace::applyRefusal() const {
    return queryConnection_ ? editTransactionGuard().applyEdits
                            : EngineAdapter::gridEditNote(GridEditNote::NeedsConnection);
}
void QueryWorkspace::applyStagedEdits(EditsResolved done) {
    const auto finish = [&done](bool applied) {
        if (done)
            done(applied);
    };
    if (!model_->hasPendingEdits())
        return finish(true);
    const auto editConnection = queryConnection_;
    if (editConnection &&
        (workInFlight() || editabilityPlanning_ || gridEditBusy() || editQualifiedName_.isEmpty()))
        return finish(false);
    if (const auto blocked = applyRefusal(); !editConnection || !blocked.isEmpty()) {
        reportBlocked(blocked);
        return finish(false);
    }
    auto request = editRequest(driverForConnection(*editConnection), editQualifiedName_,
                               editParameterStyle_, editReason_, widgets_.objectReadOnly, columns_,
                               cellMetadata_, editColumnNames_, editKey_, editGenerated_, *model_);
    const auto current = [this, generation = editPolicyGeneration_, connection = *editConnection,
                          query = query_, target = editTargetToken_, name = editQualifiedName_] {
        return generation == editPolicyGeneration_ && queryConnection_ == connection &&
               query_ == query && editTargetToken_ == target && editQualifiedName_ == name &&
               !stopping_ && connectionAvailable(connection);
    };
    if (!stepGridEdit(GridEditEvent::Edit) || !stepGridEdit(GridEditEvent::Plan))
        return finish(false);
    editDone_ = std::move(done);
    emit gridEditPlanningChanged(true);
    updateActions();
    auto* planner = new QFutureWatcher<std::shared_ptr<AppliedEdits>>(this);
    connect(planner, &QFutureWatcher<std::shared_ptr<AppliedEdits>>::finished, this,
            [this, planner, current] {
                const auto edits = planner->result();
                const auto& review = edits->change;
                planner->deleteLater();
                const bool usable = current();
                const bool reviewing =
                    gridEditBusy() &&
                    stepGridEdit(review.error.isEmpty() ? GridEditEvent::Planned
                                                        : GridEditEvent::PlanFailed,
                                 usable ? review.error : QString()) &&
                    review.error.isEmpty();
                emit gridEditPlanningChanged(false);
                updateActions();
                if (!reviewing)
                    return finishGridEdit(false);
                if (!usable || workInFlight())
                    return declineGridEdit();
                confirmReviewedEdits(edits, current);
            });
    planner->setFuture(QtConcurrent::run([request = std::move(request),
                                          connection = *editConnection,
                                          revision = editPolicyGeneration_] {
        return std::make_shared<AppliedEdits>(AppliedEdits{
            EngineAdapter::reviewGridEdits(request, connection, revision),
            EngineAdapter::reviewGridUndo(request, connection, revision), connection, revision});
    }));
}
void QueryWorkspace::confirmReviewedEdits(const std::shared_ptr<AppliedEdits>& edits,
                                          const std::function<bool()>& current) {
    const QPointer<QueryWorkspace> self(this);
    const auto& review = edits->change;
    const bool accepted = confirmSqlReview(widgets_.dialogParent,
                                           {QStringLiteral("gridEdit"), tr("Review grid changes"),
                                            tr("Close grid change review"), review.note,
                                            review.text, tr("Apply changes")});
    if (!self)
        return;
    if (!accepted || !current() || workInFlight())
        return declineGridEdit();
    applyReviewedEdits(edits);
}
void QueryWorkspace::declineGridEdit() {
    if (gridEdit_.edits == EditPhase::Reviewing)
        stepGridEdit(GridEditEvent::Decline);
    finishGridEdit(false);
}
GridUndoRule QueryWorkspace::undoRule(quint64 connection) const {
    return EngineAdapter::gridUndoRule({.shown = queryConnection_ == connection,
                                        .connected = connectionAvailable(connection),
                                        .busy = workInFlight(),
                                        .staged = model_->hasPendingEdits(),
                                        .transactionActive = editTransactionActive()});
}
bool QueryWorkspace::canUndoAppliedEdits() const {
    return appliedEdits_ && undoRule(appliedEdits_->connection).offered;
}
void QueryWorkspace::undoAppliedEdits() {
    if (!appliedEdits_)
        return;
    const auto edits = appliedEdits_;
    if (const auto rule = undoRule(edits->connection); !rule.refusal.isEmpty())
        return reportBlocked(rule.refusal);
    if (!stepGridEdit(GridEditEvent::Undo))
        return;
    const QPointer<QueryWorkspace> self(this);
    const bool accepted = confirmSqlReview(widgets_.dialogParent,
                                           {QStringLiteral("gridUndo"), tr("Undo applied changes"),
                                            tr("Close undo review"), edits->undo.note,
                                            edits->undo.text, tr("Undo changes")});
    if (!self)
        return;
    if (!accepted || !undoRule(edits->connection).refusal.isEmpty()) {
        stepGridEdit(GridEditEvent::Discard);
        return finishGridEdit(false);
    }
    applyReviewedEdits(std::make_shared<AppliedEdits>(AppliedEdits{
        edits->undo, edits->change, edits->connection, edits->revision, !edits->undone}));
}
void QueryWorkspace::applyReviewedEdits(const std::shared_ptr<AppliedEdits>& edits) {
    if (!stepGridEdit(GridEditEvent::Apply))
        return finishGridEdit(false);
    editApplyToken_ = nextEditRequestToken();
    editApplied_ = false;
    applyingEdits_ = edits;
    appliedEdits_.reset();
    if (auto* toast = windowToast(widgets_.dialogParent))
        toast->withdrawToast(appliedReport_.title, appliedReport_.text);
    updateActions();
    const auto refused =
        adapter_ ? adapter_->applyReviewedEdits(edits->change, edits->connection, edits->revision,
                                                connectionProfiles_.value(edits->connection),
                                                editApplyToken_)
                 : EngineAdapter::gridEditNote(GridEditNote::WorkspaceClosed);
    if (refused.isEmpty())
        return;
    stepGridEdit(GridEditEvent::ApplyFailed, refused);
    updateActions();
}
void QueryWorkspace::finishGridEdit(bool applied) {
    if (const auto done = std::exchange(editDone_, {}))
        done(applied);
}
}
