#include "design_system/wrap_layout/wrap_layout.h"
#include <QStyle>
#include <QWidget>
#include <utility>

namespace choscordb::design {
WrapLayout::WrapLayout(QWidget* parent) : QLayout(parent) {}

WrapLayout::~WrapLayout() {
    qDeleteAll(items_);
}

void WrapLayout::addItem(QLayoutItem* item) {
    items_.append(item);
    invalidate();
}

int WrapLayout::count() const {
    return int(items_.size());
}

QLayoutItem* WrapLayout::itemAt(int index) const {
    return items_.value(index);
}

QLayoutItem* WrapLayout::takeAt(int index) {
    if (index < 0 || index >= items_.size())
        return nullptr;
    auto* item = items_.takeAt(index);
    invalidate();
    return item;
}

Qt::Orientations WrapLayout::expandingDirections() const {
    return {};
}

QSize WrapLayout::minimumSize() const {
    QSize size;
    for (const auto* item : items_)
        size = size.expandedTo(item->minimumSize());
    size = size.grownBy(contentsMargins());
    return {size.width(), qMax(size.height(), wrappedHeight())};
}

QSize WrapLayout::sizeHint() const {
    int width = 0;
    for (const auto* item : items_)
        width += item->sizeHint().width() + (width > 0 ? spacing() : 0);
    const auto margins = contentsMargins();
    return {width + margins.left() + margins.right(), minimumSize().height()};
}

void WrapLayout::setGeometry(const QRect& rect) {
    QLayout::setGeometry(rect);
    arrange(rect, true);
    if (std::exchange(width_, rect.width()) != rect.width())
        update();
}

int WrapLayout::wrappedHeight() const {
    return width_ > 0 ? arrange(QRect(0, 0, width_, 0), false) : 0;
}

int WrapLayout::arrange(const QRect& rect, bool apply) const {
    const auto margins = contentsMargins();
    const auto area = rect.marginsRemoved(margins);
    const auto direction = parentWidget() ? parentWidget()->layoutDirection() : Qt::LeftToRight;
    int x = area.x();
    int y = area.y();
    int rowHeight = 0;
    for (auto* item : items_) {
        auto hint = item->sizeHint();
        hint.setWidth(qMin(hint.width(), area.width()));
        if (rowHeight > 0 && x + hint.width() > area.x() + area.width()) {
            x = area.x();
            y += rowHeight + spacing();
            rowHeight = 0;
        }
        if (apply)
            item->setGeometry(QStyle::visualRect(direction, area, QRect(QPoint(x, y), hint)));
        x += hint.width() + spacing();
        rowHeight = qMax(rowHeight, hint.height());
    }
    return y + rowHeight - rect.y() + margins.bottom();
}
}
