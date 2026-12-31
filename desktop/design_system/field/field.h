#pragma once

#include <QPointer>
#include <QWidget>
class QFocusFrame;
class QWidget;
class QEvent;
class QLabel;
class QComboBox;
class QLineEdit;

namespace choscordb::design {
enum class FieldSize { Small, Default };
void setFieldSize(QLineEdit& field, FieldSize size);
void setFieldSize(QComboBox& field, FieldSize size);
[[nodiscard]] FieldSize fieldSize(const QWidget& field);
class FieldValidation final : public QWidget {
  public:
    explicit FieldValidation(QWidget* control, QWidget* parent = nullptr);
    QWidget* control() const { return control_; }
    QString error() const;
    void setError(const QString& message);

  private:
    QWidget* control_;
    QLabel* errorLabel_ = nullptr;
};
QLabel* styleDescription(QLabel* label);
[[nodiscard]] QLabel* createDescription(const QString& text, QWidget* parent);
[[nodiscard]] QLabel* createFieldError(QWidget* parent);
void showFieldError(QLabel& label, const QString& message);
}

namespace choscordb::design::detail {
bool paintsFieldOutline(const QWidget* widget);
void paintFieldOutline(QWidget& widget);
void handleFieldFocusEvent(QWidget* widget, QEvent* event, QPointer<QFocusFrame>& focusFrame);
}
