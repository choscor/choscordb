#pragma once
#include "bridge/engine_adapter.h"
#include <QHash>
#include <QObject>
#include <QTimer>
#include <functional>
class QTabWidget;
class QWidget;
namespace choscordb {
class SqlEditor;
quint32 savedObjectPane(int paneIndex);
int restoredObjectPane(quint32 savedPane);
class WorkspaceRecoveryController final : public QObject {
    Q_OBJECT
  public:
    WorkspaceRecoveryController(QTabWidget* tabs, std::function<SqlEditor*()> addEditor,
                                QObject* parent = nullptr);
    void start();
    void watchEditor(SqlEditor* editor);
    QList<SavedWorkspaceTab> snapshotTabs() const;
    void setObjectFactory(std::function<QWidget*(const SavedWorkspaceTab&)> factory);
    bool isReady() const { return ready_; }
    bool isClosing() const { return closing_; }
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
    void beginRestore();
    void setEnabled(bool enabled);
    void clearTabs();
    void applyTabs(const QList<SavedWorkspaceTab>& tabs, quint32 activeIndex);
    QTabWidget* tabs_;
    std::function<SqlEditor*()> addEditor_;
    std::function<QWidget*(const SavedWorkspaceTab&)> objectFactory_;
    QTimer debounce_;
    quint64 pending_ = 0;
    quint64 revision_ = 0;
    quint64 sentRevision_ = 0;
    SqlRevisions storedSql_;
    SqlRevisions sentSql_;
    bool ready_ = false;
    bool restoring_ = false;
    bool applying_ = false;
    bool closing_ = false;
    bool dirty_ = false;
    bool failed_ = false;
};
}
