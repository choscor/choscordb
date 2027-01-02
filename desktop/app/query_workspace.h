#pragma once
#include "bridge/engine_adapter.h"
#include "bridge/query_parameters.h"
#include "bridge/run_all_state.h"
#include "design_system/toast_region/toast_region.h"
#include "models/result_table_model.h"
#include "models/shortcut_catalog.h"
#include "widgets/row_panel/row_panel.h"
#include <QElapsedTimer>
#include <QHash>
#include <QObject>
#include <QPersistentModelIndex>
#include <QPointer>
#include <QSet>
#include <QString>
#include <QVariantMap>
#include <array>
#include <functional>
#include <map>
#include <memory>
#include <optional>
class QAction;
class QPushButton;
class QFrame;
class QLabel;
class QPlainTextEdit;
class QMenu;
class QTableView;
class QTimer;
class QTabBar;
class QTreeWidget;
class QWidget;
namespace choscordb::design {
class Button;
class RightSheet;
class StatusLine;
}
class QDateTimeEdit;
namespace choscordb {
class SqlEditor;
class ValueDetailDialog;
class ExportDialog;
class ProfileDialog;
namespace design {
class PendingBar;
}
class QuerySettingsController;
class ResultFilterBar;
class RelatedRowsController;
class EngineAdapter;
class DeferredAssemblerJob;
struct BridgeEvent;
struct SavedProfile;
struct QueryPreferences;
class QueryWorkspace final : public QObject {
    Q_OBJECT
  public:
    struct Widgets {
        QAction* run;
        QAction* runAll;
        QAction* cancel;
        QAction* newConnection;
        QPushButton* nextPage;
        QLabel* summary;
        QPlainTextEdit* messages;
        QTableView* grid;
        std::function<SqlEditor*()> currentEditor;
        QWidget* dialogParent;
        QPushButton* previousPage = nullptr;
        QPushButton* exportResult = nullptr;
        QString storagePath = {};
        EngineAdapter* sharedAdapter = nullptr;
        QuerySettingsController* sharedSettings = nullptr;
        bool objectReadOnly = false;
        QPushButton* addRow = nullptr;
        QPushButton* applyEdits = nullptr;
        QPushButton* discardEdits = nullptr;
        std::function<bool(quint64)> transactionActive = {};
        QLabel* outcome = nullptr;
        QLabel* durationMetric = nullptr;
        QLabel* pageMetric = nullptr;
        QLabel* rowsMetric = nullptr;
        QLabel* editReason = nullptr;
        design::PendingBar* pendingChanges = nullptr;
        QMenu* rowLimit = nullptr;
        QMenu* safetyLevel = nullptr;
        QLabel* connectionTag = nullptr;
        QTabBar* statementResults = nullptr;
        QAction* stopOnFirstError = nullptr;
        QAction* explain = nullptr;
        QFrame* connectionToneLine = nullptr;
        QPushButton* undoEdit = nullptr;
        QPushButton* redoEdit = nullptr;
        ResultFilterBar* filter = nullptr;
        QString rowCommands = QStringLiteral("result");
        QWidget* header = nullptr;
        QPointer<RowPanel> rowPanel = nullptr;
        QPushButton* rowPanelToggle = nullptr;
    };
    struct LiveConnection {
        quint64 id = 0;
        QString label;
    };
    enum class GridCommand {
        AddRow,
        DuplicateRow,
        DeleteRows,
        RestoreRows,
        SetNull,
        EditCell,
        ApplyEdits,
        DiscardEdits,
        ChooseColumns,
        PasteCells,
        Undo,
        Redo,
        Copy,
        RowPanel
    };
    static constexpr std::size_t GridCommandCount = 14;
    static QList<ShortcutDescriptor> gridShortcuts();
    explicit QueryWorkspace(Widgets widgets, QObject* parent = nullptr);
    ~QueryWorkspace() override;
    EngineAdapter* adapter() const;
    QString profileIdForConnection(quint64 connection) const {
        return connectionProfiles_.value(connection);
    }
    QString sqlModeForConnection(quint64 connection) const {
        return connectionSqlModes_.value(connection);
    }
    QString driverForConnection(quint64 connection) const {
        return connectionDrivers_.value(connection);
    }
    void setDriverForConnection(quint64 connection, const QString& driver) {
        connectionDrivers_.insert(connection, driver);
    }
    void setProfileForConnection(quint64 connection, const QString& profileId) {
        connectionProfiles_.insert(connection, profileId);
    }
    bool confirmShutdown();
    void beginShutdown();
    void cancelShutdown();
    void shutdown();
    std::optional<quint64> connectSqlite(const QString& path);
    std::optional<quint64> connectSavedProfile(const SavedProfile& profile,
                                               const ProfileSecretDrafts& secrets = {},
                                               std::optional<quint64> passwordSave = {});
    std::optional<SavedProfile> connectionSource(quint64 connection) const;
    void nameConnectionDatabase(quint64 connection, const SavedProfile& profile);
    void leaveConnection(quint64 connection);
    [[nodiscard]] QString connectionAndDatabase(quint64 connection) const;
    [[nodiscard]] QString renamedLabel(quint64 connection, const QString& name) const;
    void refreshProfileTag(const SavedProfile& profile);
    bool switchDatabase(quint64 connection, const SavedProfile& profile);
    std::optional<quint64> selectedConnection() const;
    void runSqlFile(std::optional<quint64> connection);
    void stepResultPage(bool next);
    void exportResult();
    bool canStepPage(bool next) const;
    bool canExport() const;
    void copyTables(quint64 connection, const QList<TableExportObject>& tables);
    void backupDatabase(std::optional<quint64> connection, bool restore);
    void showProfiles(const QString& profileId = {});
    void manageSavedProfile(const QString& profileId, const QString& action);
    void disconnectConnection(quint64 connection);
    void documentChanged();
    bool selectedTargetAvailable() const {
        const auto selected = selectedConnection();
        return selected && connectionAvailable(*selected);
    }
    void trackQueryPreferencesSave(quint64 token);
    void applyQueryPreferences(const QueryPreferences& preferences);
    QueryPreferences queryPreferences() const;
    void setExternalWork(bool busy);
    void setExternalWork(QObject* source, bool busy);
    void openObjectData(quint64 connection, const QString& object, const QString& label,
                        const QueryPreferences& preferences, bool preserveView = false,
                        const QString& initialFilter = {}, const ObjectDataTime& time = {},
                        const std::function<void(bool opened)>& done = {});
    void invalidateResult(bool connectionLost = false);
    bool hasPendingEdits() const { return model_->hasPendingEdits(); }
    bool activeTransaction(quint64 connection) const {
        return pendingTransactions_.contains(connection);
    }
    const QList<LiveConnection>& liveConnections() const { return liveConnections_; }
    bool connectionAvailable(quint64 connection) const;
    std::optional<QString> liveConnectionLabel(quint64 connection) const;
    QString connectionToneCode(quint64 connection) const {
        return connectionTags_.value(connection).tone;
    }
    QString connectionTagLabel(quint64 connection) const {
        return connectionTags_.value(connection).label;
    }
    std::optional<LiveConnection> liveConnectionForProfile(const QString& profileId) const;
    bool changeDocumentConnection(SqlEditor* editor, quint64 connection);
    void refreshEditActions() { updateActions(); }
    using EditsResolved = std::function<void(bool resolved)>;
    void resolvePendingEdits(EditsResolved done);
    void resumeStagedEdits(quint64 connection);
    QuerySettingsController* querySettings() const { return querySettings_; }
    void abandonConnectionAttempt(quint64 connection);
    bool navigationAllowed() const { return !workInFlight() && !stopping_; }
    QueryState executionState() const { return executionState_; }
    void setGridShortcut(const QString& id, const QKeySequence& primary);
    QList<QKeySequence> gridShortcutKeys(GridCommand command) const;
    static QString gridCommandId(GridCommand command);
    void describeGridCommand(GridCommand command, QAction& action, bool available) const;
    bool gridCommandEnabled(GridCommand command) const;
    void runGridCommand(GridCommand command);
    void reviewEdits();
    QTableView* gridView() const { return widgets_.grid; }
    void focusFilter();
    void formatSql(bool minify, quint8 indent, bool uppercaseKeywords);
    void toggleSqlComment(bool block);
    void setColumnContext(const QString& context);
  signals:
    void connectionReady(quint64 connection);
    void databaseSwitched(quint64 connection);
    void objectsChanged(quint64 connection);
    void gridShortcutsChanged();
    void connectionNotice(const QString& notice);
    void documentTargetChanged();
    void openQueryRequested(quint64 connection);
    void copyDiscarded(const QString& profile);
    void activityChanged(bool busy);
    void gridEditPlanningChanged(bool planning);
    void executionStateChanged(QueryState state);
    void pendingEditsChanged(bool pending);
    void transactionStateChanged(quint64 connection, bool active);
    void foreignKeyRequested(quint64 connection, const QString& object, const QString& label,
                             const QString& filter);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    void readObjectData(quint64 connection, const QString& object, const QString& label,
                        const QueryPreferences& preferences, bool preserveView,
                        const QString& initialFilter, const ObjectDataTime& time);
    void dropResult(bool connectionLost);
    std::optional<QString> withParameterValues(const QString& sql, quint64 connection,
                                               const QString& accept);
    bool askForParameters(QString& sql, SqlSelection& range, quint64 connection);
    void runDocument(RunScope scope, quint64 connection, SqlEditor* editor);
    bool submitDatabaseSwitch(quint64 connection, const SavedProfile& profile);
    struct ExecutionMetrics {
        QString duration;
        QString page;
        QString rows;
        QString visibleSize;
        QString nextStep;
    };
    void execute(RunScope scope);
    struct StatementResult {
        quint64 query = 0;
        quint64 connection = 0;
        QString label, sql, outcome, error;
        std::vector<ResultColumn> columns;
        bool pinned = false;
    };
    void openStatementResult(const StatementResult& result);
    void setupStatementResults();
    void setupQuerySettings();
    bool passesGate(const SqlSelection& range, quint64 connection);
    void noteChangedObjects();
    QString applyRefusal() const;
    void settlePage(bool more);
    void dropRefreshedView();
    void setupStopOnFirstError();
    bool submitStatement(const RunAllStatement& statement);
    void reportStatement(RunAllState::Event event);
    RunAllStep nextRunStep(RunAllState::Event event);
    void followRun(RunAllStep step);
    bool readRemainingRows(const QString& progress);
    void reportMoreRows();
    void showResultFailure(const QString& reason);
    void failResult(const QString& reason);
    [[nodiscard]] bool canStop() const;
    void finishStatement(const QString& outcome, const QString& error);
    RunAllStep closeStatement(const QString& outcome, const QString& error);
    void continueResultSets(const QString& outcome);
    void recordStatementResult(const QString& outcome, const QString& error);
    QString resultSetLabel() const;
    void showStatementResult(int index);
    void releaseStatementResults(bool keepPinned);
    void dropStatementResults(quint64 connection);
    void replaceStatementQuery(quint64 previous, std::optional<quint64> next);
    void syncStatementTabs();
    bool statementResultQuery(quint64 query) const;
    void inspectResultEdit();
    [[nodiscard]] bool inspectsAfterResult() const;
    std::vector<StatementResult> statementResults_;
    RunAllState runAll_;
    QString statementMessage_;
    void startStatements(const QList<RunAllStatement>& statements);
    void reportStatementText(const QString& text);
    QString runningStatementLabel_;
    QString resultSetStatement_;
    int resultSet_ = 1;
    QPointer<SqlEditor> statementEditor_;
    RunScope executionModeScope_ = RunScope::Current;
    quint64 executionModeToken_ = 0;
    bool executionModeReady_ = false;
    QPointer<SqlEditor> executionModeEditor_;
    QString executionModeSql_;
    quint64 executionModeCursor_ = 0, executionModeStart_ = 0, executionModeEnd_ = 0;
    std::optional<quint64> executionModeConnection_;
    void applyStagedEdits(EditsResolved done = {});
    struct AppliedEdits {
        GridEditReview change, undo;
        quint64 connection = 0, revision = 0;
        bool undone = false;
    };
    void declineGridEdit();
    void confirmReviewedEdits(const std::shared_ptr<AppliedEdits>& edits,
                              const std::function<bool()>& current);
    void applyReviewedEdits(const std::shared_ptr<AppliedEdits>& edits);
    void undoAppliedEdits();
    [[nodiscard]] GridUndoRule undoRule(quint64 connection) const;
    [[nodiscard]] bool canUndoAppliedEdits() const;
    void finishGridEdit(bool applied);
    void continueWithoutEdits(std::function<void()> action);
    void loadResultPage(bool next);
    void setupGridCommands();
    void updateGridActions();
    void updateShortcutToolTips();
    void showAddedRow();
    void replayGridEdit(GridCommand command);
    QAction* gridAction(GridCommand command) const;
    QString gridBlockedReason(GridCommand command) const;
    std::optional<GridCommand> gridCommandForKey(QKeyCombination key) const;
    QTableView* cellView(const QObject* part) const;
    bool insideCellEditor(const QWidget* part) const;
    bool commitInlineEditor(QWidget* part);
    void setupCellView(QTableView& view);
    void showCellMenu(QTableView& view, const QPoint& point);
    void openCellDetail(const QModelIndex& index);
    QModelIndex modelIndex(const QTableView& view, const QModelIndex& index) const;
    void setupRowPanel();
    void showCellViews(bool shown);
    QTableView* rowPanelFields() const;
    void toggleRowPanel();
    void syncRowPanelAction();
    void syncRelatedRows();
    void showRelatedRows();
    void selectOnlyCurrentCell();
    void restorePanelRow();
    std::optional<ResultTableModel::RowIdentity> panelRow_;
    RelatedRowsController* related_ = nullptr;
    QTimer* relatedSync_ = nullptr;
    void duplicateRow(const QModelIndex& index);
    void discardStagedEdits();
    QModelIndex gridTarget() const;
    std::array<QAction*, GridCommandCount> gridActions_{};
    std::optional<QPersistentModelIndex> menuTarget_;
    void configureEditability();
    void requestCellMetadata();
    void activateForeignKey(const QModelIndex& index);
    void setupResultViewControls();
    void setupColumnChooser();
    void appendSetValueMenu(QMenu& menu, const QPersistentModelIndex& clicked, bool current);
    void appendSaveValueAction(QMenu& menu, const QPersistentModelIndex& clicked, bool current);
    void appendCopyMenu(QMenu& menu, bool current, bool selected);
    void setCellValue(const QPersistentModelIndex& index, const QString& kind);
    void pasteCells(const QModelIndex& target);
    void loadCellFile(const QPersistentModelIndex& index);
    void saveCellFile(const QPersistentModelIndex& index);
    void handleValueSaveEvent(const BridgeEvent& event);
    void populateColumnMenu(QMenu& menu);
    void showColumnChooser();
    void setColumnHidden(const QString& name, bool hide);
    void storeHiddenColumns(const QStringList& hidden);
    void applyHiddenColumns();
    QStringList resultColumnNames() const;
    QString columnContext_;
    QStringList hiddenColumns_;
    quint64 hiddenColumnsToken_ = 0;
    quint64 rowLimitToken_ = 0;
    bool quickFilterAvailable(const QPersistentModelIndex& clicked) const;
    void appendQuickFilterActions(QMenu& menu, const QPersistentModelIndex& clicked);
    void activateQuickFilter(const QPersistentModelIndex& clicked, quint64 query,
                             CellFilterOperator operation);
    bool quickFilterPreparing_ = false;
    void requestResultView(const QList<ResultFilterCondition>& filters,
                           const QList<ResultSortKey>& sorts);
    void submitResultView(const QList<ResultFilterCondition>& filters,
                          const QList<ResultSortKey>& sorts);
    void updateSortIndicator();
    void clearViewState();
    void followRunClock(QueryState state);
    QString elapsedText() const;
    void rememberPlace();
    void explainLockedCell(const QModelIndex& index);
    void restorePlace();
    void clearResult();
    enum class JsonViewMode { Cell, Row, Table };
    void openJsonView(JsonViewMode mode, int row = 0, int column = 0);
    void appendJsonViewActions(QMenu& menu, const QPersistentModelIndex& clicked, bool current);
    bool jsonResultCurrent() const;
    void setupCellEditor();
    bool cellEditEligible(const QPersistentModelIndex& index) const;
    void buildCellEditSheet();
    void openCellEditor(const QPersistentModelIndex& index);
    void clearCellEditor();
    void saveCellEditor();
    void cellEditError(const QString& error);
    void scheduleJsonViewEvaluation(bool afterDeferred);
    void requestRowJsonChunk();
    void failRowJson(const QString& error);
    void clearRowJson();
    void handleRowJsonEvent(const BridgeEvent& event);
    void explainStatement();
    void handleExplainEvent(const BridgeEvent& event);
    void createPlanSheet();
    bool movePlan(PlanEvent event, const QString& detail = {});
    void measurePlan();
    void showPlan(const BridgeEvent& event);
    void handleDatabaseSwitchEvent(const BridgeEvent& event);
    void setTransactionActive(quint64 connection, bool active);
    void applySqlEdit(SqlEditor* editor, const SqlTextEdit& edit);
    void copyResult(int scope, const QString& format = QStringLiteral("tsv"));
    std::optional<ResultTableModel::CopySnapshot>
    formattedCopySnapshot(const QItemSelection& selection, int scope, const QString& format,
                          const ResultTableModel::ResolvedCells& resolved = {}) const;
    void renderCopy(ResultTableModel::CopySnapshot snapshot, const QPersistentModelIndex& anchor,
                    quint64 query, quint64 selectionGeneration, int scope, quint64 generation);
    void requestCopyChunk();
    void handleCopyEvent(const BridgeEvent& event);
    void failCopy(const QString& error);
    void settleGridEdit(const BridgeEvent& e, bool applied);
    void reportAppliedEdits(const BridgeEvent& e);
    void handleEvent(const BridgeEvent& event);
    void takeCellMetadata(const BridgeEvent& event, bool loaded);
    void showPage(const BridgeEvent& page, ResultTableModel::PreparedPage prepared);
    void dropPageBuild();
    bool connectionCanDisconnect(quint64 connection) const;
    void updateActions();
    [[nodiscard]] QString gridActionName(GridCommand command) const;
    void updateSelectionActions();
    void updateResultHeader(bool displayedResult, bool inFlight);
    void updatePendingChanges(bool displayedResult);
    bool queryAvailable() const;
    bool workInFlight() const;
    const TransactionGuard& editTransactionGuard() const;
    bool editTransactionActive() const;
    void observeEditTransaction();
    void discardGridEdits();
    void message(const QString& text);
    void reportFailure(const QString& failure, const QString& detail, RecoveryHint hint);
    void reportBlocked(const QString& reason);
    void reportDone(const QString& title, const QString& detail, const ToastAction& action = {});
    void clearReport();
    void showQueryFailure(const BridgeEvent& event, const QString& failure);
    void showRefreshFailure(const QString& reason);
    void reportValueSaved(qint64 bytes, const QString& path, const QString& error);
    void handleCommandFailure(const QString& error);
    void handleConnectionFailure(const BridgeEvent& event);
    void forgetConnection(quint64 connection);
    void showConnectionAttempt(quint64 connection, const QString& profileId, const QString& source);
    [[nodiscard]] QString pendingEditsQuestion() const;
    QString endConnectionAttempt(quint64 connection);
    void fetchPage(quint64 page);
    void presentLoadedResult(const QString& detail, bool hasResultPage, quint64 rows);
    void keepPreviousResult(const QString& failure);
    void failReferenceFilter(const QString& failure);
    template <typename Submit> auto submitOwned(Submit submit) {
        adapter_->setCommandOwner(this);
        auto accepted = submit();
        adapter_->setCommandOwner(nullptr);
        return accepted;
    }
    QString notice_;
    QSet<quint64> unreportedConnections_;
    void setExecutionState(QueryState state, const QString& detail = {},
                           const ExecutionMetrics& metrics = {});
    void applyExecutionEvent(QueryEvent event, const QString& detail = {});
    bool stepGridEdit(GridEditEvent event, const QString& detail = {});
    bool gridEditBusy() const;
    void setDocumentStatus(SqlEditor* editor, QueryState state, const QString& detail,
                           const QString& source);
    void presentExecutionState(QueryState state, const QString& detail,
                               const ExecutionMetrics& metrics, const QString& source);
    QueryState documentState(const SqlEditor* editor) const;
    QString documentTarget(const SqlEditor* editor) const;
    Widgets widgets_;
    QPointer<EngineAdapter> adapter_;
    QuerySettingsController* querySettings_ = nullptr;
    ResultFilterBar* filterBar_ = nullptr;
    ResultTableModel* model_;
    ValueDetailDialog* detail_ = nullptr;
    QPointer<design::RightSheet> rowJsonSheet_;
    QPointer<design::RightSheet> planSheet_;
    QTreeWidget* planTree_ = nullptr;
    design::StatusLine* planStatus_ = nullptr;
    QPushButton* planMeasure_ = nullptr;
    QPushButton* planStop_ = nullptr;
    PlanPhase planPhase_ = PlanPhase::Closed;
    PlanMeasure planRequest_;
    quint64 explainToken_ = 0;
    quint64 explainConnection_ = 0;
    QPointer<QPlainTextEdit> rowJsonText_;
    QPointer<QPushButton> rowJsonCopy_;
    QPointer<design::StatusLine> rowJsonStatus_;
    QPersistentModelIndex rowJsonIndex_;
    quint64 rowJsonGeneration_ = 0;
    bool rowJsonRendering_ = false;
    bool jsonResultInvalidated_ = false;
    QPointer<design::RightSheet> cellEditSheet_;
    QPointer<QPlainTextEdit> cellEditText_;
    QPointer<QDateTimeEdit> cellEditPicker_;
    QString cellEditTemporal_;
    QPointer<QPushButton> cellEditSave_;
    QPointer<design::StatusLine> cellEditStatus_;
    QPersistentModelIndex cellEditIndex_;
    std::vector<int> cellEditRows_;
    quint64 cellResultGeneration_ = 0, cellDraftGeneration_ = 0;
    quint64 cellOpenResultGeneration_ = 0, cellOpenTargetToken_ = 0;
    std::optional<quint64> cellOpenQuery_, cellOpenConnection_;
    bool cellDraftEdited_ = false, cellEditStaging_ = false, cellEditParsing_ = false;
    JsonViewMode rowJsonMode_ = JsonViewMode::Row;
    std::optional<quint64> rowJsonQuery_;
    std::map<std::pair<int, int>, Cell> rowJsonResolved_;
    std::shared_ptr<DeferredAssemblerJob> rowJsonAssembler_;
    bool rowJsonAssemblyPending_ = false;
    int rowJsonLoadingColumn_ = -1;
    int rowJsonLoadingRow_ = -1;
    int rowJsonScanRow_ = -1;
    int rowJsonScanColumn_ = -1;
    quint64 rowJsonLoadingHandle_ = 0;
    quint64 rowJsonLoadingOffset_ = 0;
    quint64 rowJsonResolvedBytes_ = 0;
    struct PendingCopy {
        int scope = 0;
        QString format;
        QItemSelection selection;
        quint64 selectionGeneration = 0;
        QPersistentModelIndex anchor;
        quint64 query = 0;
        ResultTableModel::ResolvedCells resolved;
        std::vector<std::pair<int, int>> deferred;
        std::size_t next = 0;
        std::shared_ptr<DeferredAssemblerJob> assembler;
        bool assembling = false;
        quint64 offset = 0;
        quint64 resolvedBytes = 0;
    };
    std::optional<PendingCopy> pendingCopy_;
    quint64 copyGeneration_ = 0;
    quint64 selectionGeneration_ = 0;
    bool setNullAvailable_ = false;
    bool editabilityReplanQueued_ = false;
    ExportDialog* export_ = nullptr;
    ProfileDialog* profiles_ = nullptr;
    QPointer<SqlEditor> resultEditor_;
    QString resultOrigin_;
    QString commandError_;
    QHash<quint64, QPointer<SqlEditor>> connectionAttemptEditors_;
    QHash<quint64, QVariantMap> connectionAttemptStatus_;
    QString completedAffectedRows_;
    std::optional<quint64> completedDurationMs_;
    QElapsedTimer runClock_;
    QTimer* runTick_ = nullptr;
    struct ResultPlace {
        quint64 page = 0;
        int row = -1, column = -1, vertical = 0, horizontal = 0;
    };
    std::optional<ResultPlace> returnTo_;
    QString objectId_;
    ObjectDataTime objectTime_;
    std::optional<quint64> changedObjects_;
    QString executedSql_, editParameterStyle_;
    QString editQualifiedName_, editReason_;
    QString readOnlyReason() const;
    std::vector<QString> editColumnNames_;
    std::vector<bool> editKey_, editGenerated_, editDuplicable_;
    quint64 editTargetToken_ = 0, editApplyToken_ = 0;
    quint64 editPolicyGeneration_ = 0, editabilityJobToken_ = 0;
    bool editabilityPlanning_ = false, editApplied_ = false;
    EditsResolved editDone_;
    std::shared_ptr<AppliedEdits> applyingEdits_, appliedEdits_;
    AppliedReport appliedReport_;
    GridEditState gridEdit_;
    bool exporting_ = false;
    std::optional<quint64> query_;
    std::optional<quint64> queryConnection_;
    QHash<quint64, QString> pendingConnections_;
    QHash<QPair<quint64, quint64>, QString> valueSaves_;
    QList<LiveConnection> liveConnections_;
    QString backupToolFolder_;
    QHash<quint64, QString> connectionProfiles_;
    QHash<quint64, SavedProfile> connectionSources_;
    struct DatabaseSwitch {
        quint64 token = 0;
        SavedProfile profile;
    };
    QHash<quint64, DatabaseSwitch> databaseSwitches_;
    QHash<quint64, QString> connectionDrivers_;
    QHash<quint64, QString> connectionSqlModes_;
    QHash<QString, QueryParameter> parameterValues_;
    QHash<quint64, quint32> connectionRowLimits_;
    std::optional<quint32> appliedRowLimit_;
    struct ConnectionTag {
        QString profileSafety, safety, label, tone;
    };
    QHash<quint64, ConnectionTag> connectionTags_;
    void rememberProfile(quint64 connection, const SavedProfile& profile);
    void setupSafetyLevel();
    void syncConnectionTag();
    void setupRowLimit();
    void syncRowLimit();
    QString resultRowsText(quint64 count) const;
    QSet<quint64> pendingTransactions_;
    QSet<quint64> confirmingDisconnects_;
    QSet<quint64> disconnecting_;
    std::vector<ResultColumn> columns_;
    std::vector<ResultCellMetadata> cellMetadata_;
    quint64 cellMetadataToken_ = 0;
    std::optional<quint64> cellMetadataQuery_;
    QString initialFilter_;
    bool initialFilterPending_ = false;
    bool referenceFilterPending_ = false;
    bool referenceFilterFailed_ = false;
    std::optional<quint64> currentPage_;
    std::optional<quint64> visibleLease_;
    std::optional<quint64> schemaLease_;
    quint64 pageBuild_ = 0;
    std::optional<quint64> buildingLease_;
    bool executionFinished_ = true;
    QueryState executionState_ = QueryState::Disconnected;
    bool busy_ = false;
    bool fetching_ = false;
    bool hasMore_ = false;
    bool stopping_ = false;
    bool externalWork_ = false, invalidatePending_ = false;
    bool invalidateConnectionLost_ = false;
    QHash<QObject*, QMetaObject::Connection> externalWorkSources_;
    bool externalWorkActive() const { return externalWork_ || !externalWorkSources_.isEmpty(); }
    bool cancellationPending_ = false;
    QList<ResultFilterCondition> viewFilters_, proposedViewFilters_, deferredViewFilters_;
    QList<ResultSortKey> viewSorts_, proposedViewSorts_, deferredViewSorts_;
    bool viewBusy_ = false, deferredViewRequest_ = false, preserveViewOnRefresh_ = false;
    bool proposedFiltersFromDraft_ = false;
    std::optional<quint64> viewRefreshQuery_;
};
}
