#include "app/query_workspace.h"
#include "app/query_settings.h"
#include "app/query_workspace_p.h"
#include "app/result_filter_bar.h"
#include "bridge/engine_adapter.h"
#include "bridge/result_column_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/modal_panel/modal_panel.h"
#include "design_system/pending_bar/pending_bar.h"
#include "design_system/right_sheet/right_sheet.h"
#include "design_system/separator/separator.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include "widgets/value_detail_dialog/value_detail_dialog.h"

#include <QAction>
#include <QDialog>
#include <QDialogButtonBox>
#include <QEventLoop>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLabel>
#include <QLayout>
#include <QMenu>
#include <QMessageBox>
#include <QPersistentModelIndex>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QShortcut>
#include <QSignalBlocker>
#include <QTableView>
#include <QTimer>
#include <QVBoxLayout>
#include <QVariantMap>
namespace choscordb {
using query_workspace_detail::nextEditRequestToken;
using query_workspace_detail::text;
QueryWorkspace::QueryWorkspace(Widgets widgets, QObject* parent)
    : QObject(parent), widgets_(std::move(widgets)),
      adapter_(widgets_.sharedAdapter ? widgets_.sharedAdapter
                                      : new EngineAdapter(this, widgets_.storagePath)),
      model_(new ResultTableModel(this)) {
    widgets_.grid->setModel(model_);
    if (auto* delegate = qobject_cast<design::ResultTableDelegate*>(widgets_.grid->itemDelegate()))
        connect(delegate, &design::ResultTableDelegate::linkActivated, this,
                &QueryWorkspace::activateForeignKey);
    widgets_.grid->verticalHeader()->setContextMenuPolicy(Qt::PreventContextMenu);
    connect(widgets_.grid->selectionModel(), &QItemSelectionModel::selectionChanged, this, [this] {
        ++selectionGeneration_;
        updateSetNullAction();
        updateGridActions();
    });
    setupGridCommands();
    setupRowLimit();
    setupSafetyLevel();
    setupResultViewControls();
    setupStatementResults();
    setupColumnChooser();
    querySettings_ = new QuerySettingsController(adapter_, this);
    setupStopOnFirstError();
    setupCellEditor();
    connect(querySettings_, &QuerySettingsController::readyChanged, this,
            [this](bool) { updateActions(); });
    connect(querySettings_, &QuerySettingsController::failed, this, [this](const QString& error) {
        reportFailure(tr("Could not use the query preferences"), error,
                      RecoveryHint::OpenPreferences);
    });
    connect(adapter_, &EngineAdapter::historyWriteFailed, this,
            [this](quint64, const QString& error) {
                reportFailure(tr("Could not save the query to history"), error,
                              RecoveryHint::CheckFile);
            });
    if (widgets_.exportResult)
        connect(widgets_.exportResult, &QPushButton::clicked, this, [this] {
            if (!query_ || exporting_ || !queryAvailable())
                return;
            if (!export_) {
                export_ = new ExportDialog(adapter_, widgets_.dialogParent);
                connect(export_, &ExportDialog::exportRunningChanged, this, [this](bool running) {
                    exporting_ = running;
                    updateActions();
                });
            }
            export_->setQuery(*query_);
            export_->setResultViewActive(!viewFilters_.isEmpty() || !viewSorts_.isEmpty());
            export_->show();
            export_->raise();
        });
    const auto openDetail = [this](const QModelIndex& index) {
        if (index.model() != model_ || widgets_.grid->model() != model_)
            return;
        const auto cell = model_->cellValue(index);
        if (!cell)
            return;
        if (const auto* fallback = std::get_if<FallbackText>(&*cell)) {
            if (!detail_)
                detail_ = new ValueDetailDialog(adapter_, widgets_.dialogParent);
            if (const auto error = detail_->openInlineValue(
                    fallback->text.toUtf8(),
                    tr("Server text fallback · %1").arg(fallback->databaseType), false);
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
            if (const auto error =
                    detail_->openInlineValue(*binary, tr("Binary · %1").arg(type), true);
                !error.isEmpty())
                reportFailure(tr("Could not open the value"), error, RecoveryHint::Retry);
            return;
        }
        if (!query_ || !queryAvailable())
            return;
        const auto value = model_->deferredValue(index);
        if (!value)
            return;
        if (!detail_)
            detail_ = new ValueDetailDialog(adapter_, widgets_.dialogParent);
        detail_->openValue(*query_, value->handle,
                           value->fallback ? tr("Server text fallback · %1").arg(value->type)
                                           : value->type,
                           value->bytes);
    };
    connect(widgets_.grid, &QTableView::doubleClicked, this, openDetail);
    connect(widgets_.grid, &QTableView::activated, this, openDetail);
    connect(model_, &ResultTableModel::pendingEditsChanged, this,
            &QueryWorkspace::pendingEditsChanged);
    connect(adapter_, &QObject::destroyed, this, [this] {
        if (gridEdit_.edits == EditPhase::Applying)
            stepGridEdit(GridEditEvent::ApplyFailed,
                         EngineAdapter::gridEditNote(GridEditNote::WorkspaceClosed));
    });
    connect(model_, &ResultTableModel::cellEditRejected, this, [this](const QString& reason) {
        reportFailure(tr("Could not change the cell"), reason, RecoveryHint::CheckValue);
    });
    connect(model_, &ResultTableModel::pendingEditsChanged, this, [this](bool) {
        clearReport();
        ++editPolicyGeneration_;
        if (!editabilityPlanning_) {
            updateActions();
            return;
        }
        if (editabilityReplanQueued_)
            return;
        editabilityReplanQueued_ = true;
        QTimer::singleShot(0, this, [this] {
            editabilityReplanQueued_ = false;
            if (editabilityPlanning_)
                configureEditability();
        });
    });
    connect(adapter_, &EngineAdapter::eventReady, this, &QueryWorkspace::handleEvent);
    connect(adapter_, &EngineAdapter::eventReady, this, &QueryWorkspace::handleRowJsonEvent);
    connect(adapter_, &EngineAdapter::eventReady, this, &QueryWorkspace::handleExplainEvent);
    connect(adapter_, &EngineAdapter::eventReady, this, &QueryWorkspace::handleDatabaseSwitchEvent);
    connect(adapter_, &EngineAdapter::eventReady, this, &QueryWorkspace::handleCopyEvent);
    connect(adapter_, &EngineAdapter::eventReady, this, &QueryWorkspace::handleValueSaveEvent);
    connect(adapter_, &EngineAdapter::valueChunkSubmissionFailed, this,
            [this](quint64 query, quint64 handle, quint64 offset, const QString& error) {
                if (rowJsonQuery_ == query && rowJsonLoadingColumn_ >= 0 &&
                    rowJsonLoadingHandle_ == handle && rowJsonLoadingOffset_ == offset)
                    failRowJson(error);
                if (pendingCopy_ && pendingCopy_->query == query &&
                    pendingCopy_->next < pendingCopy_->deferred.size()) {
                    const auto [row, column] = pendingCopy_->deferred[pendingCopy_->next];
                    const auto value = model_->deferredValue(model_->index(row, column));
                    if (value && value->handle == handle && pendingCopy_->offset == offset)
                        failCopy(error);
                }
            });
    connect(model_, &QAbstractItemModel::modelReset, this, [this] {
        ++selectionGeneration_;
        clearRowJson();
        pendingCopy_.reset();
    });
    connect(model_, &QAbstractItemModel::rowsInserted, this, [this] {
        ++selectionGeneration_;
        pendingCopy_.reset();
    });
    connect(model_, &QAbstractItemModel::rowsRemoved, this, [this] {
        ++selectionGeneration_;
        pendingCopy_.reset();
    });
    connect(model_, &QAbstractItemModel::layoutChanged, this, [this] { ++selectionGeneration_; });
    connect(model_, &QAbstractItemModel::dataChanged, this,
            [this](const QModelIndex& first, const QModelIndex& last) {
                if (rowJsonIndex_.isValid() &&
                    (rowJsonMode_ == JsonViewMode::Table ||
                     (first.row() <= rowJsonIndex_.row() && last.row() >= rowJsonIndex_.row() &&
                      (rowJsonMode_ != JsonViewMode::Cell ||
                       (first.column() <= rowJsonIndex_.column() &&
                        last.column() >= rowJsonIndex_.column())))))
                    clearRowJson();
            });
    connect(model_, &QAbstractItemModel::rowsInserted, this, [this] {
        if (rowJsonIndex_.isValid())
            clearRowJson();
    });
    connect(model_, &QAbstractItemModel::rowsRemoved, this, [this] {
        if (rowJsonIndex_.isValid())
            clearRowJson();
    });
    connect(adapter_, &EngineAdapter::commandFailed, this, &QueryWorkspace::handleCommandFailure);
    connect(widgets_.run, &QAction::triggered, this, [this] { execute(RunScope::Current); });
    if (widgets_.explain)
        connect(widgets_.explain, &QAction::triggered, this, &QueryWorkspace::explainStatement);
    connect(widgets_.runAll, &QAction::triggered, this, [this] { execute(RunScope::All); });
    connect(widgets_.cancel, &QAction::triggered, this, [this] {
        if (gridEdit_.edits == EditPhase::Planning)
            return;
        if (query_ && viewBusy_) {
            if (adapter_->cancelResultView(*query_)) {
                setExecutionState(QueryState::Cancelling, tr("Cancelling result view…"));
                updateActions();
            }
            return;
        }
        statementQueue_.clear();
        if (query_ && queryAvailable()) {
            if (!adapter_->cancelQuery(*query_))
                return;
            cancellationPending_ = true;
            dropPageBuild();
            setExecutionState(QueryState::Cancelling);
            updateActions();
            widgets_.cancel->setEnabled(false);
        }
    });
    connect(widgets_.newConnection, &QAction::triggered, this, [this] { showProfiles(); });
    connect(widgets_.nextPage, &QPushButton::clicked, this, [this] { loadResultPage(true); });
    if (widgets_.previousPage)
        connect(widgets_.previousPage, &QPushButton::clicked, this,
                [this] { loadResultPage(false); });
    auto* copy = new QShortcut(QKeySequence::Copy, widgets_.grid);
    copy->setContext(Qt::WidgetWithChildrenShortcut);
    connect(copy, &QShortcut::activated, this, [this] { copyResult(0); });
    widgets_.grid->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(
        widgets_.grid, &QTableView::customContextMenuRequested, this, [this](const QPoint& point) {
            QMenu menu(widgets_.grid);
            menu.setToolTipsVisible(true);
            const bool current = widgets_.grid->model() == model_ &&
                                 widgets_.grid->selectionModel() &&
                                 widgets_.grid->selectionModel()->model() == model_;
            const bool selected = current && widgets_.grid->selectionModel()->hasSelection();
            const QPersistentModelIndex clicked = widgets_.grid->indexAt(point);
            menuTarget_ = current ? clicked : QPersistentModelIndex();
            updateGridActions();
            menu.addAction(gridAction(GridCommand::EditCell));
            menu.addSeparator();
            appendQuickFilterActions(menu, clicked);
            appendJsonViewActions(menu, clicked, current);
            menu.addSeparator();
            const QStringList names = {"copySelectedCells", "copySelectedRows", "copyCurrentPage"};
            const QStringList labels = {tr("Copy selected cells"), tr("Copy selected rows"),
                                        tr("Copy current page")};
            for (int scope = 0; scope < 3; ++scope) {
                auto* action = menu.addAction(labels[scope]);
                action->setObjectName(names[scope]);
                action->setEnabled(scope == 2 ? current && model_->rowCount() > 0 &&
                                                    model_->columnCount() > 0
                                              : selected);
                connect(action, &QAction::triggered, this, [this, scope] { copyResult(scope); });
            }
            auto* copyAs = menu.addMenu(tr("Copy selected rows as"));
            copyAs->setObjectName("copyRowsAs");
            copyAs->setEnabled(selected);
            for (const auto& format : EngineAdapter::copyFormats()) {
                auto* action = copyAs->addAction(format.label);
                action->setObjectName(QStringLiteral("copyRowsAs_") + format.code);
                connect(action, &QAction::triggered, this,
                        [this, code = format.code] { copyResult(1, code); });
            }
            if (widgets_.addRow) {
                menu.addSeparator();
                menu.addAction(gridAction(GridCommand::PasteCells));
                appendSetValueActions(menu, clicked, current);
                for (auto command :
                     {GridCommand::DuplicateRow, GridCommand::AddRow, GridCommand::DeleteRows,
                      GridCommand::RestoreRows, GridCommand::SetNull, GridCommand::Undo,
                      GridCommand::Redo, GridCommand::ApplyEdits, GridCommand::DiscardEdits})
                    menu.addAction(gridAction(command));
            }
            menu.addSeparator();
            menu.addAction(widgets_.cancel);
            const QPointer<QueryWorkspace> self(this);
            design::execContextMenu(menu, widgets_.grid->viewport()->mapToGlobal(point));
            if (!self)
                return;
            menuTarget_.reset();
            updateGridActions();
        });
    updateActions();
}
QueryWorkspace::~QueryWorkspace() {
    disconnect(model_, nullptr, this, nullptr);
    clearCellEditor();
    delete cellEditSheet_.data();
    clearResult();
    if (widgets_.objectReadOnly && adapter_ && query_)
        adapter_->releaseQuery(*query_);
    delete detail_;
    delete export_;
    delete profiles_;
}
void QueryWorkspace::loadResultPage(bool next) {
    if (!query_ || fetching_ || !queryAvailable() || exporting_ ||
        !(next ? hasMore_ : currentPage_.value_or(0) > 0))
        return;
    resolvePendingEdits([this, next, query = query_](bool resolved) {
        if (!resolved || query_ != query)
            return;
        fetching_ = true;
        busy_ = true;
        setExecutionState(QueryState::Running, tr("Loading result page…"));
        updateActions();
        const auto page = currentPage_.value_or(0);
        fetchPage(next ? page + 1 : page - 1);
    });
}
void QueryWorkspace::resolvePendingEdits(EditsResolved done) {
    if (gridEditBusy())
        return done(false);
    if (!model_->hasPendingEdits())
        return done(true);
    ConfirmationDialog box(QMessageBox::Warning, tr("Pending grid changes"),
                           tr("Apply or discard the staged grid changes before continuing."),
                           QMessageBox::Cancel, widgets_.dialogParent);
    auto* discard =
        box.addActionButton(tr("Discard changes"), ConfirmationDialog::Consequence::Destructive);
    auto* apply = box.addActionButton(tr("Apply changes…"), ConfirmationDialog::Consequence::Safe);
    box.setDefaultButton(QMessageBox::Cancel);
    const QPointer<QueryWorkspace> self(this);
    box.exec();
    if (!self)
        return;
    if (box.clickedButton() == discard) {
        discardGridEdits();
        return done(true);
    }
    if (box.clickedButton() == apply && widgets_.applyEdits)
        return applyStagedEdits(std::move(done));
    done(false);
}
void QueryWorkspace::continueWithoutEdits(std::function<void()> action) {
    resolvePendingEdits([action = std::move(action)](bool resolved) {
        if (resolved)
            action();
    });
}
bool QueryWorkspace::connectionAvailable(quint64 connection) const {
    return connectionCanDisconnect(connection);
}
bool QueryWorkspace::connectionCanDisconnect(quint64 connection) const {
    return !disconnecting_.contains(connection) && liveConnectionLabel(connection).has_value();
}
std::optional<QString> QueryWorkspace::liveConnectionLabel(quint64 connection) const {
    for (const auto& live : liveConnections_)
        if (live.id == connection)
            return live.label;
    return std::nullopt;
}
std::optional<QueryWorkspace::LiveConnection>
QueryWorkspace::liveConnectionForProfile(const QString& profileId) const {
    if (profileId.isEmpty())
        return std::nullopt;
    for (const auto& live : liveConnections_)
        if (connectionProfiles_.value(live.id) == profileId)
            return live;
    return std::nullopt;
}
bool QueryWorkspace::changeDocumentConnection(SqlEditor* editor, quint64 connection) {
    const auto label = liveConnectionLabel(connection);
    if (!editor || !label)
        return false;
    if (workInFlight()) {
        reportBlocked(tr("Finish or cancel the active query before changing its connection."));
        return false;
    }
    editor->setConnectionTarget(connection, *label);
    editor->setProfileId(connectionProfiles_.value(connection));
    if (editor == widgets_.currentEditor())
        documentChanged();
    return true;
}
bool QueryWorkspace::queryAvailable() const {
    return queryConnection_ && connectionAvailable(*queryConnection_);
}
bool QueryWorkspace::workInFlight() const {
    return quickFilterPreparing_ || externalWorkActive() || executionModeToken_ != 0 || viewBusy_ ||
           !databaseSwitches_.isEmpty() || gridEditBusy() ||
           ((cancellationPending_ || busy_ || fetching_ || exporting_) &&
            !(queryConnection_ && disconnecting_.contains(*queryConnection_)));
}
void QueryWorkspace::setExternalWork(bool busy) {
    if (externalWork_ == busy)
        return;
    externalWork_ = busy;
    updateActions();
}
void QueryWorkspace::setExternalWork(QObject* source, bool busy) {
    if (!source || externalWorkSources_.contains(source) == busy)
        return;
    if (busy) {
        externalWorkSources_.insert(
            source, connect(source, &QObject::destroyed, this, [this, source] {
                if (externalWorkSources_.remove(source))
                    QTimer::singleShot(0, this, &QueryWorkspace::updateActions);
            }));
    } else {
        disconnect(externalWorkSources_.take(source));
    }
    updateActions();
}
bool QueryWorkspace::editTransactionActive() const {
    return queryConnection_ &&
           (pendingTransactions_.contains(*queryConnection_) ||
            (widgets_.transactionActive && widgets_.transactionActive(*queryConnection_)));
}
const TransactionGuard& QueryWorkspace::editTransactionGuard() const {
    return EngineAdapter::transactionGuard(editTransactionActive());
}
void QueryWorkspace::observeEditTransaction() {
    const bool active = editTransactionActive();
    const auto next = EngineAdapter::gridEditTransition(gridEdit_, active ? GridEditEvent::Begin
                                                                          : GridEditEvent::Commit);
    if (!next.allowed)
        return;
    gridEdit_ = next.state;
    if (active)
        return;
    const auto ended = EngineAdapter::gridEditTransition(gridEdit_, GridEditEvent::Ended);
    if (ended.allowed)
        gridEdit_ = ended.state;
}
void QueryWorkspace::discardGridEdits() {
    model_->discardEdits();
    if (EngineAdapter::gridEditTransition(gridEdit_, GridEditEvent::Discard).allowed)
        stepGridEdit(GridEditEvent::Discard);
}
void QueryWorkspace::disconnectConnection(quint64 connection) {
    if (gridEdit_.edits == EditPhase::Planning || !connectionCanDisconnect(connection) ||
        confirmingDisconnects_.contains(connection))
        return;
    const auto label = liveConnectionLabel(connection).value_or(QString{});
    const bool transaction = pendingTransactions_.contains(connection);
    const bool active = queryConnection_ == connection &&
                        (busy_ || fetching_ || viewBusy_ || exporting_ || !executionFinished_);
    QString notice =
        tr("Disconnect %1? Any uncommitted transaction will be rolled back.").arg(label);
    if (active)
        notice += tr(" Active query, fetch, or export work will be cancelled.");
    ConfirmationDialog box(QMessageBox::Warning, tr("Disconnect from the database"), notice,
                           QMessageBox::Cancel, widgets_.dialogParent);
    box.setTextFormat(Qt::PlainText);
    auto* accept =
        box.addActionButton(transaction ? tr("Roll back and disconnect") : tr("Disconnect"),
                            ConfirmationDialog::Consequence::Destructive);
    confirmingDisconnects_.insert(connection);
    const QPointer<QueryWorkspace> self(this);
    box.exec();
    if (!self)
        return;
    confirmingDisconnects_.remove(connection);
    if (box.clickedButton() != accept || !connectionCanDisconnect(connection))
        return;
    disconnecting_.insert(connection);
    updateActions();
    emit documentTargetChanged();
    if (!adapter_->disconnectConnection(connection)) {
        disconnecting_.remove(connection);
        updateActions();
        emit documentTargetChanged();
        return;
    }
    if (queryConnection_ == connection) {
        if (export_)
            export_->clearQuery();
        if (detail_)
            detail_->clearValue();
    }
    updateActions();
}
void QueryWorkspace::showProfiles(const QString& profileId) {
    if (stopping_ || workInFlight()) {
        reportBlocked(tr("Finish or cancel active database work before managing connections."));
        return;
    }
    const bool existingDialog = profiles_ != nullptr;
    if (!profiles_) {
        profiles_ = new ProfileDialog(adapter_, widgets_.dialogParent);
        connect(profiles_, &ProfileDialog::openQueryRequested, this,
                &QueryWorkspace::openQueryRequested);
        connect(profiles_, &ProfileDialog::connectionSubmitted, this,
                [this](const SavedProfile& profile, quint64 id, bool savedProfile) {
                    pendingConnections_.insert(id, profile.name);
                    connectionAttemptEditors_.insert(id, widgets_.currentEditor());
                    connectionAttemptStatus_.insert(
                        id, widgets_.currentEditor()
                                ? widgets_.currentEditor()->property("resultStatus").toMap()
                                : QVariantMap{});
                    setDocumentStatus(widgets_.currentEditor(), QueryState::Connecting, {},
                                      profile.name);
                    rememberProfile(id, profile);
                    if (!savedProfile) {
                        connectionProfiles_.remove(id);
                        connectionSources_.remove(id);
                    }
                });
    }
    if (!profileId.isEmpty())
        profiles_->manageProfile(profileId, "edit");
    else if (existingDialog)
        profiles_->newProfile();
    profiles_->show();
    profiles_->raise();
}
void QueryWorkspace::manageSavedProfile(const QString& profileId, const QString& action) {
    if (stopping_ || workInFlight()) {
        reportBlocked(tr("Finish or cancel active database work before managing connections."));
        return;
    }
    showProfiles(profileId);
    if (profiles_)
        profiles_->manageProfile(profileId, action);
}
void QueryWorkspace::trackQueryPreferencesSave(quint64 token) {
    querySettings_->trackSave(token);
}
void QueryWorkspace::applyQueryPreferences(const QueryPreferences& preferences) {
    querySettings_->applyConfirmed(preferences);
}
QueryPreferences QueryWorkspace::queryPreferences() const {
    return querySettings_->preferences();
}
void QueryWorkspace::openObjectData(quint64 connection, const QString& object, const QString& label,
                                    const QueryPreferences& preferences, bool preserveView,
                                    const QString& initialFilter, const ObjectDataTime& time,
                                    const std::function<void(bool)>& done) {
    const auto finish = [done](bool opened) {
        if (done)
            done(opened);
    };
    if (!widgets_.objectReadOnly || !adapter_ || workInFlight() || stopping_)
        return finish(false);
    resolvePendingEdits([=, this](bool resolved) {
        if (resolved)
            readObjectData(connection, object, label, preferences, preserveView, initialFilter,
                           time);
        finish(resolved);
    });
}
void QueryWorkspace::readObjectData(quint64 connection, const QString& object, const QString& label,
                                    const QueryPreferences& preferences, bool preserveView,
                                    const QString& initialFilter, const ObjectDataTime& time) {
    preserveViewOnRefresh_ = preserveView;
    viewRefreshQuery_.reset();
    if (!preserveView)
        clearViewState();
    if (query_)
        adapter_->releaseQuery(*query_);
    clearResult();
    initialFilter_ = initialFilter;
    initialFilterPending_ = !initialFilter.isEmpty();
    referenceFilterPending_ = initialFilterPending_;
    referenceFilterFailed_ = false;
    if (filterBar_ && initialFilterPending_)
        filterBar_->setExpression(initialFilter_);
    currentPage_.reset();
    hasMore_ = false;
    fetching_ = false;
    invalidatePending_ = false;
    cancellationPending_ = false;
    queryConnection_ = connection;
    if (!liveConnectionLabel(connection))
        liveConnections_.append({connection, label});
    resultOrigin_ = label;
    objectId_ = object;
    objectTime_ = time;
    editQualifiedName_.clear();
    editReason_ = tr("Checking edit eligibility…");
    editColumnNames_.clear();
    editKey_.clear();
    editGenerated_.clear();
    editDuplicable_.clear();
    widgets_.messages->clear();
    message(tr("Object data: %1").arg(label));
    commandError_.clear();
    query_ = submitOwned(
        [&] { return adapter_->openObjectData(connection, object, preferences, time); });
    if (preserveView && query_)
        viewRefreshQuery_ = query_;
    else if (preserveView && !query_) {
        preserveViewOnRefresh_ = false;
        clearViewState();
    }
    if (!query_)
        message(tr("Could not read the object: %1").arg(commandError_));
    if (query_) {
        editTargetToken_ = nextEditRequestToken();
        adapter_->inspectEditTarget(connection, object, editTargetToken_, time);
    }
    busy_ = query_.has_value();
    executionFinished_ = !busy_;
    applyExecutionEvent(busy_ ? QueryEvent::Submit : QueryEvent::Fail,
                        busy_ ? tr("Loading object data…") : QString{});
    updateActions();
}
void QueryWorkspace::invalidateResult(bool connectionLost) {
    continueWithoutEdits([this, connectionLost] { dropResult(connectionLost); });
}
void QueryWorkspace::dropResult(bool connectionLost) {
    connectionLost = connectionLost || invalidateConnectionLost_;
    if (workInFlight()) {
        invalidatePending_ = true;
        invalidateConnectionLost_ = connectionLost;
        if (exporting_ && export_)
            export_->clearQuery();
        if (adapter_ && query_ && viewBusy_)
            adapter_->cancelResultView(*query_);
        else if (adapter_ && query_ && (busy_ || fetching_))
            cancellationPending_ = adapter_->cancelQuery(*query_);
        if (cancellationPending_)
            dropPageBuild();
        if (EngineAdapter::queryTransition(documentState(resultEditor_), QueryEvent::Cancel)
                .allowed)
            applyExecutionEvent(QueryEvent::Cancel);
        updateActions();
        return;
    }
    invalidateConnectionLost_ = false;
    invalidatePending_ = false;
    cancellationPending_ = false;
    clearResult();
    releaseStatementResults(false);
    if (adapter_ && query_)
        adapter_->releaseQuery(*query_);
    query_.reset();
    queryConnection_.reset();
    currentPage_.reset();
    hasMore_ = false;
    resultOrigin_.clear();
    clearViewState();
    if (connectionLost)
        applyExecutionEvent(QueryEvent::Disconnect,
                            QString(EngineAdapter::panelPresentation(PanelKind::ObjectDetails,
                                                                     PanelState::Disconnected)
                                        .message)
                                .replace(QLatin1Char('\n'), QLatin1Char(' ')));
    else
        applyExecutionEvent(QueryEvent::Reset, tr("Open Data to read an object."));
    updateActions();
}
std::optional<quint64> QueryWorkspace::connectSqlite(const QString& path) {
    const auto id = adapter_->connectSqlite(path);
    if (id) {
        pendingConnections_.insert(*id, path);
        connectionAttemptEditors_.insert(*id, widgets_.currentEditor());
        connectionAttemptStatus_.insert(
            *id, widgets_.currentEditor()
                     ? widgets_.currentEditor()->property("resultStatus").toMap()
                     : QVariantMap{});
        setDocumentStatus(widgets_.currentEditor(), QueryState::Connecting, {}, path);
        connectionDrivers_.insert(*id, QStringLiteral("sqlite"));
        SavedProfile source;
        source.name = path;
        source.driver = QStringLiteral("sqlite");
        source.path = path;
        connectionSources_.insert(*id, source);
        unreportedConnections_.insert(*id);
    }
    return id;
}
std::optional<quint64> QueryWorkspace::connectSavedProfile(const SavedProfile& profile) {
    if (stopping_ || workInFlight())
        return std::nullopt;
    const auto id = adapter_->connectProfile(profile);
    if (id) {
        pendingConnections_.insert(*id, profile.name);
        connectionAttemptEditors_.insert(*id, widgets_.currentEditor());
        connectionAttemptStatus_.insert(
            *id, widgets_.currentEditor()
                     ? widgets_.currentEditor()->property("resultStatus").toMap()
                     : QVariantMap{});
        setDocumentStatus(widgets_.currentEditor(), QueryState::Connecting, {}, profile.name);
        rememberProfile(*id, profile);
    }
    return id;
}
void QueryWorkspace::documentChanged() {
    auto* editor = widgets_.currentEditor();
    if (!widgets_.objectReadOnly && !workInFlight()) {
        const auto saved = editor ? editor->property("resultStatus").toMap() : QVariantMap{};
        const auto source = saved.value("source").toString();
        widgets_.messages->setPlainText(saved.value("messages").toString());
        presentExecutionState(documentState(editor), saved.value("detail").toString(),
                              {saved.value("duration").toString(), saved.value("page").toString(),
                               saved.value("rows").toString(), saved.value("memory").toString()},
                              source.isEmpty() ? documentTarget(editor) : source);
    }
    updateActions();
    emit documentTargetChanged();
}
QString QueryWorkspace::documentTarget(const SqlEditor* editor) const {
    const auto target = editor ? editor->connectionTarget() : std::nullopt;
    if (const auto live = target ? liveConnectionLabel(*target) : std::nullopt)
        return *live;
    if (editor && !editor->targetLabel().isEmpty())
        return tr("Disconnected · %1").arg(editor->targetLabel());
    if (editor && !editor->property("profileId").toString().isEmpty())
        return tr("Disconnected · %1").arg(editor->property("profileId").toString());
    if (documentState(editor) == QueryState::Disconnected)
        return {};
    return tr("Disconnected. Choose a SQL target.");
}
std::optional<quint64> QueryWorkspace::selectedConnection() const {
    if (widgets_.objectReadOnly)
        return queryConnection_;
    const auto* editor = widgets_.currentEditor();
    return editor ? editor->connectionTarget() : std::nullopt;
}
QString QueryWorkspace::readOnlyReason() const {
    return editReason_.isEmpty() ? EngineAdapter::gridEditNote(GridEditNote::ReadOnly)
                                 : editReason_;
}

void QueryWorkspace::updateActions() {
    observeEditTransaction();
    syncRowLimit();
    syncConnectionTag();
    if (invalidatePending_ && !workInFlight()) {
        invalidateResult();
        return;
    }
    const auto selected = selectedConnection();
    const bool connected = selected && connectionAvailable(*selected);
    const bool inFlight = workInFlight();
    const auto* editor = widgets_.currentEditor();
    const bool perDocumentResults =
        !widgets_.objectReadOnly &&
        qobject_cast<design::StatusLine*>(widgets_.summary->parentWidget());
    const bool standalonePage =
        !query_ && !resultEditor_ && resultOrigin_.isEmpty() && model_->columnCount() > 0;
    const bool displayedResult =
        !perDocumentResults || standalonePage ||
        (resultEditor_ && resultEditor_ == editor &&
         editor->property("resultStatus").toMap().value("source").toString() == resultOrigin_);
    widgets_.grid->setVisible(displayedResult);
    widgets_.run->setEnabled(connected && !inFlight && querySettings_->isReady());
    widgets_.runAll->setEnabled(widgets_.run->isEnabled());
    if (widgets_.explain)
        widgets_.explain->setEnabled(widgets_.run->isEnabled());
    if (widgets_.statementResults) {
        widgets_.statementResults->setVisible(displayedResult && statementResults_.size() > 1);
        widgets_.statementResults->setEnabled(!inFlight);
    }
    const bool cancelling = executionState_ == QueryState::Cancelling;
    widgets_.cancel->setEnabled(!cancellationPending_ && query_.has_value() &&
                                (busy_ || fetching_ || viewBusy_ || executionModeToken_ != 0) &&
                                queryAvailable() && !cancelling);
    widgets_.cancel->setText(cancelling
                                 ? EngineAdapter::queryPresentation(QueryState::Cancelling).message
                                 : tr("Cancel query"));
    if (widgets_.exportResult)
        widgets_.exportResult->setEnabled(displayedResult && query_ && currentPage_ && !inFlight &&
                                          queryAvailable());
    widgets_.nextPage->setEnabled(displayedResult && query_.has_value() && hasMore_ && !inFlight &&
                                  queryAvailable());
    if (widgets_.previousPage)
        widgets_.previousPage->setEnabled(displayedResult && query_ && currentPage_ &&
                                          *currentPage_ > 0 && !inFlight && queryAvailable());
    updateResultHeader(displayedResult, inFlight);
    const bool idle = !inFlight && !editabilityPlanning_;
    if (widgets_.addRow)
        widgets_.addRow->setEnabled(model_->canInsert() && idle);
    gridAction(GridCommand::DeleteRows)
        ->setEnabled(displayedResult && (model_->canDelete() || model_->hasInsertedRows()) &&
                     model_->rowCount() && idle);
    gridAction(GridCommand::RestoreRows)
        ->setEnabled(displayedResult && idle && model_->hasDeletedRows());
    setNullAvailable_ = !inFlight && !editabilityPlanning_ && displayedResult;
    updateSetNullAction();
    if (widgets_.applyEdits)
        widgets_.applyEdits->setEnabled(model_->hasPendingEdits() && !inFlight &&
                                        !editabilityPlanning_ &&
                                        editTransactionGuard().applyEdits.isEmpty());
    if (widgets_.discardEdits)
        widgets_.discardEdits->setEnabled(model_->hasPendingEdits() && !inFlight &&
                                          !editabilityPlanning_);
    if (widgets_.undoEdit)
        widgets_.undoEdit->setEnabled(!inFlight && !editabilityPlanning_ &&
                                      !model_->undoLabel().isEmpty());
    if (widgets_.redoEdit)
        widgets_.redoEdit->setEnabled(!inFlight && !editabilityPlanning_ &&
                                      !model_->redoLabel().isEmpty());
    emit activityChanged(inFlight);
    if (!displayedResult) {
        for (auto* button : {widgets_.addRow, widgets_.undoEdit, widgets_.redoEdit,
                             widgets_.applyEdits, widgets_.discardEdits})
            if (button)
                button->setEnabled(false);
    }
    updatePendingChanges(displayedResult);
    updateGridActions();
    updateShortcutToolTips();
}
void QueryWorkspace::updateResultHeader(bool displayedResult, bool inFlight) {
    const bool columns = model_->columnCount() > 0;
    const auto show = [displayedResult, inFlight](QWidget* control, bool wanted) {
        if (control)
            control->setVisible(displayedResult && (wanted || (inFlight && !control->isHidden())));
    };
    const bool editable = model_->canInsert() || model_->canDelete() ||
                          model_->hasEditableColumn() || model_->hasPendingEdits();
    show(widgets_.addRow, query_ && columns && editable);
    if (widgets_.editReason) {
        const auto reason = readOnlyReason();
        widgets_.editReason->setToolTip(reason);
        widgets_.editReason->setAccessibleDescription(reason);
        widgets_.editReason->setVisible(displayedResult && query_ && columns &&
                                        !model_->canInsert());
    }
    if (!widgets_.header)
        return;
    show(filterBar_, filterBar_->inUse());
    show(widgets_.exportResult, query_ && columns);
    widgets_.header->setVisible(columns || !widgets_.messages->document()->isEmpty() ||
                                filterBar_->inUse());
}
void QueryWorkspace::updatePendingChanges(bool displayedResult) {
    auto* bar = widgets_.pendingChanges;
    if (!bar)
        return;
    const bool pending =
        displayedResult && (model_->hasPendingEdits() || !model_->undoLabel().isEmpty() ||
                            !model_->redoLabel().isEmpty());
    if (pending) {
        const auto changes = model_->pendingChanges();
        bar->setSummary(
            EngineAdapter::pendingChangesText(changes.edited, changes.added, changes.deleted));
    }
    bar->setVisible(pending);
}
void QueryWorkspace::updateSetNullAction() {
    const auto* selection = widgets_.grid->selectionModel();
    gridAction(GridCommand::SetNull)
        ->setEnabled(widgets_.addRow && setNullAvailable_ && selection &&
                     model_->hasEditableCell(selection->selection()));
}
void QueryWorkspace::execute(RunScope scope) {
    if (widgets_.objectReadOnly)
        return;
    auto connection = selectedConnection();
    auto* editor = widgets_.currentEditor();
    if (!connection || !editor || !connectionAvailable(*connection) || workInFlight() ||
        !querySettings_->isReady())
        return;
    continueWithoutEdits(
        [this, scope, connection = *connection, editor = QPointer<SqlEditor>(editor)] {
            if (editor)
                runDocument(scope, connection, editor);
        });
}
void QueryWorkspace::runDocument(RunScope scope, quint64 connectionId, SqlEditor* editor) {
    const std::optional<quint64> connection = connectionId;
    if (EngineAdapter::driverWorkflow(driverForConnection(*connection)).sqlModeBeforeExecution &&
        !executionModeReady_ && !connectionSqlModes_.contains(*connection)) {
        if (executionModeToken_ != 0)
            return;
        executionModeToken_ = nextEditRequestToken();
        executionModeScope_ = scope;
        executionModeEditor_ = editor;
        executionModeSql_ = editor->text();
        executionModeCursor_ =
            static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS));
        executionModeStart_ =
            static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETSELECTIONSTART));
        executionModeEnd_ =
            static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETSELECTIONEND));
        executionModeConnection_ = connection;
        if (!adapter_->refreshSqlMode(*connection, executionModeToken_)) {
            executionModeToken_ = 0;
            executionModeConnection_.reset();
        }
        updateActions();
        return;
    }
    const auto sql = editor->text();
    const auto range = EngineAdapter::executionRange(
        sql, static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS)),
        static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETSELECTIONSTART)),
        static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETSELECTIONEND)), scope,
        driverForConnection(*connection), connectionSqlModes_.value(*connection));
    if (!range.valid) {
        reportBlocked(scope == RunScope::All ? tr("No executable statement in the document.")
                                             : tr("No executable statement at the cursor."));
        return;
    }
    const auto gate =
        EngineAdapter::executionGate(connectionTags_.value(*connection).safety, range);
    if (gate.decision == SqlGateDecision::Reject) {
        reportBlocked(gate.message);
        return;
    }
    if (gate.decision == SqlGateDecision::Confirm &&
        !ConfirmationDialog::confirm(widgets_.dialogParent, gate.title, gate.message, gate.accept,
                                     range.confirmation
                                         ? ConfirmationDialog::Consequence::Destructive
                                         : ConfirmationDialog::Consequence::Safe))
        return;
    if (!connectionAvailable(*connection) || workInFlight() || widgets_.currentEditor() != editor)
        return;
    const auto bytes = sql.toUtf8();
    const auto slice = [&bytes](quint64 start, quint64 end) {
        return QString::fromUtf8(
            bytes.mid(static_cast<qsizetype>(start), static_cast<qsizetype>(end - start)));
    };
    const auto plan =
        EngineAdapter::statementPlan(sql, range.start, range.end, driverForConnection(*connection),
                                     connectionSqlModes_.value(*connection));
    QList<QueuedStatement> statements;
    if (scope == RunScope::Current)
        statements.push_back({slice(range.start, range.end), plan.statements.isEmpty()
                                                                 ? tr("Result")
                                                                 : plan.statements.first().label});
    else if (!plan.valid) {
        reportFailure(tr("Could not read the statements"), plan.error, RecoveryHint::RefineOrRetry);
        return;
    } else
        for (const auto& statement : plan.statements)
            statements.push_back({slice(statement.start, statement.end), statement.label});
    if (resultEditor_ && resultEditor_ != editor &&
        EngineAdapter::queryPresentation(documentState(resultEditor_)).tone == Tone::Success) {
        const auto reset =
            EngineAdapter::queryTransition(documentState(resultEditor_), QueryEvent::Reset);
        resultEditor_->setProperty(
            "resultStatus",
            reset.allowed ? QVariant(QVariantMap{{"state", int(reset.state)}}) : QVariant{});
    }
    releaseStatementResults(true);
    if (query_ && queryAvailable() && !statementResultQuery(*query_))
        adapter_->releaseQuery(*query_);
    queryConnection_ = connection;
    auto title = editor->filePath().isEmpty() ? editor->property("documentTitle").toString()
                                              : QFileInfo(editor->filePath()).fileName();
    if (title.isEmpty())
        title = tr("Untitled query");
    resultEditor_ = editor;
    resultOrigin_ = tr("%1 · %2").arg(title, editor->targetLabel());
    widgets_.messages->clear();
    message(tr("SQL result: %1").arg(resultOrigin_));
    statementQueue_ = statements;
    statementEditor_ = editor;
    submitStatement();
}
}
