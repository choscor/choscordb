#include "design_system/tree/tree_indicator.h"
#include "design_system/control_glyphs/arrow_indicator.h"
#include "design_system/theme.h"
#include <QPainter>
#include <QStyleOption>
#include <QWidget>

namespace choscordb::design::detail {
bool drawTreeIndicator(QStyle::PrimitiveElement element, const QStyleOption* option,
                       QPainter* painter, const QWidget* widget) {
    if (element == QStyle::PE_IndicatorBranch) {
        if (option->state.testFlag(QStyle::State_Children)) {
            const auto arrow =
                option->state.testFlag(QStyle::State_Open)
                    ? QStyle::PE_IndicatorArrowDown
                    : (option->direction == Qt::RightToLeft ? QStyle::PE_IndicatorArrowLeft
                                                            : QStyle::PE_IndicatorArrowRight);
            QStyleOption branch(*option);
            if (widget && widget->property("designNavigationTree").toBool())
                branch.palette.setColor(QPalette::ButtonText,
                                        resolvedThemeForWidget(*widget).colors.textSubtle);
            drawArrowIndicator(arrow, &branch, painter, widget);
        }
        return true;
    }
    if (element == QStyle::PE_IndicatorItemViewItemDrop) {
        if (!widget || option->rect.isEmpty())
            return true;
        painter->save();
        painter->setPen(QPen(resolvedThemeForWidget(*widget).colors.brand));
        painter->setBrush(Qt::NoBrush);
        if (widget->property("designNavigationTree").toBool()) {
            const int rounding = radius(Radius::Large);
            painter->setRenderHint(QPainter::Antialiasing);
            painter->drawRoundedRect(QRectF(option->rect).adjusted(0.5, 0.5, -0.5, -0.5), rounding,
                                     rounding);
        } else {
            painter->drawRect(option->rect.adjusted(0, 0, -1, -1));
        }
        painter->restore();
        return true;
    }
    return false;
}

}
