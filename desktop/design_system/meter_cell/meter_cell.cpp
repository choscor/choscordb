#include "design_system/meter_cell/meter_cell.h"

#include "design_system/metrics/metrics.h"
#include "design_system/theme.h"

#include <QPainter>
#include <QStyle>
#include <QStyleOptionViewItem>

namespace choscordb::design {
namespace {
int meterWidth() {
    return spacing(Spacing::Eight) * 2;
}
}

MeterCellDelegate::MeterCellDelegate(int shareRole, int highlightRole, QObject* parent)
    : QStyledItemDelegate(parent), shareRole_(shareRole), highlightRole_(highlightRole) {}

void MeterCellDelegate::paint(QPainter* painter, const QStyleOptionViewItem& option,
                              const QModelIndex& index) const {
    const auto share = index.data(shareRole_);
    if (!option.widget || !share.isValid()) {
        QStyledItemDelegate::paint(painter, option, index);
        return;
    }
    QStyleOptionViewItem item(option);
    initStyleOption(&item, index);
    const auto* style = option.widget->style();
    const auto colors = resolvedThemeForWidget(*option.widget).colors;
    const bool highlighted = index.data(highlightRole_).toBool();
    if (highlighted)
        item.font.setWeight(QFont::DemiBold);
    style->drawControl(QStyle::CE_ItemViewItem, &item, painter, option.widget);

    const QRect area = style->subElementRect(QStyle::SE_ItemViewItemText, &item, option.widget);
    const int height = spacing(Spacing::One);
    const int top = area.center().y() - height / 2 + 1;
    const QRectF track(area.left(), top, qMin(meterWidth(), area.width()), height);
    const auto fill = qBound(0.0, share.toDouble(), 1.0) * track.width();
    painter->save();
    painter->setClipRect(area);
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setPen(Qt::NoPen);
    const auto draw = [&](qreal width, const QColor& color) {
        painter->setBrush(color);
        painter->drawRoundedRect(QRectF(track.topLeft(), QSizeF(width, height)), height / 2.0,
                                 height / 2.0);
    };
    draw(track.width(), colors.fill);
    if (fill > 0)
        draw(qMax(fill, qreal(height)),
             statusToneColor(colors, highlighted ? StatusTone::Warning : StatusTone::Brand));
    painter->restore();
}

QSize MeterCellDelegate::sizeHint(const QStyleOptionViewItem& option,
                                  const QModelIndex& index) const {
    auto size = QStyledItemDelegate::sizeHint(option, index);
    if (index.data(shareRole_).isValid())
        size.rwidth() += meterWidth() + spacing(Spacing::Two);
    return size;
}
}
