#pragma once
#include "app/result_column_widths.h"
#include "bridge/completion_service.h"
#include "bridge/engine_adapter.h"
#include "bridge/object_action_sql.h"
#include "bridge/pin_store.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "design_system/toast_region/toast_region.h"
#include <QHash>
#include <QIcon>
#include <QMainWindow>
#include <QMap>
#include <QPointer>
#include <QSet>
#include <QThreadPool>
#include <QVariant>
#include <functional>
#include <limits>
#include <memory>
#include <optional>
class QMenu;
class QPushButton;
class QTabWidget;
class QStackedWidget;
class QListWidget;
class QTreeView;
class QTreeWidgetItem;
class QModelIndex;
namespace choscordb {
namespace design {
class Button;
class PlatformAccessibilityMonitor;
class ThemeManager;
class QuickSearchDialog;
}
class DataSearchDialog;
class SqlEditor;
class TextFinder;
class EditorScan;
struct ObjectActionGate;
class QueryWorkspace;
class ObjectExplorer;
class ObjectStructureMode;
class ConnectionTree;
class SidebarSection;
class NavigatorController;
class PinnedTreeModel;
class WorkspaceRecoveryController;
class SearchPanel;
class EditorCompletionController;
class EditorPreferencesController;
class AppearanceController;
class DiagnosticsService;
struct BridgeEvent;
class MainWindow final : public QMainWindow {
    Q_OBJECT
  public:
    enum class Screen { Start, Sql, Object, History };
    bool showScreen(Screen screen);
    void requestUpdateRestart(std::function<void()> install);
    void openConnectionQuery(quint64 connection);
    void reportError(const QString& message);
    void reportFailure(const QString& failure, const QString& detail, RecoveryHint hint);
    void reportNotice(const QString& message, ToastVariant variant = ToastVariant::Warning);
    void clearNotice(const QString& message);
    void disableDiagnostics();
    void open();
    std::optional<quint64> browsingConnection() const { return browsingConnection_; }
  signals:
    void browsingConnectionChanged(quint64 connection);
    void objectContextSelected(quint64 connection, const QString& objectId,
                               const QString& qualifiedName, const QString& kind);

  public:
    explicit MainWindow(QWidget* parent = nullptr, const QString& storagePath = {},
                        DiagnosticsService* diagnostics = nullptr);
#ifdef Q_OS_MACOS
    static QIcon applicationMenuIcon(const QString& symbol);
#endif

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;
    void closeEvent(QCloseEvent* event) override;
    void dragEnterEvent(QDragEnterEvent* event) override;
    void dropEvent(QDropEvent* event) override;
#ifdef Q_OS_MACOS
    void showEvent(QShowEvent* event) override;
#endif

  private:
    void enterScreen(Screen screen);
    void refreshNavigatorAfterChange(quint64 connection, const QString& objectId);
    struct Ui;
    struct PendingObjectAction;
    Ui buildUi();
    QWidget* makeStartScreen();
    struct MenuCommand {
        QAction* action;
        std::function<bool()> available;
    };
    QAction* addMenuItem(const QString& name, const QString& text);
    QAction* addCommand(const QString& id, const QString& text, const QKeySequence& shortcut = {},
                        const QString& name = {}, bool configurable = true);
    QAction* addOpenCommands();
    void addTabCommands();
    void addEditCommands();
    void addSearchCommands();
    void addQueryCommands();
    void addDatabaseCommands();
    void addConnectionCommands();
    void addConnectionChoices(QMenu* menu) const;
    void addWindowCommands();
    void addHelpCommands();
    void addScreenCommands();
    void addNavigationCommands();
    void addAreaCommands();
    QList<QWidget*> areas() const;
    void addTableViewMenu();
    void fillRowsMenu(QMenu& menu);
    void syncRowsMenu(QMenu& menu);
    void arrangeMenus(const Ui& ui);
    void enableNumberedTabs();
    void enableInTab(QAction* action, std::function<bool()> available);
    void enableWhileOpen(QMenu* menu, const QList<MenuCommand>& commands);
    void syncTabCommands();
    void showTabList();
    bool documentTabShown() const;
    SqlEditor* currentEditor() const;
    ObjectExplorer* currentObject() const;
    ObjectStructureMode* targetStructure(const QWidget* target) const;
    void reloadObjectTabs(quint64 connection, const QString& name);
    std::optional<quint64> currentConnection() const;
    std::optional<quint64> chosenInSidebar() const;
    std::optional<quint64> tabConnection() const;
    QWidget* editTarget() const;
    QueryWorkspace* targetGrid(const QWidget* target) const;
    QList<QPointer<QWidget>> otherTabs(int index) const;
    void closeTabs(const QList<QPointer<QWidget>>& targets);
    QList<MenuCommand> tabCommands_, editCommands_;
    QPointer<QWidget> editTarget_;
    QMenu* rowsMenu_ = nullptr;
    bool documentsEditable_ = true;
    static QKeySequence replaceShortcut();
    void showConnectionPicker();
    void renderConnectionPicker();
    void connectWorkspace(const Ui& ui, const QString& storagePath);
    void connectConnectionFolders(ConnectionTree* connections);
    void offerFolderUndo(const ProfileFolder& folder, const QStringList& members);
    void promptConnectionFolder(const ProfileFolder& folder, const QString& profile);
    void showConnectionFolderMenu(const ConnectionTree& connections, const QTreeWidgetItem& item,
                                  const QPoint& position);
    void addFolderChoices(QMenu* menu, const SavedProfile& profile);
    void importConnections();
    quint64 trackProfileChange(const QString& failure, bool relists = true,
                               std::function<void()> changed = {});
    QString connectSavedSql(const Ui& ui, const QString& storagePath);
    void connectLifecycle(const Ui& ui, const QString& storagePath);
    void connectHistory(const Ui& ui);
    void connectHistoryResults(const Ui& ui, const std::shared_ptr<quint64>& listToken,
                               const std::shared_ptr<quint64>& clearToken,
                               const std::function<void()>& filterHistory);
    void connectHistoryRecordingNote(const Ui& ui);
    void showHistoryMenu(QListWidget& list, const QPoint& point);
    bool historyAvailable() const;
    void openHistoryEntry(const SavedHistoryEntry& entry);
    void connectNavigator(const Ui& ui);
    void connectNavigatorActions(QTreeView& tree, QPushButton& refresh);
    void connectDatabaseJobs();
    void followChosenArea();
    void showRestoredTabs(bool hasTabs);
    void requestDocumentClose(int index);
    void inheritTarget(SqlEditor* editor);
    void attachTabsToConnection(quint64 connection);
    [[nodiscard]] QString objectContext(quint64 connection) const;
    void followDatabaseSwitch(quint64 connection);
    void nameDatabaseOfTabs(quint64 connection, const QString& database);
    void leaveDatabase(ObjectExplorer& explorer);
    bool switchDatabaseOfTab(const ObjectExplorer& explorer, quint64 connection);
    void syncVisibleProfiles();
    void browseProfile(const SavedProfile& profile, const ProfileSecretDrafts& secrets = {},
                       bool savePassword = false);
    void showSession(const QString& profileId, quint64 connection);
    void reportConnectFailure(const QString& profileId, const QString& message);
    void settleConnectFailure(const QString& profileId);
    void askForSecret(const SavedProfile& profile, const SecretPrompt& prompt,
                      const ProfileSecretDrafts& entered);
    void deleteSavedConnection(const SavedProfile& profile);
    void offerDeleteUndo(const QString& profileId, const QString& warning);
    std::optional<QString> editableProfile() const;
    void connectDataFiles();
    void chooseDataFiles();
    void openDataFiles(const QStringList& paths);
    bool browseDataFiles(const QList<DataFile>& files, bool show);
    bool reopenDataFile(const QString& path);
    void showOpenedDataFiles();
    void reportDataFileFailure(const QString& path, const QString& error);
    void connectDiagnostics();
    void showInternalFaults();
    void showDiagnosticsExport();
    void initializePins(const Ui& ui);
    void renderPins();
    QHash<QString, QString> savedProfileNames() const;
    void activatePin(const QString& key);
    void expandPin(const QString& key);
    struct PinFlow {
        PinState state = PinState::Idle;
        quint64 generation = 0;
        std::optional<quint64> connection;
        bool rebinding = false;
    };
    static bool movePin(PinFlow& flow, PinEvent event);
    PinFlow openPinFlow(std::optional<quint64> connection = std::nullopt, bool rebinding = false);
    bool locatingPin(const PinFlow& flow, quint64 generation) const;
    void continuePins();
    void closeOpeningPin();
    void tryExpandPendingPins();
    void activateNavigatorObject(const QModelIndex& index);
    void tryRevealPendingPin();
    void updatePinsForObjectAction(const PendingObjectAction& action);
    void savePinsAsync(QList<PinRecord> updated, const QString& failureMessage,
                       bool background = false);
    void openPinnedDetail(const PinRecord& pin, quint64 connection);
    void markPinUnavailable(const QString& key, bool background = false);
    void failPinExpansion(const QString& key, const RowStatus& status, bool rebinding);
    void openTableImport(quint64 connection, TableImportRequest request, const QString& targetName,
                         const QString& refreshObjectId);
    void requestObjectAction(const QString& action, quint64 connection, const QString& objectId,
                             const QString& shortName, const QString& kind,
                             const QString& parentObjectId, const QString& qualifiedName,
                             const QString& relationSubtype);
    std::optional<ObjectActionStatement> execObjectActionForm(ObjectActionRequest& request,
                                                              const QString& shortName,
                                                              const QString& displayKind);
    bool confirmObjectDrop(const ObjectActionRequest& request, const QString& displayKind,
                           const QString& sql);
    void finishObjectScript(const BridgeEvent& event);
    void copyObjectScript(const QString& script, quint64 connection, const QString& objectId,
                          const QString& kind, const QString& qualifiedName,
                          const QString& relationSubtype);
    void handleObjectActionEvent(const BridgeEvent& event);
    void syncObjectSectionBusy();
    void addOpenObjectWork(ObjectActionGate& gate, quint64 connection) const;
    bool objectActionReady(quint64 connection, const QString& objectId, const QString& kind,
                           const QString& parentObjectId, const QString& qualifiedName,
                           const QString& relationSubtype);
#ifdef Q_OS_MACOS
    void updateNativeTitleBar();
    static void keepOneFullScreenItem();
    static void nameSettingsItem();
#endif
    quint64 profileListToken_ = 0;
    struct PendingBrowse {
        quint64 placeholder = 0;
        std::optional<quint64> connection;
        QString name;
        std::optional<quint64> passwordSave = {};
        ProfileSecretDrafts secrets = {};
    };
    std::optional<quint64> browsingConnection_;
    QPointer<QWidget> chosenArea_;
    std::function<void()> showStart_;
    QSet<QString> selectedProfileIds_;
    QHash<QString, PendingBrowse> pendingBrowseProfiles_;
    QHash<QString, QString> connectFailures_;
    PendingBrowse takePendingBrowse(const QString& profileId);
    PendingBrowse dropPendingBrowse(const QString& profileId);
    void endPendingBrowse(const QString& profileId, const BridgeEvent& event, bool failed);
    void retirePendingBrowse(const QString& profileId);
    QString pendingProfile(quint64 connection) const;
    QHash<quint64, QString> sessionProfileIds_;
    QHash<QString, quint64> selectedSessionIds_;
    QSet<quint64> retiredBrowseConnections_;
    quint64 nextPendingPlaceholder_ = std::numeric_limits<quint64>::max();
    QString submittingBrowseProfileId_, submissionError_;
    QString reconnectingProfile_;
    QPointer<ObjectExplorer> reconnectingExplorer_;
    void finishReconnect(bool connected);
    bool submittingBrowseProfile_ = false;
    NavigatorController* navigatorController_ = nullptr;
    struct PendingObjectAction {
        QString action, objectId, kind, displayKind, parentObjectId, qualifiedName;
        QString newObjectId, newQualifiedName, newName, context;
        quint64 connection = 0, token = 0;
    };
    std::optional<PendingObjectAction> pendingObjectAction_;
    struct PendingObjectScript {
        quint64 connection = 0, token = 0;
        QString objectId, qualifiedName;
    };
    std::optional<PendingObjectScript> pendingObjectScript_;
    struct PendingObjectRefresh {
        quint64 connection = 0, token = 0;
        QString parentObjectId;
        QString successTitle;
        QString success;
    };
    std::optional<PendingObjectRefresh> pendingObjectRefresh_;
    SidebarSection* objectSection_ = nullptr;
    bool objectSearchBusy_ = false;
    PinStore pinStore_;
    QList<PinRecord> pins_;
    QHash<QString, qsizetype> pinRows_;
    QList<PinRecord> savedPins_;
    QThreadPool pinIoPool_;
    quint64 pinSaveGeneration_ = 0;
    quint64 pinPersistedGeneration_ = 0;
    QString pinSaveNotice_;
    bool pinsRequested_ = false;
    bool pinsLoaded_ = false;
    std::optional<Presentation> pinsLoadFailure_;
    QPointer<QTreeView> pinnedList_;
    PinnedTreeModel* pinnedModel_ = nullptr;
    QHash<QString, PinFlow> pinExpansions_;
    QHash<QString, RowStatus> pinExpansionErrors_;
    QString openingPinKey_;
    PinFlow openingPin_;
    quint64 pinGeneration_ = 0;
    QStackedWidget* screens_ = nullptr;
    ToastRegion* toast_ = nullptr;
    bool constructing_ = true;
    std::function<void()> updateInstall_;
    std::function<void(SqlEditor*)> saveAndClose_;
    void finishClose(QCloseEvent* event);
    void closeDocument(QWidget* document);
    void closeAfterSave(SqlEditor* editor);
    void promptSaveSql(const QPointer<SqlEditor>& editor, const QString& title,
                       const QString& savedDirectory, bool closes = false);
    bool keepModifiedDocument(SqlEditor& editor);
    bool resolveObjectChanges();
    void showQuickSearch();
    void syncDocumentTabTones();
    void requestDatabases(bool forActions);
    void openDatabaseActions(const DatabaseList& list);
    void showDatabasePicker(const DatabaseList& list);
    void openDatabase(const QString& target);
    void updateQuickSearch(const QString& query);
    void renderQuickSearch();
    void updateQuickObjectRows();
    void scanQuickSearchEditors(quint64 generation, int tabIndex, int line,
                                const std::shared_ptr<EditorScan>& scan);
    qsizetype addQuickEditorMatches(quint64 generation, int tabIndex, SqlEditor* editor, int line,
                                    int limit);
    void refreshQuickSearchIfOpen();
    std::optional<quint64> quickSearchConnection() const;
    void recordQuickObjectVisit(quint64 connection, const QString& objectId);
    void activateQuickSearch(const QString& id);
    SqlEditor* addEditor();
    void editorTargetChanged(SqlEditor& editor);
    ObjectExplorer* makeObjectExplorer();
    void reconnectObjectTab(ObjectExplorer* explorer);
    void rebindObjectTab(ObjectExplorer& explorer, quint64 target);
    ObjectExplorer* openObjectTab(quint64 connection, const QString& objectId, const QString& label,
                                  const QString& kind, const QVariantList& properties,
                                  int pane = -1);
    void openReferencedRow(quint64 connection, const QString& objectId, const QString& label,
                           const QString& filter);
    bool allowDocumentChange();
    int objectTabIndex(const QString& context, const QString& objectId, const QString& kind) const;
    bool objectStillOpening(quint64 connection, const QString& objectId, const QString& kind,
                            int pane) const;
    QPointer<QWidget> activeDocument_;
    QPointer<SqlEditor> lastSqlDocument_;
    QList<QAction*> editorContextActions_;
    QPointer<ObjectExplorer> lastObjectTab_;
    int documentNumber_ = 0;
    [[nodiscard]] int nextDocumentNumber() const;
    QString newDocumentTitle();
    void markPendingChanges(ObjectExplorer* explorer, QueryWorkspace* results,
                            ObjectStructureMode* structure);
    void showPendingChanges(ObjectExplorer* explorer);
    WorkspaceRecoveryController* recovery_ = nullptr;
    bool recoveryCloseApproved_ = false;
    bool appearanceCloseApproved_ = false;
    bool databaseClosePending_ = false, databaseCloseApproved_ = false;
    std::function<void()> refreshSavedFiles_;
    std::function<void()> rebuildCompletion_;
    std::function<void()> scheduleTabTags_;
    QList<CompletionCandidate> savedSnippets_;
    EditorPreferencesController* preferences_ = nullptr;
    AppearanceController* appearance_ = nullptr;
    std::shared_ptr<ResultColumnWidths> resultColumnWidths_ =
        std::make_shared<ResultColumnWidths>();
    EditorCompletionController* completion_ = nullptr;
    SearchPanel* search_ = nullptr;
    design::QuickSearchDialog* quickSearch_ = nullptr;
    design::QuickSearchDialog* databasePicker_ = nullptr;
    design::QuickSearchDialog* connectionPicker_ = nullptr;
    bool resultsHidden_ = false;
    DatabaseList databaseChoices_;
    quint64 databaseListToken_ = 0, databaseListConnection_ = 0;
    bool databaseListForActions_ = false;
    struct QuickEditorMatch {
        QPointer<SqlEditor> editor;
        quint64 revision = 0;
        int line = 0, column = 0, length = 0;
    };
    quint64 quickSearchGeneration_ = 0;
    bool quickEditorIncomplete_ = false;
    bool quickEditorPending_ = false, quickHistoryPending_ = false;
    bool quickHistoryIncomplete_ = false;
    bool quickHistoryReady_ = false;
    bool quickHistoryClearing_ = false;
    bool quickObjectIncomplete_ = false;
    quint64 quickHistoryToken_ = 0;
    quint64 quickHistoryCursor_ = 0;
    quint64 quickHistoryClearToken_ = 0;
    quint64 quickHistoryPolicyToken_ = 0;
    bool quickHistoryPolicyKnown_ = false;
    bool quickHistoryRecordingEnabled_ = true;
    QString quickHistoryPolicyError_;
    QString quickHistoryError_;
    QString quickSearchToast_;
    QString quickObjectStatus_;
    QList<design::QuickSearchResult> quickNameRows_, quickEditorRows_, quickHistoryRows_,
        quickObjectRows_;
    QHash<QString, QuickEditorMatch> quickEditorMatches_;
    std::shared_ptr<const TextFinder> quickTextFinder_;
    QHash<QString, QVariant> quickHistoryMatches_;
    QHash<QString, QVariantMap> quickObjectMatches_;
    QList<QVariantMap> quickRecentObjects_;
    QHash<quint64, QPointer<ObjectExplorer>> quickRecentTabs_;
    quint64 nextQuickRecentVisit_ = 0;
    QVariantMap quickPendingRecentObject_;
    QString quickRecentStatus_;
    QHash<SqlEditor*, quint64> quickEditorRevisions_;
    QHash<QString, QPointer<QWidget>> quickTabTargets_;
    QTabWidget* editors_ = nullptr;
    QWidget* sqlResultArea_ = nullptr;
    ObjectExplorer* initialObjectExplorer_ = nullptr;
    std::function<void(quint64, const QString&)> openGeneratedSql_;
    SqlEditor* openConnectedSql(quint64 connection, const QString& sql, const QString& title);
    void searchData(quint64 connection, const QList<DataSearchPathStep>& path);
    QPointer<DataSearchDialog> dataSearch_;
    std::function<bool(const QString&)> reconnectProfile_;
    QMap<QString, DataFile> dataFiles_;
    QStringList openingDataFiles_;
    QStringList dataFileFailures_;
    struct ProfileChange {
        QString failure;
        bool relists = true;
        std::function<void()> changed;
    };
    QHash<quint64, ProfileChange> profileChanges_;
    QSet<QString> discardedCopies_;
    QPointer<ConnectionTree> savedConnectionsList_;
    std::function<void()> activateFocusedSavedProfile_;
    design::PlatformAccessibilityMonitor* platformAccessibility_ = nullptr;
    design::ThemeManager* theme_ = nullptr;
    QueryWorkspace* workspace_ = nullptr;
    design::Button* connectionButton_ = nullptr;
    QueryWorkspace* currentGridWorkspace() const;
    void syncConnectionButton();
    [[nodiscard]] QString reconnectName(const SqlEditor& editor) const;
    [[nodiscard]] QString savedConnectionName(const QString& profileId) const;
    void nameConnectionsOfTabs();
    DiagnosticsService* diagnostics_ = nullptr;
};
}
