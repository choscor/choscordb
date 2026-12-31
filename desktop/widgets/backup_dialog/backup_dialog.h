#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/transfer_dialog/transfer_dialog.h"

class QCheckBox;
class QFormLayout;
class QLineEdit;
class QPlainTextEdit;
namespace choscordb {
namespace design {
class Button;
class FieldValidation;
}
struct BridgeEvent;
struct BackupTarget {
    quint64 connection = 0;
    QString driver;
    QString safety;
    QString name;
    bool restore = false;
    QString toolFolder;
};
class BackupDialog final : public TransferDialog {
    Q_OBJECT
  public:
    BackupDialog(EngineAdapter* adapter, BackupTarget target, QWidget* parent = nullptr);

  signals:
    void toolFolderChosen(const QString& folder);
    void restoreEnded(quint64 connection);

  private:
    void addOptions(QFormLayout* form, QWidget* body);
    void connectPaths(const QString& title);
    Presentation presentation(ExportState state, const QString& detail) const override;
    QList<QWidget*> inputs() const override;
    BackupRequest request() const;
    void configureOutput();
    void start() override;
    void handleRunEvent(const QString& kind, const BridgeEvent& event) override;
    bool canStart() const override;
    void runEnded() override;
    BackupTarget target_;
    BackupForm form_;
    QLineEdit* path_;
    QLineEdit* toolFolder_;
    design::Button* browse_ = nullptr;
    design::Button* browseTools_ = nullptr;
    QList<QPair<QString, QCheckBox*>> options_;
    QPlainTextEdit* output_;
    design::FieldValidation* validation_ = nullptr;
    design::FieldValidation* toolValidation_ = nullptr;
};
}
