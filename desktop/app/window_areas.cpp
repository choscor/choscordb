#include "app/window_areas.h"

#include <QApplication>
#include <QLayout>
#include <QWidget>

namespace choscordb {
namespace {
bool takesFocus(const QWidget* widget) {
    return widget && widget->isVisible() && widget->isEnabled() && !widget->focusProxy() &&
           widget->focusPolicy() & Qt::TabFocus;
}
bool contains(const QWidget& area, const QWidget* widget) {
    return widget && (widget == &area || area.isAncestorOf(widget));
}
QWidget* entryOf(QWidget& area) {
    if (!area.isVisible())
        return nullptr;
    if (auto* last = area.focusWidget(); takesFocus(last))
        return last;
    auto* candidate = &area;
    do {
        if (contains(area, candidate) && takesFocus(candidate))
            return candidate;
        candidate = candidate->nextInFocusChain();
    } while (candidate != &area);
    return nullptr;
}
}

void appendAreasOf(QList<QWidget*>& areas, const QWidget& container) {
    const auto* layout = container.layout();
    for (int index = 0; layout && index < layout->count(); ++index)
        if (auto* widget = layout->itemAt(index)->widget())
            areas.append(widget);
}

QWidget* orderTabsAfter(QWidget* previous, const QWidget& container) {
    QList<QWidget*> stops;
    for (auto* widget = container.nextInFocusChain(); widget != &container;
         widget = widget->nextInFocusChain())
        if (container.isAncestorOf(widget) && !widget->focusProxy() &&
            widget->focusPolicy() & Qt::TabFocus)
            stops.append(widget);
    for (auto* stop : stops) {
        QWidget::setTabOrder(previous, stop);
        previous = stop;
    }
    return previous;
}

bool focusNextArea(const QList<QWidget*>& areas, int step) {
    const auto* focused = QApplication::focusWidget();
    const auto count = areas.size();
    qsizetype current = step > 0 ? -1 : count;
    for (qsizetype index = 0; index < count; ++index)
        if (contains(*areas[index], focused))
            current = index;
    for (qsizetype offset = 1; offset <= count; ++offset) {
        const auto index = ((current + step * offset) % count + count) % count;
        if (auto* entry = entryOf(*areas[index]); entry && !contains(*areas[index], focused)) {
            entry->setFocus(Qt::ShortcutFocusReason);
            return true;
        }
    }
    return false;
}
}
