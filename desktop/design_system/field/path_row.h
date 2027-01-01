#pragma once

#include <QWidget>
#include <functional>

class QLineEdit;

namespace choscordb::design {
class Button;
class FieldValidation;

class PathRow final : public QWidget {
  public:
    explicit PathRow(QLineEdit* field, QWidget* parent = nullptr);
    [[nodiscard]] Button* browse() const { return browse_; }
    [[nodiscard]] FieldValidation* validation() const { return validation_; }
    void reviewBeforeAccept(std::function<void()> review);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    QLineEdit* field_;
    FieldValidation* validation_;
    Button* browse_;
    std::function<void()> review_;
};
}
