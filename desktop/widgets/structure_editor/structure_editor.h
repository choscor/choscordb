#pragma once
#include "bridge/engine_adapter.h"
#include <QPointer>
#include <QTimer>
#include <QWidget>
#include <optional>

class QGridLayout;
class QLabel;
class QLayout;
class QPlainTextEdit;
class QVBoxLayout;
namespace choscordb {
namespace design {
class Button;
class Text;
}
struct BridgeEvent;
class StructureEditor final : public QWidget {
    Q_OBJECT
  public:
    StructureEditor(EngineAdapter* adapter, quint64 connection, StructureTable table,
                    const QString& objectId, QWidget* parent = nullptr);
    void load();
    void setTableName(const QString& name);
    void setPane(std::optional<ObjectInspectionPane> pane);
    [[nodiscard]] bool hasChanges() const { return !editors_.isEmpty(); }
    [[nodiscard]] qsizetype changeCount() const { return editors_.size(); }
    [[nodiscard]] bool isApplying() const { return applyToken_ != 0; }
    [[nodiscard]] bool loading() const {
        return targetToken_ != 0 || indexesToken_ != 0 || keysToken_ != 0;
    }
    [[nodiscard]] bool canApply() const;
    [[nodiscard]] QString shownSql() const;
    [[nodiscard]] QString plannedSql();
    bool apply(const QString& reviewedSql);
    [[nodiscard]] StructureTable table() const;
    [[nodiscard]] QList<StructureChange> changes() const;
    void setChanges(const QList<StructureChange>& changes);

  signals:
    void stateChanged();
    void statusChanged(const QString& message, bool error, bool busy);
    void applied(quint64 connection);
    void applyFailed(quint64 connection);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    struct FieldInput {
        QString key;
        QWidget* widget = nullptr;
        QLayout* cell = nullptr;
        bool flag = false;
    };
    struct ChangeEditor {
        QString kind;
        QWidget* frame = nullptr;
        design::Text* title = nullptr;
        QGridLayout* grid = nullptr;
        int columns = 0;
        QList<FieldInput> fields;
    };
    QWidget* fieldWidget(const StructureField& field, QWidget* parent);
    QMenu* createAddMenu();
    void addChange(const StructureChangeKindInfo& kind);
    ChangeEditor& addEditor(const StructureChangeKindInfo& kind);
    void removeChange(QWidget* frame);
    void placeFields(ChangeEditor& editor, int width);
    void updateReview();
    void updateActions();
    void handleEvent(const BridgeEvent& event);
    void load(bool announce);
    void handleInspection(quint64 connection, quint64 token, const ObjectInspection& inspection);
    void finishLoadStep();
    void failLoad(const QString& error);
    void fail(const QString& error);
    QPointer<EngineAdapter> adapter_;
    quint64 connection_;
    StructureTable base_;
    QString objectId_;
    QString tableName_;
    QList<StructureChangeKindInfo> kinds_;
    QStringList types_;
    QList<ChangeEditor> editors_;
    quint64 targetToken_ = 0, indexesToken_ = 0, keysToken_ = 0, applyToken_ = 0;
    bool loadFailed_ = false;
    bool loadAnnounced_ = false;
    bool disconnected_ = false;
    QString failure_;
    void clearApplyFailure();
    void editChanges();
    bool planValid_ = false;
    QTimer reviewTimer_;
    design::Button* add_ = nullptr;
    QWidget* changeList_ = nullptr;
    QVBoxLayout* changeLayout_ = nullptr;
    QLabel* empty_ = nullptr;
    QLabel* error_ = nullptr;
    QPlainTextEdit* sqlPreview_ = nullptr;
};
}
