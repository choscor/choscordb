#include "design_system/tabs/tab_indicator.h"
#include "design_system/icons.h"
#include "design_system/metrics/metrics.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/theme.h"
#include <QPainter>
#include <QStyleOption>
#include <QTabBar>
#include <QWidget>

namespace choscordb::design::detail {
bool drawTabIndicator(QStyle::PrimitiveElement element, const QStyleOption* option,
                      QPainter* painter, const QWidget* widget) {
    if ((element == QStyle::PE_IndicatorTabTearLeft ||
         element == QStyle::PE_IndicatorTabTearRight) &&
        widget && widget->property("designTabVariant").toString() == "document")
        return true;
    if (element == QStyle::PE_IndicatorTabClose) {
        painter->save();
        painter->setRenderHint(QPainter::Antialiasing);
        const auto colors = widget ? resolvedThemeForWidget(*widget).colors
                                   : resolveColors(ResolvedAppearance::Light);
        const bool enabled = option->state.testFlag(QStyle::State_Enabled);
        const bool pressed = enabled && option->state.testFlag(QStyle::State_Sunken);
        const bool hover = enabled && option->state.testFlag(QStyle::State_Raised);
        const auto rounding = radius(Radius::Small);
        if (pressed || hover) {
            painter->setPen(Qt::NoPen);
            painter->setBrush(colors.tint);
            painter->drawRoundedRect(QRectF(option->rect), rounding, rounding);
        }
        const auto color = !enabled           ? colors.textInactive
                           : hover || pressed ? colors.textDefault
                                              : colors.textSubtle;
        const int icon = dimension(Dimension::IconSmall);
        const auto mark = QRect(QPoint(), QSize(icon, icon));
        themedIcon(Icon::Close, color, icon)
            .paint(painter, mark.translated(option->rect.center() - mark.center()));
        painter->restore();
        return true;
    }
    return false;
}

bool paintsSegmentOutline(const QWidget* widget) {
    const auto* bar = qobject_cast<const QTabBar*>(widget);
    return bar && bar->currentIndex() >= 0 &&
           bar->property("designTabVariant").toString() != QLatin1String("document");
}

void paintSegmentOutline(QWidget& widget) {
    const auto& bar = static_cast<const QTabBar&>(widget);
    const int current = bar.currentIndex();
    const int margin = spacing(Spacing::Half);
    const auto segment = bar.tabRect(current).adjusted(
        current == 0 ? margin : 0, margin, current == bar.count() - 1 ? -margin : 0, -margin);
    QPainter painter(&widget);
    painter.setRenderHint(QPainter::Antialiasing);
    const auto frame = pixelFrame(painter, segment);
    painter.setPen(QPen(resolvedThemeForWidget(widget).colors.line, frame.line));
    painter.setBrush(Qt::NoBrush);
    const qreal rounding = radius(Radius::Medium) - frame.line / 2;
    painter.drawRoundedRect(frame.center(), rounding, rounding);
}
}
