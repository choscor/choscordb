#include "app/error_feedback.h"
#include "app/query_workspace.h"
#include "app/query_workspace_p.h"
#include "app/result_filter_bar.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/sql_editor/sql_editor.h"

#include <QLocale>
#include <QPlainTextEdit>
#include <utility>

namespace choscordb {
void QueryWorkspace::message(const QString& value) {
    widgets_.messages->appendPlainText(value);
    if (resultEditor_ && widgets_.currentEditor() == resultEditor_) {
        auto saved = resultEditor_->property("resultStatus").toMap();
        if (saved.value("source").toString() == resultOrigin_) {
            saved.insert("messages", widgets_.messages->toPlainText());
            resultEditor_->setProperty("resultStatus", saved);
        }
    }
}
void QueryWorkspace::reportFailure(const QString& failure, const QString& detail,
                                   RecoveryHint hint) {
    notice_ = EngineAdapter::failureMessage(failure, detail, hint);
    showFailure(widgets_.dialogParent, notice_);
}
void QueryWorkspace::reportBlocked(const QString& reason) {
    notice_ = reason;
    showBlocked(widgets_.dialogParent, notice_);
}
void QueryWorkspace::reportDone(const QString& title, const QString& detail,
                                const ToastAction& action) {
    clearReport();
    if (auto* toast = windowToast(widgets_.dialogParent))
        toast->showToast(title, detail, ToastVariant::Success, action);
}
void QueryWorkspace::clearReport() {
    if (!notice_.isEmpty())
        clearNotice(widgets_.dialogParent, std::exchange(notice_, QString{}));
}
void QueryWorkspace::showQueryFailure(const BridgeEvent& event, const QString& failure) {
    if (!EngineAdapter::queryTransition(documentState(resultEditor_), QueryEvent::Fail).allowed)
        return;
    ExecutionMetrics outcome;
    outcome.nextStep = EngineAdapter::failureMessage(
        tr("Failed"), {},
        EngineAdapter::failureHint(event, widgets_.objectReadOnly ? RecoveryHint::RefreshNavigator
                                                                  : RecoveryHint::CorrectQuery));
    setExecutionState(QueryState::Failed, failure, outcome);
}
void QueryWorkspace::showRefreshFailure(const QString& reason) {
    message(EngineAdapter::failureMessage(tr("Could not refresh the result"), reason,
                                          RecoveryHint::RetryQuery));
}
void QueryWorkspace::handleCommandFailure(const QString& error) {
    const auto* owner = adapter_->commandOwner();
    if (owner != this) {
        if (!owner && !widgets_.sharedAdapter)
            reportFailure(tr("Could not complete the request"), error, RecoveryHint::Retry);
        return;
    }
    commandError_ = error;
    if (fetching_) {
        failResult(EngineAdapter::failureMessage(tr("Could not load the result page"), error,
                                                 RecoveryHint::RetryQuery));
        return;
    }
    updateActions();
}
void QueryWorkspace::fetchPage(quint64 page) {
    submitOwned([this, page] {
        adapter_->fetchPageAt(*query_, page);
        return true;
    });
}
void QueryWorkspace::handleConnectionFailure(const BridgeEvent& event) {
    const auto kind = query_workspace_detail::text(event.kind);
    const auto failure = query_workspace_detail::failureText(event);
    if (executionModeConnection_ == event.id) {
        executionModeToken_ = 0;
        executionModeConnection_.reset();
        executionModeEditor_.clear();
    }
    const auto name = endConnectionAttempt(event.id);
    const bool reportHere = unreportedConnections_.remove(event.id) || name.isEmpty();
    if (kind == "bridge_failed" && workInFlight()) {
        message(failure);
        setExecutionState(QueryState::Failed);
        reportStatement(RunAllState::Event::Interrupted);
    } else if (!widgets_.sharedAdapter && reportHere) {
        if (kind == "connection_failed")
            reportFailure(name.isEmpty() ? tr("Could not keep the connection open")
                                         : tr("Could not connect to %1").arg(name),
                          failure,
                          EngineAdapter::failureHint(event, RecoveryHint::CheckConnection));
        else
            reportFailure(tr("Could not complete the request"), failure,
                          EngineAdapter::failureHint(event, RecoveryHint::Retry));
    }
    if (kind == "connection_failed")
        forgetConnection(event.id);
    updateActions();
}
void QueryWorkspace::forgetConnection(quint64 connection) {
    connectionProfiles_.remove(connection);
    connectionDrivers_.remove(connection);
    connectionSources_.remove(connection);
    connectionSqlModes_.remove(connection);
    connectionTags_.remove(connection);
    connectionRowLimits_.remove(connection);
    databaseSwitches_.remove(connection);
    disconnecting_.remove(connection);
}
QString QueryWorkspace::endConnectionAttempt(quint64 connection) {
    abandonConnectionAttempt(connection);
    return pendingConnections_.take(connection);
}
void QueryWorkspace::abandonConnectionAttempt(quint64 connection) {
    const auto editor = connectionAttemptEditors_.take(connection);
    const auto previous = connectionAttemptStatus_.take(connection);
    if (!editor)
        return;
    editor->setProperty("resultStatus", previous);
    if (editor == widgets_.currentEditor())
        documentChanged();
}
void QueryWorkspace::presentLoadedResult(const QString& detail, bool hasResultPage, quint64 rows) {
    QStringList rowMetric;
    if (!completedAffectedRows_.isEmpty())
        rowMetric << completedAffectedRows_;
    if (hasResultPage)
        rowMetric << resultRowsText(rows);
    setExecutionState(
        EngineAdapter::queryResultState(hasResultPage, rows), detail,
        {completedDurationMs_ ? tr("Executed in %1 ms").arg(*completedDurationMs_) : QString{},
         hasResultPage ? tr("Page %1").arg(currentPage_.value_or(0) + 1) : QString{},
         rowMetric.join(QStringLiteral(" · ")),
         hasResultPage
             ? tr("%1 in memory").arg(QLocale().formattedDataSize(qint64(model_->residentBytes())))
             : QString{},
         {}});
}
void QueryWorkspace::failReferenceFilter(const QString& failure) {
    referenceFilterPending_ = false;
    referenceFilterFailed_ = true;
    currentPage_.reset();
    hasMore_ = false;
    setExecutionState(QueryState::Failed);
    if (!filterBar_)
        return;
    filterBar_->setBusy(false);
    filterBar_->showValidationError(EngineAdapter::failureMessage(
        tr("Could not filter the referenced rows"), failure, RecoveryHint::Refresh));
}
void QueryWorkspace::keepPreviousResult(const QString& failure) {
    const bool fromDraft = proposedFiltersFromDraft_ && filterBar_;
    if (fromDraft)
        filterBar_->showValidationError(failure);
    if (filterBar_)
        filterBar_->setBusy(false);
    if (!fromDraft)
        reportFailure(tr("Could not change the result view"), failure, RecoveryHint::Retry);
    presentLoadedResult({}, currentPage_ && !columns_.empty(), quint64(model_->rowCount()));
}
}
