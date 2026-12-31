#pragma once
#include "bridge/engine_adapter.h"
#include "bridge/history_pages.h"
#include <QPointer>
#include <QWidget>
class QAction;
class QLabel;
class QToolButton;
class QLineEdit;
class QComboBox;
class QPlainTextEdit;
class QTableView;
namespace choscordb {
namespace design {
class Button;
class StatusLine;
class Text;
}
class HistoryModel;
class HistoryDock final : public QWidget {
    Q_OBJECT
  public:
    explicit HistoryDock(EngineAdapter* adapter, QWidget* parent = nullptr);
  public slots:
    void refresh();
    void applyConfirmedPolicy(const choscordb::HistoryPolicy& policy);

  protected:
    void changeEvent(QEvent* event) override;

  signals:
    void openRequested(const choscordb::SavedHistoryEntry& entry);
    void noticeRequested(const QString& message);

  private:
    void loadPage(HistoryPages::Request request);
    void applyFilter();
    void selectEntry();
    void renderPreview();
    void updateControls();
    void openSelection();
    void refreshManageIcon();
    QPointer<EngineAdapter> adapter_;
    HistoryModel* model_;
    QTableView* table_;
    QPlainTextEdit* preview_;
    QLabel* status_;
    design::Text *page_, *previewStatus_;
    QAction *record_, *refresh_;
    QToolButton* manage_ = nullptr;
    QLineEdit* search_;
    QComboBox* statusFilter_;
    design::Button *clear_, *previous_, *next_, *open_;
    design::Button *previewPrevious_, *previewNext_;
    design::StatusLine* footer_ = nullptr;
    design::Text* placeholder_ = nullptr;
    HistoryPolicy policy_;
    quint64 listToken_ = 0, policyToken_ = 0, clearToken_ = 0, profilesToken_ = 0;
    HistoryPages pages_;
    quint32 previewPart_ = 0;
    bool havePolicy_ = false;
    QString statusText_;
    bool failed_ = false;
};
}
