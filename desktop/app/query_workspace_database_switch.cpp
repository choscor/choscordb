#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include "widgets/value_detail_dialog/value_detail_dialog.h"

namespace choscordb {
using bridge_detail::fromRust;
bool QueryWorkspace::switchDatabase(quint64 connection, const SavedProfile& profile) {
    if (stopping_ || workInFlight()) {
        reportBlocked(tr("Finish or cancel active database work before you switch the database."));
        return false;
    }
    if (queryConnection_ != connection || !model_->hasPendingEdits())
        return submitDatabaseSwitch(connection, profile);
    continueWithoutEdits(
        [this, connection, profile] { submitDatabaseSwitch(connection, profile); });
    return true;
}

bool QueryWorkspace::submitDatabaseSwitch(quint64 connection, const SavedProfile& profile) {
    const auto token = nextRequestToken();
    if (!adapter_->switchDatabase(connection, profile, token))
        return false;
    databaseSwitches_.insert(connection, {token, profile});
    return true;
}

void QueryWorkspace::nameConnectionDatabase(quint64 connection, const SavedProfile& profile) {
    connectionSources_.insert(connection, profile);
}

QString QueryWorkspace::connectionAndDatabase(quint64 connection) const {
    const auto source = connectionSource(connection);
    if (!source)
        return driverForConnection(connection);
    const auto database = EngineAdapter::databaseLabel(*source);
    return source->name.isEmpty() ? database
           : database.isEmpty() || database == source->name
               ? source->name
               : tr("%1 · %2").arg(source->name, database);
}

QString QueryWorkspace::renamedLabel(quint64 connection, const QString& name) const {
    const auto source = connectionSource(connection);
    return source && liveConnectionLabel(connection) != source->name
               ? tr("%1 · %2").arg(name, EngineAdapter::databaseLabel(*source))
               : name;
}

void QueryWorkspace::leaveConnection(quint64 connection) {
    if (queryConnection_ == connection) {
        reportStatement(RunAllState::Event::Interrupted);
        stepGridEdit(GridEditEvent::Disconnect);
        clearRowJson();
        jsonResultInvalidated_ = true;
        if (detail_)
            detail_->clearValue();
        if (export_)
            export_->clearQuery();
        busy_ = false;
        cancellationPending_ = false;
        fetching_ = false;
        hasMore_ = false;
        if (adapter_ && query_ && connectionAvailable(connection))
            adapter_->releaseQuery(*query_);
        query_.reset();
        queryConnection_.reset();
        currentPage_.reset();
        clearViewState();
        const auto current = documentState(resultEditor_);
        const auto next = EngineAdapter::queryTransition(current, QueryEvent::Disconnect);
        if (next.allowed && next.state != current)
            setExecutionState(next.state);
    }
    updateActions();
}

void QueryWorkspace::setTransactionActive(quint64 connection, bool active) {
    if (active)
        pendingTransactions_.insert(connection);
    else
        pendingTransactions_.remove(connection);
    emit transactionStateChanged(connection, active);
}

void QueryWorkspace::handleDatabaseSwitchEvent(const BridgeEvent& e) {
    const auto kind = fromRust(e.kind);
    if (kind != "database_switched" && kind != "database_switch_failed")
        return;
    const auto pending = databaseSwitches_.constFind(e.id);
    if (pending == databaseSwitches_.cend() || pending->token != e.request_token)
        return;
    const auto profile = pending->profile;
    databaseSwitches_.erase(pending);
    if (kind == "database_switch_failed") {
        reportFailure(tr("Could not switch the database"), fromRust(e.error),
                      RecoveryHint::CheckConnection);
        return;
    }
    connectionSources_.insert(e.id, profile);
    for (auto& live : liveConnections_)
        if (live.id == e.id)
            live.label =
                profile.id.isEmpty()
                    ? profile.path
                    : tr("%1 · %2").arg(profile.name, EngineAdapter::databaseLabel(profile));
    if (e.has_transaction_state)
        setTransactionActive(e.id, e.transaction_active);
    if (queryConnection_ == e.id)
        invalidateResult();
    for (const auto& result : statementResults_)
        if (result.connection == e.id)
            adapter_->releaseQuery(result.query);
    dropStatementResults(e.id);
    for (const auto& notice : e.warnings)
        emit connectionNotice(fromRust(notice));
    documentChanged();
    emit databaseSwitched(e.id);
    updateActions();
}
}
