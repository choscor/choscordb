#pragma once
#include "bridge/engine_adapter.h"
#include "bridge/navigator_rules.h"
#include "models/navigator_model.h"
#include "widgets/filter_field/filter_field.h"
#include <QHash>
#include <QList>
#include <QModelIndex>
#include <QObject>
#include <QPersistentModelIndex>
#include <QPointer>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <QVariant>
#include <functional>
#include <memory>
#include <optional>
#include <utility>
#include <vector>
class QAction;
class QMenu;
class QTreeView;
class QSortFilterProxyModel;
namespace choscordb {
class EngineAdapter;
bool showsSidebarChild(const QModelIndex& index);
inline std::function<void()> coalescedCall(QObject* owner, std::function<void()> call) {
    auto* timer = new QTimer(owner);
    timer->setSingleShot(true);
    timer->setInterval(EngineAdapter::signalCoalesceMs());
    auto pending = std::make_shared<bool>(false);
    auto shared = std::make_shared<std::function<void()>>(std::move(call));
    QObject::connect(timer, &QTimer::timeout, owner, [timer, pending, shared] {
        if (!std::exchange(*pending, false))
            return;
        timer->start();
        (*shared)();
    });
    return [timer = QPointer<QTimer>(timer), pending, shared] {
        if (!timer)
            return;
        if (timer->isActive()) {
            *pending = true;
            return;
        }
        timer->start();
        (*shared)();
    };
}
struct QuickObjectResult {
    quint64 connection = 0;
    QString objectId;
    QString name;
    QString qualifiedName;
    QString kind;
    QString parentObjectId;
    QString context;
    QVariantList properties;
    QString targetObjectId;
    QString targetQualifiedName;
    QString targetKind;
    QString targetParentObjectId;
    QVariantList targetProperties;
    int targetPane = -1;
};
class NavigatorController final : public QObject {
    Q_OBJECT
  public:
    enum class RevealResult { Found, Unavailable, Retry };
    NavigatorController(EngineAdapter* engine, QTreeView* tree, FilterField* filter);
    NavigatorModel* model() const { return model_; }
    void addConnection(quint64 connection, const QString& label);
    void renameConnection(quint64 connection, const QString& label);
    void reloadConnection(quint64 connection, const QString& label);
    void setVisibleConnections(const QList<quint64>& orderedIds);
    void setSelectedConnection(quint64 connection);
    void clearSelectedConnection();
    void setPendingConnection(quint64 pendingId, const QString& label);
    void removePendingConnection(quint64 pendingId);
    void setPendingConnection(const QString& label);
    quint64 selectedConnection() const;
    bool isVisibleConnection(quint64 connection) const;
    bool hasSelectedConnection() const;
    void startQuickObjectSearch(const QString& query,
                                std::optional<quint64> connection = std::nullopt, int delayMs = 0);
    void cancelQuickObjectSearch();
    QList<QuickObjectResult> quickObjectResults() const { return quickObjectResults_; }
    QString quickObjectSearchStatus() const { return quickObjectSummary_.message; }
    bool quickObjectSearchIncomplete() const { return quickObjectSummary_.incomplete; }
    bool quickObjectSearching() const { return quickObjectSummary_.searching; }
    void setDriverResolver(std::function<QString(quint64)> resolver);
    void setPinStateResolver(std::function<std::optional<bool>(const QModelIndex&)> resolver);
    void setShowSystemSchemas(bool show);
    void populateContextMenu(QMenu* menu, const QModelIndex& sourceIndex);
    bool addCurrentCreateMenu(QMenu* menu);
    static QAction* addRetryAction(QMenu* menu);
    bool revealObject(quint64 connection, const QStringList& ancestryIds, const QString& objectId,
                      const QString& kind, const QString& qualifiedName,
                      const QString& relationSubtype,
                      std::function<void(RevealResult, const QString&)> finished,
                      std::function<bool()> stillCurrent = {});
    bool
    resolveObject(quint64 connection, const QStringList& ancestryIds, const QString& objectId,
                  const QString& kind, const QString& qualifiedName, const QString& relationSubtype,
                  std::function<void(RevealResult, const QString&, const QModelIndex&)> finished,
                  std::function<bool()> stillCurrent = {}, bool refreshFinalParent = true);
    void refreshCurrent();
    void disconnectCurrent();
  signals:
    void selectedConnectionsChanged();
    void connectionShown(const QModelIndex& root);
    void browsingVisibilityChanged();
    void disconnectRequested(quint64 connection);
    void sqlGenerated(quint64 connection, const QString& sql);
    void dataSearchRequested(quint64 connection, const QList<choscordb::DataSearchPathStep>& path);
    void ddlRequested(quint64 connection, const QString& objectId, const QString& label,
                      const QString& kind, const QVariantList& properties);
    void diagramRequested(quint64 connection, const QString& objectId, const QString& label,
                          const QString& kind, const QVariantList& properties);
    void generationFailed(const QString& error);
    void loadFailed(const QString& message);
    void searchBusyChanged(bool busy);
    void searchNoticeChanged(const QString& notice);
    void quickObjectSearchChanged();
    void objectActionRequested(const QString& action, quint64 connection, const QString& objectId,
                               const QString& shortName, const QString& kind,
                               const QString& parentObjectId, const QString& qualifiedName,
                               const QString& relationSubtype);
    void objectScriptRequested(const QString& script, quint64 connection, const QString& objectId,
                               const QString& kind, const QString& qualifiedName,
                               const QString& relationSubtype);
    void pinRequested(const QModelIndex& sourceIndex, bool unpin);
    void tableCopyRequested(quint64 connection, const QList<TableExportObject>& tables);
    void tableExportRequested(quint64 connection, const QList<TableExportObject>& objects);
    void tableImportRequested(quint64 connection, const TableImportRequest& request,
                              const QString& targetName, const QString& refreshObjectId);
    void tableDesignRequested(quint64 connection, const StructureTable& table,
                              const QString& targetName, const QString& refreshObjectId);
    void structureEditRequested(quint64 connection, const QString& objectId, const QString& label,
                                const QString& kind, const QVariantList& properties);

  private:
    void addTableListActions(QMenu* menu, const QPersistentModelIndex& index);
    void addCreateTemplates(QMenu* create, const QModelIndex& index);
    void addDataSearch(QMenu* menu, const QPersistentModelIndex& index);
    static QList<DataSearchPathStep> dataSearchPath(QModelIndex index);
    QList<TableExportObject> loadedRelations(const QModelIndex& parent) const;
    NavigatorModel* model_;
    QTreeView* tree_;
    QSortFilterProxyModel* proxy_;
    FilterField* filter_;
    QString driverOf(quint64 connection) const {
        return driverResolver_ ? driverResolver_(connection).toLower() : QString{};
    }
    std::function<QString(quint64)> driverResolver_;
    std::function<std::optional<bool>(const QModelIndex&)> pinStateResolver_;
    quint64 searchGeneration_ = 0;
    std::optional<NavigatorSearch> search_;
    bool searchPending_ = false;
    quint64 searchPendingConnection_ = 0;
    QPersistentModelIndex searchPendingIndex_;
    quint64 searchPendingToken_ = 0;
    struct SearchEntry {
        QPersistentModelIndex index;
        bool resumed = false;
    };
    std::vector<SearchEntry> searchStack_;
    std::vector<QPersistentModelIndex> searchMatches_;
    quint64 searchStateGeneration_ = 0;
    bool searchFinished_ = false;
    struct UserLoad {
        quint64 connection = 0;
        QString name;
    };
    QHash<quint64, UserLoad> userLoads_;
    void resetSearch() {
        searchStack_.clear();
        searchMatches_.clear();
        searchStateGeneration_ = 0;
        searchFinished_ = false;
    }
    void searchRequestFinished(bool accepted, bool failed, const QString& error = {});
    void userLoad(const QModelIndex& source, void (NavigatorModel::*load)(const QModelIndex&));
    void childrenFailed(quint64 connection, const QString& parent, quint64 token,
                        const QString& error);
    void followTree();
    void restartSearch();
    void finishSearch(const QString& notice);
    void revealSearchMatches();
    bool matchesSearchRequest(quint64 connection, const QString& parent, quint64 token) const;
    QList<QuickObjectResult> quickObjectResults_;
    std::optional<NavigatorSearch> quickObjectSearch_;
    NavigatorSearchSummary quickObjectSummary_;
    quint64 quickObjectGeneration_ = 0;
    quint64 quickObjectConnection_ = 0;
    bool quickObjectAwaiting_ = false;
    const QList<quint64>& visibleConnections() const;
    void advanceSearch(quint64 generation, bool resume = false);
    void advanceQuickObjectSearch(quint64 generation);
    void advanceQuickObjectSearchLater(int delayMs);
    void rescanQuickObjects();
    QModelIndex childWithId(const QModelIndex& parent, const QString& id) const;
    ObjectLookupParent lookupParent(const QModelIndex& parent, bool visible) const;
    static std::optional<ObjectIdentity> lookupIdentity(const QModelIndex& child);
    bool
    lookupObject(quint64 connection, const QStringList& ancestryIds, const QString& objectId,
                 const QString& kind, const QString& qualifiedName, const QString& relationSubtype,
                 std::function<void(RevealResult, const QString&, const QModelIndex&)> finished,
                 std::function<bool()> stillCurrent, bool requireVisibleConnection,
                 bool refreshFinalParent);
};
}
