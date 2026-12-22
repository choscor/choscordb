#pragma once

#include <QWidget>

class QLineEdit;

namespace choscordb::design {
class Button;
class FieldValidation;

class PathRow final : public QWidget {
  public:
    explicit PathRow(QLineEdit* field, QWidget* parent = nullptr);
    [[nodiscard]] Button* browse() const { return browse_; }
    [[nodiscard]] FieldValidation* validation() const { return validation_; }

  private:
    FieldValidation* validation_;
    Button* browse_;
};
}
