#include "design_system/toolbar/bar_layout.h"

#include <QVBoxLayout>
#include <QWidget>

namespace choscordb::design {
namespace {
bool growsBelowLine(const QLayoutItem& item, int own) {
    return item.sizeHint().height() > own || item.hasHeightForWidth();
}
int firstLineHeight(const QLayoutItem& item) {
    const auto* widget = item.widget();
    const auto* layout = widget ? widget->layout() : nullptr;
    if (const auto* bar = dynamic_cast<const BarLayout*>(layout))
        return bar->lineHeight();
    if (const auto* column = qobject_cast<const QVBoxLayout*>(layout))
        for (int index = 0; index < column->count(); ++index)
            if (const auto* first = column->itemAt(index); !first->isEmpty())
                return firstLineHeight(*first);
    return item.sizeHint().height();
}
}

int BarLayout::lineHeight() const {
    int height = 0;
    for (int index = 0; index < count(); ++index)
        if (const auto* item = itemAt(index); !item->isEmpty())
            height = qMax(height, firstLineHeight(*item));
    return height;
}

int BarLayout::withOverhang(int height) const {
    const auto margins = contentsMargins();
    const int line = lineHeight();
    if (height <= line + margins.top() + margins.bottom())
        return height;
    int overhang = 0;
    for (int index = 0; index < count(); ++index) {
        const auto* item = itemAt(index);
        if (item->isEmpty())
            continue;
        const int own = firstLineHeight(*item);
        if (growsBelowLine(*item, own))
            overhang = qMax(overhang, (line - own) / 2);
    }
    return height + overhang;
}

QSize BarLayout::sizeHint() const {
    const auto size = QHBoxLayout::sizeHint();
    return {size.width(), withOverhang(size.height())};
}

QSize BarLayout::minimumSize() const {
    const auto size = QHBoxLayout::minimumSize();
    return {size.width(), withOverhang(size.height())};
}

int BarLayout::heightForWidth(int width) const {
    const int height = QHBoxLayout::heightForWidth(width);
    return height < 0 ? height : withOverhang(height);
}

int BarLayout::minimumHeightForWidth(int width) const {
    const int height = QHBoxLayout::minimumHeightForWidth(width);
    return height < 0 ? height : withOverhang(height);
}

void BarLayout::setGeometry(const QRect& rect) {
    QHBoxLayout::setGeometry(rect);
    const auto area = rect.marginsRemoved(contentsMargins());
    const int line = lineHeight();
    const int content = hasHeightForWidth() ? QHBoxLayout::heightForWidth(rect.width())
                                            : QHBoxLayout::sizeHint().height();
    if (content <= line + rect.height() - area.height())
        return;
    for (int index = 0; index < count(); ++index) {
        auto* item = itemAt(index);
        if (item->isEmpty())
            continue;
        const int own = firstLineHeight(*item);
        const auto columnArea = item->geometry();
        const bool grows = growsBelowLine(*item, own);
        const int offset = grows ? (line - own) / 2 : 0;
        const int height = grows ? area.height() - offset : line;
        item->setGeometry({columnArea.x(), area.top() + offset, columnArea.width(), height});
    }
}
}
