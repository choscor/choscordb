#pragma once
#include "bridge/engine_adapter.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include <QByteArray>
#include <QPointer>
#include <optional>

class QLabel;
class QTableView;
namespace choscordb {
namespace design {
class Button;
class StatusLine;
}
class EngineAdapter;
class ValuePreviewModel;
struct BridgeEvent;
class ValueDetailDialog final : public DialogShell {
    Q_OBJECT
  public:
    explicit ValueDetailDialog(EngineAdapter* adapter, QWidget* parent = nullptr);
    ~ValueDetailDialog() override;
    void openValue(quint64 query, quint64 handle, const QString& type = {},
                   std::optional<quint64> length = std::nullopt);
    QString openInlineValue(QByteArray bytes, const QString& type, bool binary);
    void clearValue();

  protected:
    void closeEvent(QCloseEvent* event) override;
    void reject() override;

  private:
    void configureTable();
    void request(quint64 offset, quint32 maxBytes = EngineAdapter::valueChunkBytes());
    void previousChunk();
    void sizeVisibleColumns();
    void handleEvent(const BridgeEvent& event);
    void dropChunk();
    void fail(const QString& error);
    void updateActions();
    void startPreview();
    void requestPreviewChunk();
    void handlePreviewChunk(const BridgeEvent& event);
    void finishPreview(const QByteArray& bytes, bool binary);
    QPointer<EngineAdapter> adapter_;
    ValuePreviewModel* model_;
    QTableView* table_;
    QLabel* status_;
    design::StatusLine* statusLine_;
    design::Button* retry_ = nullptr;
    design::Button* previous_ = nullptr;
    design::Button* next_ = nullptr;
    design::Button* preview_ = nullptr;
    QString type_;
    bool previewing_ = false;
    QByteArray previewBytes_;
    quint64 previewOffset_ = 0;
    std::optional<quint64> query_;
    QByteArray inlineBytes_;
    bool inlineMode_ = false;
    bool inlineBinary_ = false;
    quint64 handle_ = 0;
    quint64 offset_ = 0;
    quint64 total_ = 0;
    quint64 nextOffset_ = 0;
    quint64 windowBytes_ = EngineAdapter::valueChunkBytes();
    bool loading_ = false;
    bool hasChunk_ = false;
    std::optional<quint64> lease_;
    std::optional<quint64> alignmentTarget_;
};
}
