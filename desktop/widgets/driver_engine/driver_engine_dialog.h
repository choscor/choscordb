#pragma once
#include "design_system/dialog_shell/dialog_shell.h"

namespace choscordb {
class DriverEngineStatus;
class EngineAdapter;
namespace design {
class Button;
}
class DriverEngineDialog final : public DialogShell {
    Q_OBJECT
  public:
    DriverEngineDialog(EngineAdapter* adapter, const QString& driver, const QString& title,
                       const QString& description, QWidget* parent = nullptr);
    void reject() override;

  private:
    void sync();
    DriverEngineStatus* status_ = nullptr;
    design::Button* download_ = nullptr;
};
}
