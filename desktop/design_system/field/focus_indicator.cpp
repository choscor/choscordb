#include "design_system/field/focus_indicator.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/theme.h"
#include <QApplication>
#include <QComboBox>
#include <QPainter>
#include <QPushButton>
#include <QStyleOption>

namespace choscordb::design {
namespace {
QColor ringColor(const QStyleOption* option, const QWidget* widget) {
    return widget ? resolvedThemeForWidget(*widget).colors.brand
                  : option->palette.color(QPalette::Dark);
}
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
                         if (!old || !area->isAncestorOf(old) ||
                             (old->isEnabled() && old->isVisible()))
                             return;
                         if (auto* next = target(); next && next->isVisible())
                             next->setFocus();
                     });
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
