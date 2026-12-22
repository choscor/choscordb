#pragma once
#include "bridge/engine_adapter.h"
#include "bridge/workspace_recovery_state.h"
#include <QHash>
#include <QObject>
#include <QTimer>
#include <functional>
class QTabWidget;
class QWidget;
namespace choscordb {
class SqlEditor;
class WorkspaceRecoveryController final : public QObject {
    Q_OBJECT
  public:
    WorkspaceRecoveryController(QTabWidget* tabs, std::function<SqlEditor*()> addEditor,
                                QObject* parent = nullptr);
    void start();
    void watchEditor(SqlEditor* editor);
    QList<SavedWorkspaceTab> snapshotTabs() const;
    void setObjectFactory(std::function<QWidget*(const SavedWorkspaceTab&)> factory);
    bool isReady() const { return state_.status().restored; }
    bool isClosing() const { return state_.status().closing; }
  public slots:
    void changed();
    void flush();
    void retry();
    void startEmpty();
    void requestClose();
    void cancelClose();
    void closeWithoutRecovery();
    void restoredTabs(quint64 token, const QList<choscordb::SavedWorkspaceTab>& tabs,
                      quint32 activeIndex);
    void saved(quint64 token);
    void failed(quint64 token, const QString& error);
  signals:
    void saveTabsRequested(const QList<choscordb::SavedWorkspaceTab>& tabs, quint32 activeIndex,
                           quint64 token);
    void restoreTabsRequested(quint64 token);
    void mutationEnabled(bool enabled);
    void errorOccurred(const QString& error, bool duringClose);
    void persistenceSucceeded();
    void restoreCompleted(bool hasDocuments);
    void closeReady();

  private:
    struct SqlRevision {
        QString documentId;
        quint64 revision = 0;
        bool operator==(const SqlRevision&) const = default;
    };
    using SqlRevisions = QHash<const SqlEditor*, SqlRevision>;
    QList<SavedWorkspaceTab> snapshot(const SqlRevisions& stored) const;
    SqlRevisions sqlRevisions() const;
    WorkspaceRecoveryState::Step step(WorkspaceRecoveryState::Event event);
    void fire(WorkspaceRecoveryState::Event event);
    void perform(WorkspaceRecoveryState::Effect effect);
    void syncEnabled();
    void sendSave();
    bool isFileBusy() const;
    void clearTabs();
    void applyTabs(const QList<SavedWorkspaceTab>& tabs, quint32 activeIndex);
    QTabWidget* tabs_;
    std::function<SqlEditor*()> addEditor_;
    std::function<QWidget*(const SavedWorkspaceTab&)> objectFactory_;
    QTimer debounce_;
    quint64 pending_ = 0;
    SqlRevisions storedSql_;
    SqlRevisions sentSql_;
    WorkspaceRecoveryState state_;
    bool applying_ = false;
};
}
