#include "design_system/field/field.h"
#include "design_system/control_style.h"
#include "design_system/metrics/metrics.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/theme.h"
#include <QAbstractItemView>
#include <QAbstractSpinBox>
#include <QApplication>
#include <QComboBox>
#include <QFocusEvent>
#include <QFocusFrame>
#include <QKeySequenceEdit>
#include <QLabel>
#include <QLineEdit>
#include <QPainter>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QStyle>
#include <QTabBar>
#include <QTextEdit>
#include <QToolButton>
#include <QVBoxLayout>

namespace choscordb::design {
namespace {
constexpr auto fieldSizeProperty = "fieldSize";
constexpr auto smallField = "small";
void storeFieldSize(QWidget& field, FieldSize size) {
    field.setProperty(fieldSizeProperty,
                      size == FieldSize::Small ? QVariant(QLatin1String(smallField)) : QVariant());
}
int fieldRadius(const QWidget& field) {
    return radius(fieldSize(field) == FieldSize::Small ? Radius::Medium : Radius::Large);
}
}
void setFieldSize(QLineEdit& field, FieldSize size) {
    storeFieldSize(field, size);
}
void setFieldSize(QComboBox& field, FieldSize size) {
    storeFieldSize(field, size);
}
FieldSize fieldSize(const QWidget& field) {
    return field.property(fieldSizeProperty).toString() == QLatin1String(smallField)
               ? FieldSize::Small
               : FieldSize::Default;
}

QLabel* createDescription(const QString& text, QWidget* parent) {
    return styleDescription(new QLabel(text, parent));
}

QLabel* styleDescription(QLabel* label) {
    label->setProperty("designRole", "description");
    label->setTextFormat(Qt::PlainText);
    label->setWordWrap(true);
    return label;
}

QLabel* createFieldError(QWidget* parent) {
    auto* label = new QLabel(parent);
    label->setProperty("state", "error");
    label->setProperty("designRole", "fieldError");
    label->setTextFormat(Qt::PlainText);
    label->setWordWrap(true);
    label->hide();
    return label;
}

void showFieldError(QLabel& label, const QString& message) {
    label.setText(message);
    label.setVisible(!message.isEmpty());
}

FieldValidation::FieldValidation(QWidget* control, QWidget* parent)
    : QWidget(parent), control_(control) {
    Q_ASSERT(control_);
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(spacing(Spacing::One));
    control_->setParent(this);
    errorLabel_ = createFieldError(this);
    setFocusProxy(control_);
    setProperty("originalAccessibleDescription", control_->accessibleDescription());
    layout->addWidget(control_);
    layout->addWidget(errorLabel_);
}

QString FieldValidation::error() const {
    return errorLabel_->text();
}

void FieldValidation::setError(const QString& message) {
    if (message == error() && control_->property("invalid").toBool() == !message.isEmpty())
        return;
    showFieldError(*errorLabel_, message);
    control_->setProperty("invalid", !message.isEmpty());
    const auto original = property("originalAccessibleDescription").toString();
    control_->setAccessibleDescription(message.isEmpty()    ? original
                                       : original.isEmpty() ? message
                                                            : original + ". " + message);
    control_->style()->unpolish(control_);
    control_->style()->polish(control_);
    control_->update();
}
}

namespace choscordb::design::detail {
class FieldFocusFrame final : public QFocusFrame {
  public:
    explicit FieldFocusFrame(QWidget* parent) : QFocusFrame(parent) {}

  protected:
    void paintEvent(QPaintEvent*) override {
        if (widget() == nullptr) {
            return;
        }
        QPainter painter(this);
        painter.setRenderHint(QPainter::Antialiasing);
        auto palette = widget()->window()->palette();
        auto color = widget()->property("invalid").toBool() ? palette.color(QPalette::BrightText)
                                                            : palette.color(QPalette::Dark);
        QVariant themeValue;
        for (auto* ancestor = widget(); ancestor; ancestor = ancestor->parentWidget()) {
            if (ancestor->property("designTheme").isValid()) {
                themeValue = ancestor->property("designTheme");
                break;
            }
        }
        if (!themeValue.isValid()) {
            themeValue = qApp->property("designTheme");
        }
        if (themeValue.canConvert<ResolvedTheme>()) {
            const auto theme = themeValue.value<ResolvedTheme>();
            color =
                widget()->property("invalid").toBool() ? theme.colors.danger : theme.colors.brand;
        }
        const auto field =
            widget()->rect().translated(widget()->mapTo(parentWidget(), QPoint()) - pos());
        const auto ring = pixelFrame(painter, field, focusSpec().ringWidth);
        painter.setPen(QPen(color, ring.line));
        painter.setBrush(Qt::NoBrush);
        const qreal rounding = fieldRadius(*widget()) + ring.line / 2;
        painter.drawRoundedRect(ring.around(), rounding, rounding);
    }
};
bool isField(const QWidget* widget) {
    return qobject_cast<const QLineEdit*>(widget) || qobject_cast<const QComboBox*>(widget) ||
           qobject_cast<const QAbstractSpinBox*>(widget) ||
           qobject_cast<const QPlainTextEdit*>(widget) || qobject_cast<const QTextEdit*>(widget) ||
           qobject_cast<const QKeySequenceEdit*>(widget);
}
bool paintsFieldOutline(const QWidget* widget) {
    if (!isField(widget) || qobject_cast<const QKeySequenceEdit*>(widget) ||
        dynamic_cast<const ControlStyle*>(widget->style()))
        return false;
    const auto* parent = widget->parentWidget();
    if (qobject_cast<const QComboBox*>(parent) || qobject_cast<const QAbstractSpinBox*>(parent))
        return false;
    return widget->style()->pixelMetric(QStyle::PM_DefaultFrameWidth, nullptr, widget) > 0;
}
QColor fieldOutlineColor(const QWidget& widget) {
    const auto colors = resolvedThemeForWidget(widget).colors;
    const auto* owner = isField(widget.parentWidget()) ? widget.parentWidget() : &widget;
    const auto* line = qobject_cast<const QLineEdit*>(&widget);
    if (!widget.isEnabled())
        return withOpacity(colors.line, 0.5);
    if (widget.property("invalid").toBool() || owner->property("invalid").toBool())
        return colors.danger;
    if (line && line->isReadOnly())
        return colors.hairline;
    if (widget.hasFocus())
        return withOpacity(colors.focus, 0.5);
    return colors.line;
}
void paintFieldOutline(QWidget& widget) {
    QPainter painter(&widget);
    painter.setRenderHint(QPainter::Antialiasing);
    const auto frame = pixelFrame(painter, widget.rect());
    painter.setPen(QPen(fieldOutlineColor(widget), frame.line));
    painter.setBrush(Qt::NoBrush);
    const qreal rounding = fieldRadius(widget) - frame.line / 2;
    painter.drawRoundedRect(frame.center(), rounding, rounding);
}
bool paintsOwnFocus(const QWidget* widget) {
    return widget->property("designButton").toBool() ||
           widget->property("designTabVariant").toString() == QLatin1String("document") ||
           widget->property("designNavigationTree").toBool();
}
bool takesFocusFrame(const QWidget* widget) {
    if (!widget || paintsOwnFocus(widget))
        return false;
    return isField(widget) || qobject_cast<const QPushButton*>(widget) ||
           qobject_cast<const QToolButton*>(widget) || qobject_cast<const QTabBar*>(widget) ||
           qobject_cast<const QAbstractItemView*>(widget);
}
void handleFieldFocusEvent(QWidget* field, QEvent* event, QPointer<QFocusFrame>& focusFrame_) {
    if (takesFocusFrame(field) && event->type() == QEvent::FocusIn) {
        const auto reason = static_cast<QFocusEvent*>(event)->reason();
        if (reason == Qt::TabFocusReason || reason == Qt::BacktabFocusReason ||
            reason == Qt::ShortcutFocusReason) {
            auto* target = isField(field->parentWidget()) ? field->parentWidget() : field;
            if (!focusFrame_) {
                focusFrame_ = new FieldFocusFrame(target);
            }
            focusFrame_->setWidget(target);
            focusFrame_->clearMask();
            focusFrame_->raise();
        }
    } else if (field && event->type() == QEvent::FocusOut && focusFrame_) {
        focusFrame_->setWidget(nullptr);
    }
}

}
