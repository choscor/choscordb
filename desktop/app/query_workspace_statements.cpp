#include "app/query_settings.h"
#include "app/query_workspace.h"
#include "app/query_workspace_p.h"
#include "app/result_filter_bar.h"
#include "design_system/menu/menu.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPointer>
#include <QSignalBlocker>
#include <QTabBar>
#include <algorithm>
#include <utility>

namespace choscordb {
using query_workspace_detail::nextEditRequestToken;
void QueryWorkspace::setupStatementResults() {
    auto* tabs = widgets_.statementResults;
    if (!tabs)
        return;
    tabs->setVisible(false);
    tabs->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(tabs, &QTabBar::currentChanged, this, &QueryWorkspace::showStatementResult);
    connect(tabs, &QTabBar::customContextMenuRequested, this, [this, tabs](const QPoint& point) {
        const auto index = tabs->tabAt(point);
        if (index < 0 || index >= int(statementResults_.size()))
            return;
        const auto query = statementResults_[size_t(index)].query;
        QMenu menu(tabs);
        menu.setObjectName("statementResultMenu");
        auto* pin = menu.addAction(statementResults_[size_t(index)].pinned ? tr("Unpin result")
                                                                           : tr("Pin result"));
        pin->setObjectName("pinStatementResult");
        connect(pin, &QAction::triggered, this, [this, query] {
            for (auto& result : statementResults_)
                if (result.query == query)
                    result.pinned = !result.pinned;
            syncStatementTabs();
        });
        const QPointer<QueryWorkspace> self(this);
        design::execContextMenu(menu, tabs->mapToGlobal(point));
        if (self)
            updateActions();
    });
}

void QueryWorkspace::setupStopOnFirstError() {
    auto* stop = widgets_.stopOnFirstError;
    if (!stop)
        return;
    const auto sync = [this, stop] {
        stop->setChecked(querySettings_->preferences().stopOnFirstError);
        stop->setEnabled(querySettings_->isReady());
    };
    connect(querySettings_, &QuerySettingsController::preferencesChanged, stop, sync);
    connect(querySettings_, &QuerySettingsController::readyChanged, stop, sync);
    connect(querySettings_, &QuerySettingsController::failed, stop, sync);
    connect(stop, &QAction::triggered, this, [this, sync](bool checked) {
        auto preferences = querySettings_->preferences();
        preferences.stopOnFirstError = checked;
        const auto token = nextRequestToken();
        querySettings_->trackSave(token);
        if (!adapter_->setQueryPreferences(preferences, token))
            sync();
    });
    sync();
}

void QueryWorkspace::reportStatement(RunAllState::Event event) {
    followRun(nextRunStep(event));
}

RunAllStep QueryWorkspace::nextRunStep(RunAllState::Event event) {
    return runAll_.report(event, querySettings_->preferences().stopOnFirstError);
}

void QueryWorkspace::followRun(RunAllStep step) {
    using Effect = RunAllState::Effect;
    while (step.effect == Effect::ReadRest || step.effect == Effect::Submit) {
        bool accepted = false;
        if (step.effect == Effect::ReadRest) {
            accepted = readRemainingRows(step.message);
            if (!accepted) {
                showResultFailure(commandError_);
                step = closeStatement({}, commandError_);
            }
        } else {
            if (!step.message.isEmpty())
                message(step.message);
            accepted = submitStatement(step.statement);
            if (!accepted)
                step = nextRunStep(RunAllState::Event::Interrupted);
        }
        updateActions();
        if (accepted)
            return;
    }
    if (!step.message.isEmpty())
        message(step.message);
    if (const auto changed = std::exchange(changedObjects_, std::nullopt))
        emit objectsChanged(*changed);
}

void QueryWorkspace::startStatements(const QList<RunAllStatement>& statements) {
    statementMessage_ = statements.size() > 1 ? tr("%1: %2") : QString{};
    followRun(runAll_.start(statements));
}

void QueryWorkspace::reportStatementText(const QString& text) {
    message(statementMessage_.isEmpty() || runningStatementLabel_.isEmpty()
                ? text
                : statementMessage_.arg(runningStatementLabel_, text));
}

void QueryWorkspace::reportMoreRows() {
    const bool running = runAll_.active();
    const auto step = nextRunStep(RunAllState::Event::MoreRows);
    if (running && !runAll_.active()) {
        const auto label = runningStatementLabel_;
        recordStatementResult(tr("Some rows are not loaded."), {});
        runningStatementLabel_ = label;
    }
    followRun(step);
}

bool QueryWorkspace::readRemainingRows(const QString& progress) {
    busy_ = true;
    setExecutionState(QueryState::Running, progress);
    return submitOwned([this] { return adapter_->readRemainingRows(*query_); });
}

void QueryWorkspace::showResultFailure(const QString& reason) {
    busy_ = fetching_ = hasMore_ = false;
    message(reason);
    setExecutionState(QueryState::Failed, reason);
}

void QueryWorkspace::failResult(const QString& reason) {
    showResultFailure(reason);
    finishStatement({}, reason);
    updateActions();
}

bool QueryWorkspace::submitStatement(const RunAllStatement& next) {
    const auto connection = queryConnection_.value_or(0);
    clearViewState();
    const auto limited = EngineAdapter::applyRowLimit(
        next.sql, connectionRowLimits_.value(connection), driverForConnection(connection),
        connectionSqlModes_.value(connection));
    executedSql_ = limited.sql;
    appliedRowLimit_ = limited.applied;
    commandError_.clear();
    query_ = submitOwned([&] {
        return adapter_->execute(connection, executedSql_, connectionProfiles_.value(connection),
                                 querySettings_->preferences());
    });
    if (query_ && statementEditor_)
        statementEditor_->setProfileId(connectionProfiles_.value(connection));
    runningStatementLabel_ = query_ ? next.label : QString{};
    resultSetStatement_.clear();
    resultSet_ = 1;
    clearResult();
    currentPage_.reset();
    hasMore_ = false;
    fetching_ = false;
    busy_ = query_.has_value();
    executionFinished_ = !query_.has_value();
    cancellationPending_ = false;
    applyExecutionEvent(busy_ ? QueryEvent::Submit : QueryEvent::Fail, QString{});
    if (!busy_)
        message(EngineAdapter::failureMessage(tr("Could not submit the query"), commandError_,
                                              RecoveryHint::RetryQuery));
    return busy_;
}

QString QueryWorkspace::resultSetLabel() const {
    return tr("%1 · Result %2").arg(resultSetStatement_).arg(resultSet_);
}

void QueryWorkspace::recordStatementResult(const QString& outcome, const QString& error) {
    const auto label = std::exchange(runningStatementLabel_, QString{});
    if (label.isEmpty() || !query_ || !queryConnection_)
        return;
    const auto known = std::ranges::find(statementResults_, *query_, &StatementResult::query);
    if (known == statementResults_.end())
        statementResults_.push_back(
            {*query_, *queryConnection_, label, executedSql_, outcome, error, columns_, false});
    else {
        known->label = label;
        known->outcome = outcome;
        known->error = error;
    }
    syncStatementTabs();
}

void QueryWorkspace::continueResultSets(const QString& outcome) {
    if (!query_ || runningStatementLabel_.isEmpty())
        return finishStatement(outcome, {});
    if (resultSetStatement_.isEmpty())
        resultSetStatement_ = runningStatementLabel_;
    const auto query = *query_;
    runningStatementLabel_ = resultSetLabel();
    recordStatementResult(outcome, {});
    const auto step = nextRunStep(RunAllState::Event::NextResult);
    const auto next = step.effect == RunAllState::Effect::OpenNextResult
                          ? adapter_->nextResultSet(query)
                          : std::nullopt;
    if (!next) {
        resultSetStatement_.clear();
        resultSet_ = 1;
        followRun(step);
        reportStatement(RunAllState::Event::Interrupted);
        return;
    }
    query_ = next;
    ++resultSet_;
    runningStatementLabel_ = resultSetLabel();
    clearViewState();
    clearResult();
    currentPage_.reset();
    completedDurationMs_.reset();
    completedAffectedRows_.clear();
    executionFinished_ = false;
    busy_ = true;
    syncStatementTabs();
}

void QueryWorkspace::finishStatement(const QString& outcome, const QString& error) {
    followRun(closeStatement(outcome, error));
}

RunAllStep QueryWorkspace::closeStatement(const QString& outcome, const QString& error) {
    using Event = RunAllState::Event;
    if (!resultSetStatement_.isEmpty()) {
        if (!runningStatementLabel_.isEmpty())
            runningStatementLabel_ = resultSetLabel();
        resultSetStatement_.clear();
        resultSet_ = 1;
    }
    recordStatementResult(outcome, error);
    if (!queryAvailable())
        return nextRunStep(Event::Interrupted);
    return nextRunStep(error.isEmpty() ? Event::Succeeded : Event::Failed);
}

void QueryWorkspace::showStatementResult(int index) {
    if (index < 0 || index >= int(statementResults_.size()))
        return;
    const auto result = statementResults_[size_t(index)];
    if (query_ == result.query)
        return;
    if (workInFlight() || !connectionAvailable(result.connection))
        return syncStatementTabs();
    resolvePendingEdits([this, result](bool resolved) {
        if (resolved && connectionAvailable(result.connection) &&
            statementResultQuery(result.query))
            openStatementResult(result);
        else
            syncStatementTabs();
    });
}

void QueryWorkspace::openStatementResult(const StatementResult& result) {
    clearViewState();
    clearResult();
    query_ = result.query;
    queryConnection_ = result.connection;
    executedSql_ = result.sql;
    currentPage_.reset();
    hasMore_ = false;
    message(tr("%1: %2").arg(result.label, result.error.isEmpty() ? result.outcome : result.error));
    if (!result.error.isEmpty()) {
        setExecutionState(QueryState::Failed, result.error);
    } else if (result.columns.empty()) {
        setExecutionState(QueryState::CompletedEmpty, result.outcome);
    } else {
        columns_ = result.columns;
        if (filterBar_)
            filterBar_->setColumns(columns_);
        fetching_ = true;
        fetchPage(0);
        setExecutionState(QueryState::CompletedRows, result.outcome);
        inspectResultEdit();
        requestCellMetadata();
    }
    syncStatementTabs();
    updateActions();
}

void QueryWorkspace::releaseStatementResults(bool keepPinned) {
    std::erase_if(statementResults_, [this, keepPinned](const StatementResult& result) {
        if (keepPinned && result.pinned)
            return false;
        if (adapter_ && connectionAvailable(result.connection))
            adapter_->releaseQuery(result.query);
        if (query_ == result.query)
            query_.reset();
        return true;
    });
    syncStatementTabs();
}

void QueryWorkspace::dropStatementResults(quint64 connection) {
    std::erase_if(statementResults_, [connection](const StatementResult& result) {
        return result.connection == connection;
    });
    syncStatementTabs();
}

void QueryWorkspace::replaceStatementQuery(quint64 previous, std::optional<quint64> next) {
    std::erase_if(statementResults_, [previous, next](StatementResult& result) {
        if (result.query != previous)
            return false;
        if (!next)
            return true;
        result.query = *next;
        return false;
    });
    syncStatementTabs();
}

bool QueryWorkspace::statementResultQuery(quint64 query) const {
    return std::ranges::any_of(statementResults_, [query](const StatementResult& result) {
        return result.query == query;
    });
}

void QueryWorkspace::syncStatementTabs() {
    auto* tabs = widgets_.statementResults;
    if (!tabs)
        return;
    const QSignalBlocker blocker(tabs);
    while (tabs->count() > 0)
        tabs->removeTab(0);
    for (const auto& result : statementResults_) {
        const auto index =
            tabs->addTab(result.pinned ? tr("%1 · Pinned").arg(result.label) : result.label);
        tabs->setTabToolTip(index, result.error.isEmpty() ? result.outcome : result.error);
        if (query_ == result.query)
            tabs->setCurrentIndex(index);
    }
}

bool QueryWorkspace::inspectsAfterResult() const {
    return queryConnection_ &&
           EngineAdapter::driverWorkflow(driverForConnection(*queryConnection_)).inspectAfterResult;
}
void QueryWorkspace::inspectResultEdit() {
    if (widgets_.objectReadOnly || executedSql_.isEmpty() || !queryConnection_ || columns_.empty())
        return;
    editTargetToken_ = nextEditRequestToken();
    QStringList names;
    for (const auto& column : columns_)
        names << column.name;
    adapter_->inspectQueryEdit(*queryConnection_, executedSql_, names, editTargetToken_);
}
}
