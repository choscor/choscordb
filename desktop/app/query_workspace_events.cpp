#include "app/query_settings.h"
#include "app/query_workspace.h"
#include "app/query_workspace_p.h"
#include "app/result_filter_bar.h"
#include "bridge/engine_adapter.h"
#include "bridge/result_column_adapter.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include "widgets/value_detail_dialog/value_detail_dialog.h"

#include <QAction>
#include <QLabel>
#include <QLocale>
#include <QSignalBlocker>
#include <QTableView>
#include <QVariantMap>
#include <QtConcurrent/QtConcurrentRun>
#include <numeric>
#include <string_view>
#include <utility>
namespace choscordb {
using query_workspace_detail::failureText;
using query_workspace_detail::text;
namespace {
QString rowCountText(quint64 count) {
    return EngineAdapter::counted(count, QueryWorkspace::tr("row"));
}
}
QString QueryWorkspace::resultRowsText(quint64 count) const {
    if (!appliedRowLimit_)
        return rowCountText(count);
    return tr("%1 · limited to %2").arg(rowCountText(count), rowCountText(*appliedRowLimit_));
}
namespace {
QString affectedRowsText(quint64 count) {
    return QueryWorkspace::tr("%1 affected").arg(rowCountText(count));
}
Cell cell(const CellDto& value) {
    switch (value.kind) {
    case CellKindDto::Null:
        return std::monostate{};
    case CellKindDto::Boolean:
        return value.boolean;
    case CellKindDto::Integer:
        return static_cast<qint64>(value.integer);
    case CellKindDto::Real:
        return value.real;
    case CellKindDto::Decimal:
        return DecimalValue{text(value.text)};
    case CellKindDto::Binary:
        return QByteArray(reinterpret_cast<const char*>(value.bytes.data()),
                          static_cast<qsizetype>(value.bytes.size()));
    case CellKindDto::Deferred:
        return DeferredValue{value.handle, value.byte_length, text(value.database_type)};
    case CellKindDto::FallbackText:
        return FallbackText{text(value.text), text(value.database_type)};
    case CellKindDto::DeferredFallback:
        return DeferredValue{value.handle, value.byte_length, text(value.database_type), true};
    case CellKindDto::Unavailable:
        return UnavailableValue{text(value.database_type), text(value.text)};
    case CellKindDto::Text:
    case CellKindDto::Date:
    case CellKindDto::Time:
    case CellKindDto::Timestamp:
    case CellKindDto::Uuid:
    case CellKindDto::Json:
        return text(value.text);
    default:
        return UnavailableValue{text(value.database_type),
                                QObject::tr("Unknown value representation")};
    }
}
ResultTableModel::PreparedPage preparePage(const BridgeEvent& page,
                                           std::vector<ResultColumn> columns) {
    std::vector<ResultTableModel::Row> rows;
    std::vector<bool> filterable;
    rows.reserve(page.row_count);
    filterable.reserve(page.cells.size());
    size_t i = 0;
    for (quint32 r = 0; r < page.row_count; ++r) {
        ResultTableModel::Row row;
        row.reserve(page.column_count);
        for (quint32 c = 0; c < page.column_count; ++c, ++i) {
            row.push_back(cell(page.cells[i]));
            filterable.push_back(page.cells[i].foreign_key_filterable);
        }
        rows.push_back(std::move(row));
    }
    return ResultTableModel::preparePage(std::move(columns), std::move(rows), std::move(filterable),
                                         page.first_row);
}
}
void QueryWorkspace::settlePage(bool more) {
    busy_ = false;
    if (more)
        reportMoreRows();
    restorePlace();
    updateActions();
}
void QueryWorkspace::showPage(const BridgeEvent& e, ResultTableModel::PreparedPage page) {
    fetching_ = false;
    if (!model_->setPage(std::move(page), cellMetadata_.size() == columns_.size()
                                              ? cellMetadata_
                                              : std::vector<ResultCellMetadata>{})) {
        if (e.has_lease)
            adapter_->releasePageLease(e.lease_id);
        return failResult(tr("Result page exceeds the grid memory budget."));
    } else {
        configureEditability();
        if (filterBar_)
            filterBar_->setColumns(columns_);
        if (visibleLease_) {
            const auto lease = *visibleLease_;
            visibleLease_.reset();
            adapter_->releasePageLease(lease);
        }
        if (!e.has_lease || !adapter_->shrinkPageLease(e.lease_id, model_->residentBytes())) {
            model_->setPage({}, {}, 0);
            if (e.has_lease)
                adapter_->releasePageLease(e.lease_id);
            currentPage_.reset();
            return failResult(tr("Result page exceeds its transfer reservation."));
        }
        visibleLease_ = e.lease_id;
        currentPage_ = e.page_index;
        if (e.has_duration && !completedDurationMs_)
            completedDurationMs_ = e.duration_ms;
        jsonResultInvalidated_ = false;
        hasMore_ = e.has_more;
        presentLoadedResult(
            e.row_count == 0 && !viewFilters_.isEmpty()
                ? tr("No rows match the active filters · Clear filters to restore all rows")
                : QString{},
            !columns_.empty(), e.row_count);
        if (filterBar_)
            filterBar_->setBusy(false);
        if (initialFilterPending_) {
            initialFilterPending_ = false;
            model_->setPage(columns_, {}, 0);
            if (visibleLease_) {
                adapter_->releasePageLease(*visibleLease_);
                visibleLease_.reset();
            }
            if (const auto draft = EngineAdapter::resultFilterDraft(initialFilter_).condition)
                submitResultView({*draft}, {});
            if (!viewBusy_) {
                failReferenceFilter(commandError_);
            }
        } else if (deferredViewRequest_ && !model_->hasPendingEdits()) {
            deferredViewRequest_ = false;
            preserveViewOnRefresh_ = false;
            submitResultView(deferredViewFilters_, deferredViewSorts_);
        } else if (preserveViewOnRefresh_) {
            preserveViewOnRefresh_ = false;
            viewRefreshQuery_.reset();
            if (!viewFilters_.isEmpty() || !viewSorts_.isEmpty())
                submitResultView(viewFilters_, viewSorts_);
        }
    }
    settlePage(e.has_more);
}
void QueryWorkspace::dropPageBuild() {
    pageBuild_ = nextRequestToken();
    if (const auto lease = std::exchange(buildingLease_, std::nullopt); lease && adapter_)
        adapter_->releasePageLease(*lease);
}
void QueryWorkspace::takeCellMetadata(const BridgeEvent& e, bool loaded) {
    cellMetadataToken_ = 0;
    cellMetadata_.clear();
    if (loaded && e.result_cell_metadata.size() == columns_.size()) {
        cellMetadata_.reserve(e.result_cell_metadata.size());
        for (const auto& source : e.result_cell_metadata) {
            ResultCellMetadata metadata;
            metadata.sourceColumn = text(source.source_column);
            metadata.sourceObject = text(source.source_object);
            metadata.sourceQualifiedName = text(source.source_qualified_name);
            if (source.nullability == 0 || source.nullability == 1)
                metadata.nullable = source.nullability == 1;
            metadata.boolean = source.boolean;
            for (const auto& choice : source.enum_choices)
                metadata.enumChoices << text(choice);
            metadata.targetObject = text(source.fk_target_object);
            metadata.targetQualifiedName = text(source.fk_target_qualified_name);
            metadata.targetColumn = text(source.fk_target_column);
            cellMetadata_.push_back(std::move(metadata));
        }
        if (model_->columnCount() == static_cast<int>(cellMetadata_.size()))
            model_->setCellMetadata(cellMetadata_);
        configureEditability();
    }
    updateActions();
}
namespace {
QString appliedChangesText(const BridgeEvent& e) {
    const auto rows =
        std::accumulate(e.edit_affected_rows.begin(), e.edit_affected_rows.end(), quint64{0});
    return QueryWorkspace::tr("Applied %1 (%2).")
        .arg(EngineAdapter::changeCountText(e.edit_affected_rows.size()), affectedRowsText(rows));
}
}

ToastAction QueryWorkspace::offerEditUndo() {
    const auto edits = std::exchange(applyingEdits_, {});
    if (!edits || !edits->undo.error.isEmpty())
        return {};
    appliedEdits_ = edits;
    return {tr("Undo"), [self = QPointer<QueryWorkspace>(this), edits] {
                if (self && self->appliedEdits_ == edits)
                    self->undoAppliedEdits();
            }};
}
void QueryWorkspace::settleGridEdit(const BridgeEvent& e, bool applied) {
    editApplied_ = applied;
    if (gridEditBusy())
        stepGridEdit(static_cast<GridEditEvent>(e.edit_outcome),
                     editApplied_
                         ? QString()
                         : EngineAdapter::failureMessage(
                               text(e.error), {},
                               EngineAdapter::failureHint(e, RecoveryHint::CorrectChanges)));
    if (editApplied_) {
        rememberPlace();
        model_->clearAppliedEdits();
        reportDone(tr("Changes applied"), appliedChangesText(e), offerEditUndo());
        preserveViewOnRefresh_ = true;
        if (widgets_.objectReadOnly && queryConnection_)
            openObjectData(*queryConnection_, objectId_, resultOrigin_,
                           querySettings_->preferences(), true, {}, objectTime_);
        else if (queryConnection_ && !executedSql_.isEmpty()) {
            const auto previous = query_;
            if (query_)
                adapter_->releaseQuery(*query_);
            rememberPlace();
            clearResult();
            currentPage_.reset();
            query_ = submitOwned([this] {
                return adapter_->execute(*queryConnection_, executedSql_,
                                         connectionProfiles_.value(*queryConnection_),
                                         querySettings_->preferences());
            });
            if (previous)
                replaceStatementQuery(*previous, query_);
            if (query_)
                viewRefreshQuery_ = query_;
            else {
                preserveViewOnRefresh_ = false;
                clearViewState();
                showRefreshFailure(commandError_);
            }
            busy_ = query_.has_value();
            executionFinished_ = !busy_;
        }
    } else {
        deferredViewRequest_ = false;
        if (filterBar_)
            filterBar_->restoreApplied();
    }
}
void QueryWorkspace::noteChangedObjects() {
    if (queryConnection_ &&
        EngineAdapter::changesObjects(executedSql_, driverForConnection(*queryConnection_),
                                      connectionSqlModes_.value(*queryConnection_)))
        changedObjects_ = queryConnection_;
}
void QueryWorkspace::dropRefreshedView() {
    if (preserveViewOnRefresh_ && viewRefreshQuery_ == query_) {
        preserveViewOnRefresh_ = false;
        viewRefreshQuery_.reset();
        const bool filtered = !viewFilters_.isEmpty() || !viewSorts_.isEmpty();
        clearViewState();
        if (filtered)
            showRefreshFailure(tr("The previous result view is no longer valid"));
    }
}
void QueryWorkspace::handleEvent(const BridgeEvent& e) {
    const auto eventKind = text(e.kind);
    if (eventKind == "session_sql_mode") {
        connectionSqlModes_.insert(e.id, text(e.sql_mode));
        if (executionModeToken_ != 0 && e.request_token == executionModeToken_ &&
            executionModeConnection_ == e.id) {
            executionModeToken_ = 0;
            executionModeConnection_.reset();
            if (selectedConnection() == e.id && widgets_.currentEditor() == executionModeEditor_ &&
                executionModeEditor_ && executionModeEditor_->text() == executionModeSql_ &&
                static_cast<quint64>(executionModeEditor_->SendScintilla(
                    QsciScintilla::SCI_GETCURRENTPOS)) == executionModeCursor_ &&
                static_cast<quint64>(executionModeEditor_->SendScintilla(
                    QsciScintilla::SCI_GETSELECTIONSTART)) == executionModeStart_ &&
                static_cast<quint64>(executionModeEditor_->SendScintilla(
                    QsciScintilla::SCI_GETSELECTIONEND)) == executionModeEnd_) {
                executionModeReady_ = true;
                execute(executionModeScope_);
                executionModeReady_ = false;
            }
            executionModeEditor_.clear();
            executionModeSql_.clear();
            updateActions();
        }
        return;
    }
    if ((eventKind == "edit_target" || eventKind == "edit_target_failed" ||
         eventKind == "edit_query" || eventKind == "edit_query_failed") &&
        e.request_token == editTargetToken_ && queryConnection_ == e.id) {
        editColumnNames_.clear();
        editKey_.clear();
        editGenerated_.clear();
        editDuplicable_.clear();
        editQualifiedName_.clear();
        if (eventKind.endsWith("_failed"))
            editReason_ = text(e.error);
        else {
            editQualifiedName_ = text(e.edit_target.qualified_name);
            editReason_ = text(e.edit_target.reason);
            editParameterStyle_ = text(e.edit_target.parameter_style);
            for (const auto& column : e.edit_target.columns) {
                editColumnNames_.push_back(text(column.name));
                editKey_.push_back(column.key);
                editGenerated_.push_back(column.generated);
                editDuplicable_.push_back(column.duplicable);
            }
        }
        configureEditability();
        updateActions();
        return;
    }
    if ((eventKind == "result_cells" || eventKind == "result_cells_failed") &&
        e.request_token == cellMetadataToken_ && queryConnection_ == e.id &&
        cellMetadataQuery_ == query_) {
        takeCellMetadata(e, eventKind == "result_cells");
        return;
    }
    if ((eventKind == "edit_applied" || eventKind == "edit_failed") &&
        e.request_token == editApplyToken_ && queryConnection_ == e.id) {
        settleGridEdit(e, eventKind == "edit_applied");
        updateActions();
        return;
    }
    if (eventKind == "transaction_state") {
        setTransactionActive(e.id, e.transaction_active);
        updateActions();
        return;
    }
    if (eventKind == "connected") {
        if (e.has_transaction_state)
            setTransactionActive(e.id, e.transaction_active);
        const auto name = pendingConnections_.take(e.id);
        {
            const auto label = name.isEmpty() ? tr("Connection %1").arg(e.id) : name;
            liveConnections_.append({e.id, label});
            if (auto* editor = widgets_.currentEditor(); editor && !editor->hasAssignedTarget()) {
                editor->setConnectionTarget(e.id, label);
                editor->setProfileId(connectionProfiles_.value(e.id));
            }
        }
        if (connectionAttemptEditors_.contains(e.id)) {
            auto* editor = connectionAttemptEditors_.take(e.id).data();
            const auto previous = connectionAttemptStatus_.take(e.id);
            const auto previousState =
                QueryState(previous.value("state", int(QueryState::Idle)).toInt());
            if (editor && editor == resultEditor_ &&
                EngineAdapter::queryPresentation(previousState).tone == Tone::Success &&
                previous.value("source").toString() == resultOrigin_)
                editor->setProperty("resultStatus", previous);
            else if (const auto next = EngineAdapter::queryTransition(documentState(editor),
                                                                      QueryEvent::SessionReady);
                     next.allowed)
                setDocumentStatus(editor, next.state, {}, {});
            else
                message(next.error);
        }
        for (const auto& notice : e.warnings)
            emit connectionNotice(text(notice));
        documentChanged();
        emit connectionReady(e.id);
        updateActions();
        return;
    }
    if (eventKind == "connection_failed" || eventKind == "operation_failed" ||
        eventKind == "bridge_failed") {
        handleConnectionFailure(e);
        return;
    }
    if (eventKind == "disconnected") {
        if (executionModeConnection_ == e.id) {
            executionModeToken_ = 0;
            executionModeConnection_.reset();
            executionModeEditor_.clear();
        }
        forgetConnection(e.id);
        endConnectionAttempt(e.id);
        pendingTransactions_.remove(e.id);
        dropStatementResults(e.id);
        liveConnections_.removeIf([&e](const LiveConnection& live) { return live.id == e.id; });
        documentChanged();
        if (queryConnection_ == e.id) {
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
        return;
    }
    if (!query_ || e.id != *query_)
        return;
    if (eventKind == "result_view_progress") {
        setExecutionState(
            QueryState::Running,
            tr("Preparing result view · %1 scanned").arg(rowCountText(e.result_view_scanned_rows)));
        updateActions();
        return;
    }
    if (eventKind == "result_view_applied") {
        referenceFilterPending_ = false;
        referenceFilterFailed_ = false;
        viewFilters_ = proposedViewFilters_;
        viewSorts_ = proposedViewSorts_;
        if (filterBar_)
            filterBar_->markApplied(viewFilters_);
        updateSortIndicator();
        viewBusy_ = false;
        fetching_ = true;
        currentPage_.reset();
        hasMore_ = false;
        fetchPage(0);
        setExecutionState(QueryState::Running,
                          tr("Loading result view · %1 matching rows").arg(e.result_view_rows));
        updateActions();
        return;
    }
    if (eventKind == "result_view_failed") {
        viewBusy_ = false;
        const auto failureDetail = failureText(e);
        if (referenceFilterPending_ || referenceFilterFailed_) {
            model_->setPage(columns_, {}, 0);
            failReferenceFilter(failureDetail);
            updateActions();
            return;
        }
        keepPreviousResult(failureDetail);
        updateActions();
        return;
    }
    if (eventKind == "query_state") {
        const auto state = static_cast<QueryState>(e.query_state);
        const bool busy = EngineAdapter::queryPresentation(state).busy;
        if (cancellationPending_ && state != QueryState::Cancelling && busy)
            return;
        busy_ = busy;
        if (!busy) {
            cancellationPending_ = false;
            executionFinished_ = true;
            if (state == QueryState::Cancelled) {
                reportStatement(RunAllState::Event::StopRequested);
                runningStatementLabel_.clear();
            }
        }
        setExecutionState(state);
        updateActions();
    } else if (eventKind == "schema") {
        if (cancellationPending_ || !queryAvailable())
            return;
        clearResult();
        columns_.reserve(e.columns.size());
        for (const auto& c : e.columns)
            columns_.push_back(resultColumn(c));
        if (filterBar_)
            filterBar_->setColumns(columns_);
        const bool inspectNow = queryConnection_ && !columns_.empty() && !inspectsAfterResult();
        if (!widgets_.objectReadOnly && inspectNow && !executedSql_.isEmpty()) {
            editQualifiedName_.clear();
            editReason_ = tr("Checking query edit eligibility…");
        }
        if (inspectNow) {
            inspectResultEdit();
            requestCellMetadata();
        }
        quint64 bytes = columns_.capacity() * sizeof(ResultColumn);
        for (const auto& column : columns_)
            bytes += 96 + sizeof(QChar) * (column.name.capacity() + column.databaseType.capacity() +
                                           column.timezone.capacity());
        if (!e.has_lease || !adapter_->retainTransfer(e.lease_id, bytes)) {
            clearResult();
            return failResult(tr("Result schema exceeds its transfer reservation."));
        }
        schemaLease_ = e.lease_id;
        fetching_ = true;
        fetchPage(0);
        updateActions();
    } else if (eventKind == "stored_page") {
        if (cancellationPending_)
            return;
        if (const auto error = EngineAdapter::pageShapeError(e, columns_.size()); !error.isEmpty())
            return failResult(error);
        auto page = adapter_->retainEvent(e);
        if (!page)
            return failResult(tr("Result page is no longer available."));
        dropPageBuild();
        if (page->has_lease)
            buildingLease_ = page->lease_id;
        QtConcurrent::run([page, columns = columns_] {
            return preparePage(*page, columns);
        }).then(this, [this, page, build = pageBuild_](ResultTableModel::PreparedPage prepared) {
            if (build != pageBuild_)
                return;
            buildingLease_.reset();
            showPage(*page, std::move(prepared));
        });
    } else if (eventKind == "query_finished") {
        if (queryConnection_ && e.has_sql_mode)
            connectionSqlModes_.insert(*queryConnection_, text(e.sql_mode));
        else if (queryConnection_)
            connectionSqlModes_.remove(*queryConnection_);
        const bool inspectNow = !e.has_more_results && inspectsAfterResult();
        if (inspectNow) {
            inspectResultEdit();
            requestCellMetadata();
        }
        noteChangedObjects();
        cancellationPending_ = false;
        executionFinished_ = true;
        fetching_ = false;
        if (e.has_transaction_state && queryConnection_) {
            if (e.transaction_active)
                pendingTransactions_.insert(*queryConnection_);
            else
                pendingTransactions_.remove(*queryConnection_);
            emit transactionStateChanged(*queryConnection_, e.transaction_active);
        }
        busy_ = false;
        for (const auto& warning : e.warnings)
            message(text(warning));
        const auto outcome = e.has_affected_rows ? tr("Completed in %1 ms; %2.")
                                                       .arg(e.duration_ms)
                                                       .arg(affectedRowsText(e.affected_rows))
                                                 : tr("Completed in %1 ms.").arg(e.duration_ms);
        reportStatementText(outcome);
        completedDurationMs_ = e.duration_ms;
        const bool hasResultPage = currentPage_ && !columns_.empty();
        completedAffectedRows_ =
            e.has_affected_rows ? affectedRowsText(e.affected_rows) : QString{};
        presentLoadedResult({}, hasResultPage, quint64(model_->rowCount()));
        if (e.has_more_results)
            continueResultSets(outcome);
        else
            finishStatement(outcome, {});
        updateActions();
    } else if (eventKind == "query_failed") {
        if (queryConnection_)
            connectionSqlModes_.remove(*queryConnection_);
        dropRefreshedView();
        cancellationPending_ = false;
        executionFinished_ = true;
        busy_ = false;
        fetching_ = false;
        hasMore_ = false;
        const auto failure = failureText(e);
        reportStatementText(failure);
        showQueryFailure(e, failure);
        finishStatement({}, failure);
        updateActions();
    }
}
}
