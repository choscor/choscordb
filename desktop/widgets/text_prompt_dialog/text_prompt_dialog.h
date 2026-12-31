#pragma once
#include "design_system/dialog_shell/dialog_shell.h"
#include <functional>

class QCheckBox;
class QLineEdit;
namespace choscordb {
namespace design {
class Button;
class FieldValidation;
}
struct TextPrompt {
    QString objectName, title, description, label, text, accept;
    bool secret = false;
    QString option = {};
};
class TextPromptDialog final : public DialogShell {
    Q_OBJECT
  public:
    using Work = std::function<QString(const QString&)>;
    TextPromptDialog(const TextPrompt& prompt, Work work, QWidget* parent = nullptr);

  signals:
    void applied(const QString& text, bool option);

  protected:
    void closeEvent(QCloseEvent* event) override;
    void reject() override;

  private:
    void submit();
    void setBusy(bool busy);
    Work work_;
    QLineEdit* field_;
    QCheckBox* option_ = nullptr;
    design::FieldValidation* validation_ = nullptr;
    design::Button* cancel_ = nullptr;
    design::Button* accept_ = nullptr;
    bool busy_ = false;
};
}
