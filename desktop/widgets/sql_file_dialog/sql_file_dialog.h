#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/transfer_dialog/transfer_dialog.h"

class QComboBox;
class QLineEdit;
class QPlainTextEdit;
namespace choscordb {
namespace design {
class Button;
class FieldValidation;
}
struct BridgeEvent;
struct SqlFileTarget {
    quint64 connection = 0;
    QString driver;
    QString sqlMode;
    QString safety;
    QString name;
};
class SqlFileDialog final : public TransferDialog {
    Q_OBJECT
  public:
    SqlFileDialog(EngineAdapter* adapter, SqlFileTarget target, QWidget* parent = nullptr);
  signals:
    void sqlFileEnded(quint64 connection);

  private:
    Presentation presentation(ExportState state, const QString& detail) const override;
    QList<QWidget*> inputs() const override;
    RecoveryHint recovery() const override;
    void start() override;
    void handleRunEvent(const QString& kind, const BridgeEvent& event) override;
    SqlFileTarget target_;
    QLineEdit* path_;
    design::Button* browse_ = nullptr;
    QComboBox* mode_;
    QPlainTextEdit* errors_;
    design::FieldValidation* validation_ = nullptr;
};
}
