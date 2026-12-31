#pragma once

#include "design_system/dialog_shell/dialog_shell.h"

class QPlainTextEdit;

namespace choscordb::design {

struct TextDetails final {
    QString objectPrefix;
    QString title;
    QString dismissName;
    QString textName;
    QString text;
};

class TextDetailsDialog final : public DialogShell {
  public:
    TextDetailsDialog(const TextDetails& details, QWidget* parent);
    void showText(const QString& text);

  private:
    QPlainTextEdit* text_;
};

}
