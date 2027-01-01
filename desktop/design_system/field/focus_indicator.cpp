#include "design_system/field/focus_indicator.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/theme.h"
#include <QApplication>
#include <QComboBox>
#include <QDialog>
#include <QEvent>
#include <QPainter>
#include <QPointer>
#include <QPushButton>
#include <QStyleOption>

namespace choscordb::design {
namespace {
QColor ringColor(const QStyleOption* option, const QWidget* widget) {
    return widget ? resolvedThemeForWidget(*widget).colors.brand
                  : option->palette.color(QPalette::Dark);
}
bool coveredByDialog(const QWidget& area) {
    const auto* dialog = DialogPresentation::activeDialog(area.window());
    return dialog && dialog != &area && !dialog->isAncestorOf(&area);
}
bool lostByControlIn(const QWidget& area, const QWidget* old) {
    return old && area.isAncestorOf(old) && !(old->isEnabled() && old->isVisible()) &&
           !coveredByDialog(area);
}
class FocusReturn final : public QObject {
  public:
    FocusReturn(QWidget* area, QWidget* holder) : QObject(area), holder_(holder) {
        connect(qApp, &QApplication::focusChanged, this, [this, area](QWidget* old, QWidget*) {
            if (old == holder_)
                forget();
            else if (lostByControlIn(*area, old))
                hold(old);
        });
    }

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override {
        if (watched == control_ &&
            (event->type() == QEvent::EnabledChange || event->type() == QEvent::Show) &&
            control_->isEnabled() && control_->isVisible()) {
            const auto control = control_;
            forget();
            if (holder_ && holder_->window()->focusWidget() == holder_)
                control->setFocus();
        }
        return QObject::eventFilter(watched, event);
    }

  private:
    void hold(QWidget* control) {
        if (!holder_ || !holder_->isVisible())
            return;
        forget();
        holder_->setFocus();
        control_ = control;
        control_->installEventFilter(this);
    }
    void forget() {
        if (control_)
            control_->removeEventFilter(this);
        control_.clear();
    }
    QPointer<QWidget> holder_;
    QPointer<QWidget> control_;
};
}
bool showsKeyboardFocus(const QStyleOption& option, const QWidget* widget) {
    return widget ? widget->window()->testAttribute(Qt::WA_KeyboardFocusChange)
                  : option.state.testFlag(QStyle::State_KeyboardFocusChange);
}
void paintRowFocusRing(QPainter& painter, const QStyleOption& option, const QWidget* widget,
                       const QRectF& bounds, qreal cornerRadius) {
    if (!option.state.testFlag(QStyle::State_HasFocus) || !showsKeyboardFocus(option, widget))
        return;
    const auto ring = pixelFrame(painter, bounds, focusSpec().ringWidth);
    painter.save();
    painter.setPen(QPen(ringColor(&option, widget), ring.line));
    painter.setBrush(Qt::NoBrush);
    painter.drawRoundedRect(ring.center(), cornerRadius, cornerRadius);
    painter.restore();
}
void moveLostFocus(QWidget* area, std::function<QWidget*()> target) {
    QObject::connect(qApp, &QApplication::focusChanged, area,
                     [area, target = std::move(target)](QWidget* old, QWidget*) {
                         if (!lostByControlIn(*area, old))
                             return;
                         if (auto* next = target(); next && next->isVisible())
                             next->setFocus();
                     });
}
void returnLostFocus(QWidget* area, QWidget* holder) {
    new FocusReturn(area, holder);
}
}

namespace choscordb::design::detail {
bool drawFocusIndicator(QStyle::PrimitiveElement element, const QStyleOption* option,
                        QPainter* painter, const QWidget* widget) {
    if (element == QStyle::PE_FrameFocusRect) {
        if (!qobject_cast<const QComboBox*>(widget) && showsKeyboardFocus(*option, widget)) {
            painter->save();
            painter->setRenderHint(QPainter::Antialiasing);
            auto color = ringColor(option, widget);
            if (const auto* button = qobject_cast<const QPushButton*>(widget)) {
                const auto variant = button->property("variant").toString();
                const bool primary = variant == QLatin1String("default") ||
                                     (variant != QLatin1String("outline") &&
                                      variant != QLatin1String("destructive") &&
                                      (button->isDefault() || button->isChecked() ||
                                       button->property("primary").toBool()));
                if (primary)
                    color = resolvedThemeForWidget(*button).colors.white;
            }
            const auto ring = pixelFrame(*painter, option->rect, focusSpec().ringWidth);
            painter->setPen(QPen(color, ring.line));
            painter->setBrush(Qt::NoBrush);
            painter->drawRoundedRect(ring.center(), radius(Radius::Medium), radius(Radius::Medium));
            painter->restore();
        }
        return true;
    }
    return false;
}

}
