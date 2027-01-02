#pragma once
#include "bridge/engine_adapter.h"
#include <QHash>
#include <QPointer>
#include <QStringList>
#include <QVariant>
#include <QWidget>
#include <functional>
#include <optional>
class QAction;
class QHBoxLayout;
class QMenu;
class QPushButton;
class QTimer;
class QTableView;
class QStandardItemModel;
class QStackedWidget;
class QPlainTextEdit;
namespace choscordb {
namespace design {
class Button;
class Text;
class StatusLine;
}
class EngineAdapter;
class ObjectErdWidget;
class ObjectPaneTabs;
class ObjectStructureMode;
struct ObjectGraph;
struct ObjectInspection;
class ObjectExplorer final : public QWidget {
    Q_OBJECT
  public:
    explicit ObjectExplorer(EngineAdapter* adapter, QWidget* parent = nullptr);
    void openObject(quint64 connection, const QString& object, const QString& label,
                    const QString& kind = QString(), const QVariantList& properties = {});
    void restoreObject(std::optional<quint64> connection, const QString& object,
                       const QString& label, const QString& kind = QString(),
                       const QVariantList& properties = {});
    void activateRestoredObject();
    const QString& objectId() const { return object_; }
    int paneIndex() const { return activePane_; }
    ObjectPaneTabs* paneTabs() const { return tabs_; }
    void saveChanges();
    bool needsConnection() const { return !connection_.has_value(); }
    std::optional<quint64> connection() const { return connection_; }
    bool operationInFlight() const { return requestToken_ != 0 || operationBusy_; }
    void selectPane(int index);
    void stepPane(int delta);
    [[nodiscard]] QString reload();
    void setDisconnected();
    void leaveDatabase(const QString& database);
    void setConnectionNameResolver(std::function<QString()> resolver);
    void showReconnect();
    void installDataWidget(QWidget* widget);
    void setOperationBusy(bool busy);
    void showNotice(const QString& message, bool busy = false);
    PanelState panelState() const { return panelState_; }
    void showError(const QString& message);
    ObjectStructureMode* structureMode() const { return structure_; }
    void beginStructureEdit();
    void resolvePendingChanges(std::function<void(bool resolved)> done);
    [[nodiscard]] bool hasPendingChanges() const;
  signals:
    void dataRequested(quint64 connection, const QString& object, const QString& label,
                       const QString& relationSubtype);
    void objectChanged();
    void triggerScriptRequested(quint64 connection, const TriggerScriptRequest& request);
    void reconnectRequested();
    void paneChanged(int index);
    void relatedTableActivated(quint64 connection, const QString& objectId, const QString& label);
    void structureChanged(quint64 connection, const QString& objectId);

  protected:
    void focusInEvent(QFocusEvent* event) override;

  private:
    [[nodiscard]] QWidget* focusTarget() const;
    void showPanes();
    std::optional<QString> driver() const;
    void requestPane();
    bool showStagedData();
    [[nodiscard]] bool hasStagedRows() const;
    [[nodiscard]] QString disconnectedDetail() const;
    [[nodiscard]] bool refreshAllowed() const;
    void setRefreshEnabled(bool enabled);
    [[nodiscard]] QString displayName() const;
    void fillTriggerMenu(QMenu& menu, int row);
    void updateActions();
    void updateFooter();
    void render(const ObjectInspection& inspection);
    [[nodiscard]] QString loadedDetail(const ObjectInspection& inspection) const;
    void loseConnection();
    [[nodiscard]] static QString partNoun(ObjectInspectionPane pane);
    void renderGraph(const ObjectGraph& graph);
    void setStatus(PanelState state, const QString& detail = {});
    void applyPanelEvent(PanelEvent event, const QString& detail = {});
    void showStatus(const QString& text, Tone tone, bool busy);
    void showOperationNotice(const QString& text);
    EngineAdapter* adapter_;
    QString otherDatabase_;
    std::function<QString()> connectionName_;
    ObjectPaneTabs* tabs_;
    QHBoxLayout* header_;
    QTableView* table_;
    QStandardItemModel* model_;
    QStackedWidget* pages_;
    QPlainTextEdit* ddl_;
    ObjectErdWidget* erd_;
    ObjectStructureMode* structure_;
    struct {
        QString text;
        Tone tone = Tone::Neutral;
        bool busy = false;
    } paneStatus_;
    design::Text* status_;
    design::Text* placeholder_;
    QAction* refreshAction_;
    QAction* reconnect_;
    design::Button* reconnectButton_;
    QPushButton* refresh_;
    QPushButton* triggers_;
    design::StatusLine* footer_;
    QPointer<QWidget> dataFooter_;
    QList<QPointer<QWidget>> dataHeaderActions_;
    bool graphLoaded_ = false;
    PanelState panelState_ = PanelState::Idle;
    PanelEvent graphEvent_ = PanelEvent::LoadedRows;
    QString graphMessage_;
    bool operationNotice_ = false;
    std::optional<quint64> connection_;
    QString object_, label_, kind_;
    QVariantList properties_;
    quint64 requestToken_ = 0;
    bool operationBusy_ = false;
    bool restoredInert_ = false;
    int activePane_ = 0;
};
}
