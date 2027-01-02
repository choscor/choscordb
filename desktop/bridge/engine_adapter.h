#pragma once
#include "bridge/assistant.h"
#include "bridge/connection_import.h"
#include "bridge/data_search.h"
#include "bridge/database_action.h"
#include "bridge/grid_edit_types.h"
#include "bridge/object_action.h"
#include "bridge/panel_types.h"
#include "bridge/profile_states.h"
#include "bridge/query_history.h"
#include "bridge/recovery_hint.h"
#include "bridge/related_rows.h"
#include "bridge/result_cell.h"
#include "bridge/result_filter_types.h"
#include "bridge/saved_profile.h"
#include "bridge/sql_text_types.h"
#include "bridge/structure_types.h"
#include "bridge/table_transfer.h"
#include "bridge/trigger_script.h"
#include "bridge/value_preview.h"
#include <QDateTime>
#include <QHash>
#include <QList>
#include <QObject>
#include <QSet>
#include <QString>
#include <QStringList>
#include <functional>
#include <memory>
#include <optional>
#include <vector>
namespace choscordb {
struct BridgeEvent;
struct RustDiagnostics;
struct Submit;
struct SavedSqlMove {
    QString path;
    QStringList openPaths;
    QString error;
};
struct ApplicationDataDirectory {
    QString path;
    bool overridden = false;
    QString error;
};
struct ShortcutOverride {
    QString command, sequence;
};
struct ShortcutDefault {
    QString command, sequence;
    quint8 group = 0;
};
struct EditorPreferences {
    EditorPreferences();
    quint32 version;
    QString fontFamily;
    quint16 fontSize;
    QList<ShortcutOverride> shortcuts;
    quint8 formatIndent;
    bool formatUppercaseKeywords = true;
};
struct EditorPreferenceLimits {
    quint32 version;
    quint16 defaultFontSize, minFontSize, maxFontSize;
    quint8 defaultFormatIndent, minFormatIndent, maxFormatIndent;
};
struct QueryPreferences {
    QueryPreferences();
    quint32 version, pageSize, timeoutSeconds, connectionTimeoutSeconds;
    bool showSystemSchemas = false;
    bool stopOnFirstError;
    bool operator==(const QueryPreferences&) const = default;
};
struct DatabaseList {
    QList<CodeLabel> choices;
    QString current;
};
struct SecretPrompt {
    bool ssh = false;
    QString title, reason, label;
    bool canSave = false;
};
struct ProfileDatabase {
    bool valid = false;
    SavedProfile profile;
    QString error;
};
struct ProfileTagOptions {
    QList<CodeLabel> environments, colors, safetyLevels, safetyNames, assistantAccess;
    QString labelledEnvironment;
    QHash<QString, QString> sessionSafetyUnavailable;
    QSet<QString> sessionLockingSafety;
    int maxEnvironmentLabelBytes = 0;
};
struct QueryPreferenceLimits {
    quint32 version, minPageSize, maxPageSize, defaultPageSize, maxTimeoutSeconds;
    quint32 defaultConnectionTimeoutSeconds, minConnectionTimeoutSeconds,
        maxConnectionTimeoutSeconds;
    quint32 minHistoryDays, minHistoryRecords;
};
struct AppearanceLayout {
    AppearanceLayout();
    quint32 version = 0;
    QString theme;
    quint32 navigatorWidth = 0, historyHeight = 0;
    quint16 editorResultsSplit = 0;
    bool navigatorVisible = false, historyVisible = false;
    quint8 sidebarTab = 0;
    QList<QPair<QString, quint32>> resultColumnWidths;
    qint32 x = 0, y = 0;
    quint32 width = 0, height = 0;
    bool maximized = false, hasScreenName = false;
    QString screenName;
};
struct SavedEditorDocument {
    QString id, title, sql, profileId, filePath;
    quint64 cursorOffset = 0, selectionAnchor = 0;
    bool modified = false;
    bool sqlStored = false;
};
struct SavedWorkspaceTab {
    bool isObject = false;
    SavedEditorDocument document;
    QString profileId, objectType, objectId, label;
    quint32 pane = 0;
};
struct PageCacheUsage {
    quint64 hits;
    quint64 misses;
    quint64 residentBytes;
};
struct PageMemoryUsage {
    quint64 used;
    quint64 source;
    quint64 peak;
};
struct ObjectDataTime {
    enum class Mode : uint8_t { Current, AsOf, All };
    Mode mode = Mode::Current;
    QString asOf;
};
struct ObjectKindTraits {
    bool opensObjectTab = false, ddl = false, relation = false, container = false, pinnable = false,
         navigationAnchor = false, searchDescends = false, completionCandidate = false;
    int detailPane = -1;
    bool connection = false, column = false, diagram = false;
    int initialPane = -1;
    bool repeatsAcrossParents = false;
    bool objectActions = false, schemaDiagram = false, group = false, foreignKey = false;
};
struct DriverEntry {
    QString id, label, group;
    bool initial = false;
};
struct DriverWorkflow {
    bool inspectAfterResult = false, sqlModeBeforeExecution = false;
    QString columnsLabel;
    bool hasKeys = true, hasDiagram = true;
};
struct ProfileTlsMode {
    QString code, label, badge, help;
    bool checksCertificate = false, checksHost = false;
};
struct DriverEngine {
    bool required = false, busy = false, failed = false;
    int percent = 0;
    QString text, action;
};
struct ProfileDriverForm {
    QString fileExample;
    bool server = false, userOptional = false, databaseRequired = false;
    QString databaseLabel, userLabel, passwordLabel;
    QString databaseHelp;
    QList<CodeLabel> connectBy;
    bool certificateFiles = false;
    QList<ProfileTlsMode> tlsModes;
    QString tlsNote;
};
struct TransactionGuard {
    QString applyEdits;
};
enum class RowStatusKind : uint8_t { None, Loading, Failed, Unavailable };
enum class RowRetry : uint8_t { None, Refresh };
enum class RowStatusCause : uint8_t {
    Connecting,
    ChildrenLoading,
    ChildrenFailed,
    ConnectionFailed,
    ConnectionUnavailable,
    ConnectionDeselected,
    RevealFailed,
    ObjectUnavailable,
    Connected,
    Hidden,
    Disconnected,
    ChildrenCached,
    ChildrenCachedFailed
};
struct RowStatus {
    RowStatusKind kind = RowStatusKind::None;
    RowRetry retry = RowRetry::None;
    QString message;
};
enum class Tone : uint8_t { Neutral, Success, Error, Warning };
enum class ToastTone : uint8_t { Error, Success, Warning };
enum class PanelBody : uint8_t { Content, Empty, NoMatch, FailedPlaceholder, None };
enum class ResultPane : uint8_t { Grid, Messages, Unchanged };
struct StartScreen {
    QString message, action, status;
    bool newQuery = false;
};
struct Presentation {
    Tone tone = Tone::Neutral;
    bool busy = false;
    PanelBody body = PanelBody::None;
    ResultPane pane = ResultPane::Unchanged;
    RowRetry retry = RowRetry::None;
    QString message;
    std::optional<QString> toast;
    QString toastTitle;
    ToastTone toastTone = ToastTone::Error;
};
template <typename State> struct Transition {
    bool allowed = false;
    State state{};
    QString error;
};
enum class QueryState : uint8_t {
    Idle,
    Connecting,
    Queued,
    Running,
    Cancelling,
    CompletedRows,
    CompletedEmpty,
    Failed,
    Cancelled,
    Disconnected
};
enum class QueryEvent : uint8_t {
    Connect,
    SessionReady,
    ConnectFailed,
    Submit,
    Start,
    Fetch,
    Cancel,
    TimedOut,
    FinishRows,
    FinishEmpty,
    Fail,
    CancelSettled,
    Disconnect,
    Reset
};
struct PanelObservation {
    PanelState state = PanelState::Idle;
    Presentation presentation;
};
enum class ExportState : uint8_t {
    Idle,
    Submitting,
    Running,
    Cancelling,
    Succeeded,
    Cancelled,
    Failed
};
enum class ExportEvent : uint8_t { Submit, Start, Cancel, Finish, Fail, CancelSettled, Reset };
enum class UpdaterState : uint8_t {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    ReadyToInstall,
    Installing,
    Cancelling,
    Cancelled,
    Failed
};
enum class EditPhase : uint8_t { Clean, Pending, Planning, Reviewing, Applying, Failed, Unknown };
enum class TransactionPhase : uint8_t { Inactive, Active, Ending };
struct GridEditState {
    EditPhase edits = EditPhase::Clean;
    TransactionPhase transaction = TransactionPhase::Inactive;
    bool operator==(const GridEditState&) const = default;
};
struct AppliedChanges {
    bool shown = false, connected = false, busy = false, staged = false, transactionActive = false;
};
struct GridUndoRule {
    bool offered = false;
    QString refusal;
};
struct AppliedReport {
    QString title, text;
};
enum class GridEditNote : uint8_t {
    PlanUnfinished,
    WorkspaceClosed,
    ReadOnly,
    NeedsConnection,
    ConnectedAgain,
    LockedCell
};
enum class SshTrustNote : uint8_t {
    Inspecting,
    SettingsChanged,
    NoHostKeys,
    KeysInspected,
    ApprovalUnknown,
    ApprovalStale
};
enum class GridEditEvent : uint8_t {
    Edit,
    Plan,
    Planned,
    PlanFailed,
    Decline,
    Apply,
    Applied,
    ApplyFailed,
    ApplyUnknown,
    Discard,
    Undo,
    Begin,
    Commit,
    Rollback,
    Ended,
    EndFailed,
    Disconnect
};
enum class PinState : uint8_t { Idle, Connecting, Locating, Shown, Failed };
enum class PinEvent : uint8_t {
    Open,
    NavigatorReady,
    Found,
    ObjectMissing,
    LookupFailed,
    ConnectionLost,
    Close
};
enum class PlanPhase : uint8_t {
    Closed,
    Estimating,
    Estimated,
    Unplanned,
    Measuring,
    Stopping,
    Measured,
    Stopped,
    Failed,
    Lost
};
enum class PlanEvent : uint8_t {
    Open,
    Planned,
    PlanFailed,
    Measure,
    Finish,
    Fail,
    Stop,
    Disconnect,
    Close
};
struct PlanMeasure {
    QString statement, driver, sqlMode, safety;
};
enum class RunScope { Current, All };
enum class GatedJob { Backup, Restore, RestoreNew, Migration, SqlFile };
enum class MetadataAvailability { Available, Unsupported, Unavailable };
struct ObjectProperty {
    QString name, value;
    MetadataAvailability availability = MetadataAvailability::Available;
    QString reason, key;
};
struct ObjectInspectionRow {
    QString id, name, kind;
    bool primaryKey = false;
    QList<ObjectProperty> properties;
};
struct ObjectInspection {
    ObjectInspectionPane pane = ObjectInspectionPane::Columns;
    MetadataAvailability availability = MetadataAvailability::Available;
    QString reason, ddl;
    QList<ObjectInspectionRow> rows;
};
struct ObjectGraphColumn {
    QString name, databaseType;
    bool primaryKey = false, foreignKey = false;
};
struct ObjectGraphTable {
    QString id, qualifiedName;
    QList<ObjectGraphColumn> columns;
    int column = 0, row = 0, group = -1;
};
struct ObjectGraphEdge {
    QString id, sourceId, targetId;
    QStringList sourceColumns, targetColumns;
};
struct ObjectGraph {
    MetadataAvailability availability = MetadataAvailability::Available;
    QString reason;
    QStringList warnings;
    QList<ObjectGraphTable> tables;
    QList<ObjectGraphEdge> edges;
    QList<RelatedTable> related;
    PanelState relatedState = PanelState::Idle;
    QString relatedDetail;
};
struct ObjectGraphReport {
    bool drawn = false;
    PanelEvent event = PanelEvent::LoadFailed;
    QString message;
};
struct SqlFileReport {
    bool failed = false;
    QString message;
};
class EngineAdapter final : public QObject {
    Q_OBJECT
  public:
    explicit EngineAdapter(QObject* parent = nullptr, const QString& storagePath = {});
    ~EngineAdapter() override;
    void attachDiagnostics(const RustDiagnostics& service);
    std::optional<quint64> connectSqlite(const QString& path, bool readOnly = false);
    std::optional<quint64> execute(quint64 connection, const QString& sql,
                                   const QString& profileId = {},
                                   const QueryPreferences& preferences = {});
    static int askpassExitCode();
    static const QList<CodeLabel>& historyStatuses();
    static QString historyStatusLabel(const QString& code);
    static QString diagnosticCategoryLabel(const QString& category);
    static HistorySqlPreview historySqlPreview(const QString& sql, quint32 maxChars);
    static int assistantExitCode(const QString& platformDefault);
    static AssistantSetup assistantSetup(const QString& program);
    bool getAssistantEnabled(quint64 token);
    bool setAssistantEnabled(bool enabled, quint64 token);
    bool answerAssistant(quint64 question, bool approve);
    static QueryPreferenceLimits queryPreferenceLimits();
    bool getQueryPreferences(quint64 token);
    bool setQueryPreferences(const QueryPreferences& preferences, quint64 token);
    static QString resultColumnsContext(const QString& profileId, const QString& objectId);
    static HiddenColumnsToggle toggleHiddenColumn(const QStringList& hidden, const QString& name,
                                                  bool hide, const QStringList& columns);
    bool getHiddenColumns(const QString& context, quint64 token);
    bool setHiddenColumns(const QString& context, const QStringList& hidden, quint64 token);
    static EditorPreferenceLimits editorPreferenceLimits();
    static QString shortcutBlocksTyping(const QString& sequence);
    static QStringList displacedShortcutDefaults(const QList<ShortcutDefault>& defaults,
                                                 const QList<ShortcutOverride>& custom);
    bool getEditorPreferences(quint64 token);
    bool setEditorPreferences(const EditorPreferences& preferences, quint64 token);
    bool getAppearanceLayout(quint64 token);
    bool setAppearanceLayout(const AppearanceLayout& appearance, quint64 token);
    bool resetAppearanceLayout(quint64 token);
    static QStringList keywordCompletions(const QString& prefix, const QString& driver);
    static QStringList scriptKeywords(const QString& driver);
    static const QList<DriverEntry>& driverCatalog();
    static TextMatch findText(const QString& source, const QString& needle, quint64 start,
                              bool backwards, bool caseSensitive, bool wholeWord);
    static TextReplacement replaceAllText(const QString& source, const QString& needle,
                                          const QString& replacement, bool caseSensitive,
                                          bool wholeWord);
    static const TextLimits& textLimits();
    static bool searchPatternUsable(const QString& needle);
    static QString replacementError(quint64 documentBytes, quint64 removedBytes,
                                    quint64 addedBytes);
    bool listHistory(quint32 limit, quint32 offset, quint64 token);
    bool searchHistory(const QString& query, quint32 limit, quint64 token, quint64 offset = 0);
    bool clearHistory(quint64 token);
    bool historyClearInProgress() const;
    bool getHistoryPolicy(quint64 token);
    bool setHistoryPolicy(const HistoryPolicy& policy, quint64 token);
    bool saveWorkspaceTabs(const QList<SavedWorkspaceTab>& tabs, quint32 activeIndex,
                           quint64 token);
    bool restoreWorkspaceTabs(quint64 token);
    void listProfiles(quint64 token);
    void saveProfile(const SavedProfile& profile, quint64 token);
    void saveProfileDraft(const SavedProfile& profile, const ProfileSecretDrafts& secrets,
                          quint64 token);
    void testProfileDraft(const SavedProfile& profile, const ProfileSecretDrafts& secrets,
                          quint64 token);
    std::optional<quint64> connectProfileDraft(const SavedProfile& profile,
                                               const ProfileSecretDrafts& secrets,
                                               std::optional<quint64> passwordSave = {});
    void inspectSshHostKeys(const SavedProfile& profile, quint64 token);
    void approveSshHostKey(const SshHostKeyCandidate& candidate, const QString& knownHostsPath,
                           quint64 token);
    static SavedProfile profileDraftDefaults(const SavedProfile& profile);
    static ProfileDatabase profileWithDatabase(const SavedProfile& profile, const QString& target);
    static DataFile dataFile(const QString& path);
    static QString dataFilePath(const QString& profileId);
    static bool isDataFile(const QString& path);
    static QString dataFilePatterns();
    static QString unsavedProfileName(const QString& profileId);
    bool listDatabases(quint64 connection, quint64 token);
    bool switchDatabase(quint64 connection, const SavedProfile& profile, quint64 token);
    static SavedProfile normalizeProfileDraft(const SavedProfile& original,
                                              const SavedProfile& edited,
                                              const ProfileSecretDrafts& secrets);
    static ProfileFieldError validateProfileDraft(const SavedProfile& profile,
                                                  const ProfileSecretDrafts& secrets);
    static QString profileHostForDriver(const QString& host, const QString& driver);
    static quint16 profilePortForDriver(quint16 port, const QString& driver);
    static ProfileDriverForm profileDriverForm(const QString& driver);
    DriverEngine driverEngine(const QString& driver) const;
    DriverEngine downloadDriverEngine(const QString& driver);
    DriverEngine cancelDriverEngine(const QString& driver);
    static QString profileTlsOffHelp(const QString& driver, const QString& tls);
    static std::optional<ProfileSecretDrafts>
    heldProfileSecrets(const SavedProfile& profile, const ProfileSecretDrafts& secrets);
    static bool profileHasSavedCredentials(const SavedProfile& profile);
    static QString sshKnownHostsPathError(const QString& path);
    static QString sshKnownHostsPathNote();
    static QString sshDefaultKnownHostsPath();
    static QString sshPrivateKeyTextError(const QString& text);
    static int profileSecretMaxBytes();
    void duplicateProfile(const QString& source, const QString& name, quint64 token);
    void deleteProfile(const QString& id, quint64 token);
    void undoDeleteProfile(const QString& id, quint64 token);
    static std::optional<SecretPrompt>
    secretPrompt(const SavedProfile& profile, const BridgeEvent& event, const QString& message);
    static int nextDocumentNumber(const QStringList& titles, int last);
    static QString suggestedSqlPath(const QString& folder, const QString& title);
    static bool connectionUrlDetected(const QString& text);
    static ConnectionUrlFill fillFromConnectionUrl(const SavedProfile& current, const QString& url);
    static QList<ConnectionImportSource> connectionImportSources();
    ConnectionImport readConnectionImport(const QString& path, const QString& password,
                                          const QList<SavedProfile>& saved);
    void importConnections(const QList<quint32>& rows, bool passwords, quint64 token);
    void undoConnectionImport(const QStringList& profiles, const QStringList& folders,
                              quint64 token);
    void forgetConnectionImport();
    static QString profileFolderNameError(const QList<ProfileFolder>& folders, const QString& id,
                                          const QString& name);
    void saveProfileFolder(const QString& id, const QString& name, const QString& profile,
                           quint64 token);
    void deleteProfileFolder(const QString& id, quint64 token);
    void collapseProfileFolder(const QString& id, bool collapsed, quint64 token);
    void moveProfileToFolder(const QString& profile, const QString& folder, quint64 token);
    void setProfileRowLimit(const QString& id, quint32 rowLimit, quint64 token);
    bool refreshSqlMode(quint64 connection, quint64 requestToken);
    std::optional<quint64> nextResultSet(quint64 query);
    bool readRemainingRows(quint64 query);
    void fetchPage(quint64 query);
    void fetchPageAt(quint64 query, quint64 index);
    bool applyResultView(quint64 query, const QList<ResultFilterCondition>& filters,
                         const QList<ResultSortKey>& sorts = {});
    static ResultSortToggle toggleResultSort(const QList<ResultSortKey>& sorts, quint32 column,
                                             bool additive);
    bool cancelResultView(quint64 query);
    bool clearResultView(quint64 query);
    bool cancelQuery(quint64 query);
    static QList<TableExportFormatChoice> resultExportFormats();
    static QList<CodeLabel> resultExportDialects();
    QString resultExportDialect(quint64 query) const;
    static ResultExportErrors resultExportErrors(const QString& path, const QString& format,
                                                 const QStringList& table, const QString& dialect);
    std::optional<quint64> startResultExport(quint64 query, const QString& path,
                                             const QString& format, const QStringList& table,
                                             const QString& dialect);
    void cancelExport(quint64 id);
    static QList<TableExportFormatChoice> tableExportFormats();
    static QList<CodeLabel> tableExportLineBreaks();
    static TableExportRequest tableExportDefaults();
    static TableExportProblem tableExportError(const TableExportRequest& request);
    std::optional<quint64> exportTables(quint64 connection, const TableExportRequest& request,
                                        QString* error);
    static QString tableImportUnavailableReason(const QString& driver, const QString& kind,
                                                const QString& subtype);
    static QList<TableExportFormatChoice> tableImportFormats();
    static QList<CodeLabel> tableImportEncodings();
    static QList<CodeLabel> tableImportConflicts(const QString& driver);
    static TableImportRequest tableImportDefaults();
    static QList<int> tableImportDefaultMapping(const QStringList& tableColumns,
                                                const QStringList& fileColumns);
    static QString tableImportError(const TableImportRequest& request);
    static TableImportPreview tableImportPreview(const TableImportRequest& request);
    static TableImportReview tableImportReview(const TableImportRequest& request,
                                               const QString& qualifiedName,
                                               const QStringList& tableColumns,
                                               const QStringList& keyColumns,
                                               const QStringList& fileColumns);
    std::optional<quint64> importTable(quint64 connection, const TableImportRequest& request,
                                       QString* error);
    static QList<CodeLabel> sqlFileModes(const QString& driver);
    static QString sqlFilePathError(const QString& path);
    static QString historyRecordingOffNote();
    static QString databaseActionsUnavailable(const QString& driver);
    static QList<DataSearchMode> dataSearchModes();
    static QList<CodeLabel> dataSearchTimeLimits();
    static QList<DataSearchScope> dataSearchScopes(const QList<DataSearchPathStep>& path);
    static QString dataSearchError(const DataSearchRequest& request);
    std::optional<quint64> startDataSearch(quint64 connection, const DataSearchRequest& request,
                                           QString* error);
    static bool hasTriggers(const QString& driver);
    static ClosingQuestion disconnectQuestion(const QString& driver, const QString& label,
                                              bool transactionOpen, bool active);
    static ClosingQuestion closeConnectionsQuestion(const QStringList& drivers,
                                                    bool transactionOpen);
    static QList<CodeLabel> savedSqlSorts();
    static QList<DatabaseActionKindInfo> databaseActionKinds(const QString& driver);
    static DatabaseActionPlan databaseActionPlan(const DatabaseAction& action,
                                                 const QString& connection);
    static QList<TriggerScriptKind> triggerScriptKinds();
    static SqlPlan triggerScript(const TriggerScriptRequest& request);
    bool applyDatabaseAction(quint64 connection, const DatabaseAction& action, quint64 token,
                             QString* error);
    bool applyObjectAction(quint64 connection, const ObjectActionRequest& request, quint64 token,
                           QString* error);
    static QString savedSqlSetKeyword(const QString& root, const QString& path,
                                      const QString& keyword);
    static QString savedSqlCreateFolder(const QString& root, const QString& parent,
                                        const QString& name);
    static SavedSqlMove savedSqlMove(const QString& root, const QString& source,
                                     const QString& targetFolder, const QStringList& openPaths);
    static QString savedSqlImport(const QString& root, const QString& targetFolder,
                                  const QStringList& files);
    std::optional<quint64> runSqlFile(quint64 connection, const QString& path,
                                      const QString& driver, const QString& sqlMode,
                                      const QString& mode, QString* error);
    static QString connectionFailure(const BridgeEvent& event);
    static QString objectKindLabel(const QString& kind);
    static BackupForm backupForm(const QString& driver, bool restore);
    static BackupProblem backupProblem(const QString& driver, const BackupRequest& request);
    static QString backupExtension(const QString& driver, const QStringList& options);
    static MigrationForm migrationForm(const QString& source);
    static QString migrationBlocked(const QString& source, const QString& target);
    static bool migrationCopies(const TableExportObject& object);
    static QString migrationError(const QList<TableExportObject>& tables);
    std::optional<quint64> startMigration(quint64 source, quint64 target,
                                          const QList<TableExportObject>& tables,
                                          QString* error = nullptr);
    std::optional<quint64> startBackup(quint64 connection, const BackupRequest& request,
                                       QString* error);
    static QString structureUnavailableReason(const QString& driver, const QString& kind,
                                              const QString& subtype);
    static QList<StructureChangeKindInfo> structureChangeKinds(const QString& driver,
                                                               bool newTable);
    static QStringList structureTypes(const QString& driver);
    static StructurePlan structurePlan(const StructureTable& table,
                                       const QList<StructureChange>& changes);
    static StructureGrid structureGrid(const StructureTable& table,
                                       const QList<StructureChange>& changes);
    static std::optional<QList<StructureChange>>
    editStructureGrid(const StructureTable& table, const QList<StructureChange>& changes,
                      const StructureGridEdit& edit, QString* error);
    bool applyStructure(quint64 connection, const StructureTable& table,
                        const QList<StructureChange>& changes, quint64 requestToken,
                        QString* error);
    static quint32 valueChunkBytes();
    static QString valueDetailError(quint64 bytes);
    static QString valuePreviewError(quint64 bytes);
    static ValuePreview valuePreview(const QByteArray& bytes, bool binary, const QString& type);
    static PdfPage pdfPage(const QByteArray& bytes, int number);
    void loadValueChunk(quint64 query, quint64 handle, quint64 offset,
                        quint32 maxBytes = valueChunkBytes());
    QString saveValueToFile(quint64 query, quint64 handle, const QString& path);
    void loadMetadata(quint64 connection, const QString& parent = {}, quint64 requestToken = 0,
                      bool fresh = false);
    void loadMetadataPage(quint64 connection, const QString& parent, quint64 requestToken,
                          quint64 offset);
    std::optional<quint64> openObjectData(quint64 connection, const QString& object,
                                          const QueryPreferences& preferences = {},
                                          const ObjectDataTime& time = {});
    bool inspectEditTarget(quint64 connection, const QString& object, quint64 token,
                           const ObjectDataTime& time = {});
    bool inspectQueryEdit(quint64 connection, const QString& sql, const QStringList& resultColumns,
                          quint64 token);
    bool inspectResultCells(quint64 connection, const QString& object, const QString& sql,
                            const QStringList& resultColumns, quint64 token);
    [[nodiscard]] QString applyReviewedEdits(const GridEditReview& review, quint64 connection,
                                             quint64 revision, const QString& profileId,
                                             quint64 token);
    static GridEditEligibility gridEditability(const GridEditRequest& request);
    static GridEditReview reviewGridEdits(const GridEditRequest& request, quint64 connection,
                                          quint64 revision);
    static GridEditReview reviewGridUndo(const GridEditRequest& request, quint64 connection,
                                         quint64 revision);
    static QList<CellFilterOption> quickFilterOptions(const QString& column, const Cell& value);
    static CellFilterComposition composeQuickFilter(const QStringList& columns,
                                                    const QString& draft, const QString& column,
                                                    const Cell& value,
                                                    CellFilterOperator operation);
    static QList<RelatedRows> relatedRows(const QList<RelatedTable>& tables, const SourceRow& row);
    static bool foreignKeyValueFilterable(const Cell& value);
    static std::optional<QString> foreignKeyPredicate(const QString& targetColumn,
                                                      const Cell& value);
    static QString realText(double value);
    static QString pageShapeError(const BridgeEvent& event, std::size_t columns);
    static ResultFilterDraft resultFilterDraft(const QString& expression);
    static quint32 savedObjectPane(quint32 pane);
    static QString cloneObjectName(const QString& source);
    static std::optional<Cell> parseGridEditValue(const QString& driver,
                                                  const QString& databaseType, const QString& text,
                                                  QString* error = nullptr);
    static const GridCellPolicy& gridCellPolicy(GridCell kind);
    static QString gridRowInsertError(qsizetype rows);
    static QString gridRowDuplicateError(const GridRowDuplicate& facts);
    static QString gridEditRefusal(GridEditRefusal refusal);
    static QString gridCellLockedError(int row, const QString& column);
    static ObjectActionRefusal objectActionRefusal(const ObjectActionGate& gate);
    static ObjectGraphReport objectGraphReport(const ObjectGraph& graph, const QString& label,
                                               const QString& selectedTable);
    static SqlFileReport sqlFileReport(const BridgeEvent& event);
    static ObjectKindTraits objectKindTraits(const QString& kind);
    static const QList<CodeLabel>& copyFormats();
    static QList<CodeLabel> setValueKinds(const QString& driver);
    static bool gridBinaryColumn(const QString& databaseType);
    static QString gridTemporalKind(const QString& driver, const QString& databaseType);
    static std::optional<QDateTime> gridTemporalStart(const QString& kind, const QString& text);
    static GridTemporalText gridTemporalText(const QString& kind, const QDateTime& picked);
    static GridSetValue gridSetValue(const QString& kind, const QString& driver,
                                     const QString& databaseType, bool inserted,
                                     std::optional<bool> nullable);
    bool explain(quint64 connection, const QString& driver, const QString& statement,
                 quint64 requestToken, QString* error);
    SqlGate planMeasureOffer(quint64 connection, const PlanMeasure& request) const;
    QString measurePlan(quint64 connection, const PlanMeasure& request, bool confirmed,
                        const QueryPreferences& preferences, quint64 requestToken);
    void stopPlan(quint64 connection, quint64 requestToken);
    static GridPastePlan gridPastePlan(const QString& text, int top, int left, int rows,
                                       int columns, int gridRows, int gridColumns);
    static const ProfileTagOptions& profileTagOptions();
    static QString relationPhrase(const QString& driver, const QString& kind,
                                  const QString& subtype);
    static DriverWorkflow driverWorkflow(const QString& driver);
    static const TransactionGuard& transactionGuard(bool transactionActive);
    static RowStatus rowStatus(RowStatusCause cause, const QString& detail = {});
    static const Presentation& queryPresentation(QueryState state);
    static Presentation queryPresentation(QueryState state, const QString& detail);
    static Transition<QueryState> queryTransition(QueryState state, QueryEvent event);
    static QueryState queryResultState(bool hasColumns, quint64 rows);
    static StartScreen startScreen(bool connected);
    static const Presentation& panelPresentation(PanelKind kind, PanelState state);
    static Presentation panelPresentation(PanelKind kind, PanelState state, const QString& detail);
    static Transition<PanelState> panelTransition(PanelState state, PanelEvent event);
    static PanelObservation panelObservation(PanelKind kind, const PanelFacts& facts,
                                             const QString& error = {});
    static Presentation exportPresentation(ExportState state, const QString& detail = {});
    static Presentation importPresentation(ExportState state, const QString& detail = {});
    static Presentation sqlFilePresentation(ExportState state, const QString& detail = {});
    static Presentation migrationPresentation(ExportState state, const QString& detail = {});
    static Presentation backupPresentation(ExportState state, bool restore,
                                           const QString& detail = {});
    static Transition<ExportState> exportTransition(ExportState state, ExportEvent event);
    static Presentation updaterPresentation(UpdaterState state, const QString& detail = {});
    static Presentation gridEditPresentation(GridEditState state, const QString& detail = {});
    static Transition<GridEditState> gridEditTransition(GridEditState state, GridEditEvent event);
    static Presentation pinPresentation(PinState state, const QString& detail = {});
    static Transition<PinState> pinTransition(PinState state, PinEvent event);
    static Presentation planPresentation(PlanPhase phase, const QString& detail = {});
    static Transition<PlanPhase> planTransition(PlanPhase phase, PlanEvent event);
    static Presentation profileTestPresentation(ProfileTestState state, const QString& detail = {});
    static Transition<ProfileFormState> profileFormTransition(ProfileFormState state,
                                                              ProfileFormEvent event);
    static Transition<ProfileTestState> profileTestTransition(ProfileTestState state,
                                                              ProfileTestEvent event);
    static const QString& recoveryHint(RecoveryHint hint);
    static RecoveryHint failureHint(const BridgeEvent& event, RecoveryHint action);
    static QString failureMessage(const QString& failure, const QString& detail, RecoveryHint hint);
    void setCommandOwner(const QObject* owner) { commandOwner_ = owner; }
    const QObject* commandOwner() const { return commandOwner_; }
    static GridUndoRule gridUndoRule(const AppliedChanges& applied);
    static AppliedReport appliedReport(bool undone, const BridgeEvent& applied,
                                       const QString& undoError);
    static QString gridEditNote(GridEditNote note);
    static QString changeCountText(quint64 count);
    static QString counted(quint64 count, const QString& one);
    static QString objectDisplayName(const QString& qualifiedName);
    static QString pendingChangesText(quint64 edited, quint64 added, quint64 deleted);
    static QString sshTrustNote(SshTrustNote note);
    static Presentation profileOperationPresentation(ProfileOperation operation,
                                                     const QString& detail = {});
    static int panelNoticeMs();
    static int filterDelayMs();
    static int runClockMs();
    static int savedSqlDragExpandMs();
    static int layoutSaveDelayMs();
    static int tabCountSampleMs();
    static int recoverySaveDelayMs();
    static int completionDelayMs();
    static int jsonMenuRetryMs();
    static int trustValidityPollMs();
    static int signalCoalesceMs();
    static int startupPollMs();
    static ApplicationDataDirectory applicationDataDirectory(const QString& platformDefault);
    static quint32 recentHistoryRows();
    static bool sidebarChildVisible(const QString& parentKind, const QString& kind);
    static bool relationSubtypeHasHistory(const QString& subtype);
    static bool navigatorObjectVisible(const QString& driver, bool showSystemSchemas,
                                       const QString& qualifiedName);
    static bool systemSchemaNode(const QString& kind, const QString& name);
    static bool systemSchemasHidden(const QString& driver, bool showSystemSchemas);
    static bool appearanceThemeValid(const QString& theme);
    static QString newDocumentId();
    static QString objectTabContext(const SavedProfile& profile, quint64 connection);
    struct ObjectTabContext {
        bool session = false;
        QString profileId;
        QString database;
    };
    static ObjectTabContext parseObjectTabContext(const QString& context);
    enum class ObjectTabPlace { Here, OtherDatabase, OtherConnection };
    static ObjectTabPlace objectTabPlace(const QString& tab, const QString& connection);
    static QString databaseLabel(const QString& database);
    static QString databaseLabel(const SavedProfile& profile);
    static QString otherDatabaseNote(const QString& database, bool changesKept);
    void loadObjectInspection(quint64 connection, const QString& object, ObjectInspectionPane pane,
                              quint64 requestToken);
    void loadObjectGraph(quint64 connection, const QString& object, quint64 requestToken);
    bool objectDdl(quint64 connection, const QString& object, quint64 requestToken);
    bool disconnectConnection(quint64 connection);
    void releaseQuery(quint64 query);
    void beginShutdown();
    void shutdown();
    bool retainTransfer(quint64 lease, quint64 payloadBytes);
    std::shared_ptr<const BridgeEvent> retainEvent(const BridgeEvent& event);
    bool shrinkPageLease(quint64 lease, quint64 payloadBytes);
    void releasePageLease(quint64 lease);
    PageMemoryUsage memoryUsage() const;
    PageCacheUsage cacheUsage() const;
    static SqlTextEdit formatSql(const QString& sql, quint64 cursor, quint64 start, quint64 end,
                                 const QString& driver, const QString& sqlMode, quint8 indent,
                                 bool uppercaseKeywords, bool minify);
    static RowLimitedSql applyRowLimit(const QString& sql, quint32 limit, const QString& driver,
                                       const QString& sqlMode);
    static const QList<quint32>& rowLimitChoices();
    static SqlTextEdit toggleSqlComment(const QString& sql, quint64 start, quint64 end, bool block,
                                        const QString& driver);
    static bool changesObjects(const QString& sql, const QString& driver, const QString& sqlMode);
    static SqlSelection executionRange(const QString& sql, quint64 cursor, quint64 start,
                                       quint64 end, RunScope scope, const QString& driver = {},
                                       const QString& sqlMode = {});
    static StatementPlan statementPlan(const QString& sql, quint64 start, quint64 end,
                                       const QString& driver, const QString& sqlMode);
    static SqlGate executionGate(const QString& safety, const SqlSelection& range,
                                 const QString& connection);
    static SqlGate jobGate(const QString& safety, GatedJob job);
  signals:
    void assistantEnabledReady(quint64 token, bool enabled);
    void assistantAsked(const choscordb::AssistantQuestion& question);
    void assistantQuestionClosed(quint64 question);
    void assistantStopped(const QString& error);
    void queryPreferencesReady(quint64 token, const choscordb::QueryPreferences& preferences);
    void hiddenColumnsReady(quint64 token, const QString& context, const QStringList& hidden);
    void databasesReady(quint64 connection, quint64 token, const choscordb::DatabaseList& list);
    void databasesFailed(quint64 connection, quint64 token, const QString& error);
    void shutdownReady();
    void shutdownFailed(const QString& error, bool retryable);
    void historyWriteFailed(quint64 query, const QString& error);
    void historyListed(quint64 token, const QList<choscordb::SavedHistoryEntry>& entries);
    void historySearched(quint64 token, const QList<choscordb::SavedHistoryEntry>& entries,
                         bool incomplete, quint64 nextOffset);
    void historyClearStarted(quint64 token);
    void historyCleared(quint64 token);
    void editorPreferencesReady(quint64 token, const choscordb::EditorPreferences& preferences);
    void appearanceLayoutReady(quint64 token, bool hasSavedValue,
                               const choscordb::AppearanceLayout& appearance);
    void historyPolicyReady(quint64 token, const choscordb::HistoryPolicy& policy);
    void workspaceTabsRestored(quint64 token, const QList<choscordb::SavedWorkspaceTab>& tabs,
                               quint32 activeIndex);
    void workspaceSaved(quint64 token);
    void recoveryFailed(quint64 token, const QString& error);
    void profilesReady(quint64 token, const QList<choscordb::SavedProfile>& profiles,
                       const QList<choscordb::ProfileFolder>& folders);
    void profileFoldersChanged(quint64 token);
    void profilesImported(quint64 token, const QStringList& profiles, const QStringList& folders);
    void profileSaved(quint64 token, const choscordb::SavedProfile& profile,
                      const QString& warning);
    void profileDeleted(quint64 token, const QString& id, const QString& warning);
    void profileFailed(quint64 token, const QString& error);
    void profileTested(quint64 token);
    void sshHostKeysInspected(quint64 token,
                              const QList<choscordb::SshHostKeyCandidate>& candidates);
    void sshHostKeyApproved(quint64 token, const QString& outcome);
    void sshHostKeyOperationFailed(quint64 token, const QString& error);
    void profileConnectFailed(const QString& error);
    void eventReady(const choscordb::BridgeEvent& event);
    void commandFailed(const QString& error);
    void internalFault(const QString& error);
    void exportSubmissionFailed(quint64 query, const QString& error);
    void valueChunkSubmissionFailed(quint64 query, quint64 handle, quint64 offset,
                                    const QString& error);
    void objectInspectionReady(quint64 connection, const QString& object, quint64 token,
                               const choscordb::ObjectInspection& inspection);
    void objectInspectionFailed(quint64 connection, const QString& object, quint64 token,
                                const QString& error);
    void objectGraphReady(quint64 connection, const QString& object, quint64 token,
                          const choscordb::ObjectGraph& graph);
    void objectGraphFailed(quint64 connection, const QString& object, quint64 token,
                           const QString& error);
    void metadataSubmissionFailed(quint64 connection, const QString& parent, quint64 token,
                                  const QString& error);

  protected:
    bool event(QEvent* event) override;

  private:
    void waitForEvents();
    void drainEvents();
    void requestMetadataPage(quint64 connection, const QString& parent, quint64 requestToken,
                             quint64 offset, bool fresh);
    void trackHistoryClears();
    bool submitRecovery(quint64 token, const std::function<Submit()>& command);
    void publishProfiles(const QString& kind, const BridgeEvent& event);
    void finishProfileSubmit(const Submit& submitted, quint64 token);
    struct Private;
    const QObject* commandOwner_ = nullptr;
    void deliverAssistant(const BridgeEvent& event);
    std::unique_ptr<Private> d_;
};
}

Q_DECLARE_METATYPE(choscordb::SavedProfile)
Q_DECLARE_METATYPE(choscordb::SshHostKeyCandidate)
Q_DECLARE_METATYPE(QList<choscordb::SshHostKeyCandidate>)

Q_DECLARE_METATYPE(choscordb::SavedEditorDocument)
Q_DECLARE_METATYPE(choscordb::SavedWorkspaceTab)

Q_DECLARE_METATYPE(choscordb::SavedHistoryEntry)
Q_DECLARE_METATYPE(choscordb::HistoryPolicy)

Q_DECLARE_METATYPE(choscordb::EditorPreferences)

Q_DECLARE_METATYPE(choscordb::QueryPreferences)
Q_DECLARE_METATYPE(choscordb::AppearanceLayout)

Q_DECLARE_METATYPE(choscordb::ObjectInspection)
Q_DECLARE_METATYPE(choscordb::ObjectGraph)
