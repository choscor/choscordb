#include "design_system/tree/navigation_tree_view.h"
#include "design_system/theme.h"
#include <QItemSelectionModel>
#include <QMouseEvent>
#include <QPainter>

namespace choscordb::design {
namespace detail {

NavigationRows::NavigationRows(QTreeView& tree) : tree_(tree) {
    tree_.setProperty("designSurface", "sidebar");
    tree_.setProperty("designNavigationTree", true);
    tree_.setMouseTracking(true);
}

void NavigationRows::hover(const QPoint& position) {
    hoveredPosition_ = position;
    refreshHover();
}

void NavigationRows::refreshHover() {
    const QModelIndex hovered =
        hoveredPosition_.x() >= 0 ? tree_.indexAt(hoveredPosition_) : QModelIndex{};
    if (hoveredIndex_ != hovered) {
        updateRow(hoveredIndex_);
        hoveredIndex_ = hovered;
        updateRow(hoveredIndex_);
    }
}

void NavigationRows::leave() {
    hover({-1, -1});
}

void NavigationRows::updateRow(const QModelIndex& index) {
    const QRect item = index.isValid() ? tree_.visualRect(index) : QRect{};
    if (item.isValid())
        tree_.viewport()->update(QRect(0, item.top(), tree_.viewport()->width(), item.height()));
}

bool NavigationRows::selected(const QModelIndex& index) const {
    return tree_.selectionModel() && tree_.selectionModel()->isSelected(index);
}

QRectF NavigationRows::highlightRect(int top, int height) const {
    const qreal gap = layoutMetrics().navigationHighlightGap;
    return {0, top + gap / 2, qreal(tree_.viewport()->width() - spacing(Spacing::One)),
            height - gap};
}

void NavigationRows::paintHighlight(QPainter* painter, int top, int height, bool selected,
                                    bool hovered, bool outline) const {
    const auto theme = resolvedThemeForWidget(tree_);
    const auto& colors = theme.colors;
    const int rounding = radius(Radius::Large);
    painter->save();
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setPen(outline && theme.forcedContrast && selected
                        ? QPen(colors.brand, focusSpec().ringWidth)
                        : QPen(Qt::NoPen));
    const auto base = selected ? colors.tint : colors.elevated;
    painter->setBrush(hovered ? composite(colors.tint, base) : base);
    painter->drawRoundedRect(highlightRect(top, height), rounding, rounding);
    painter->restore();
}

QStyleOptionViewItem NavigationRows::paintRow(QPainter* painter, const QStyleOptionViewItem& option,
                                              const QModelIndex& index) const {
    const bool isSelected = selected(index);
    const bool hovered = hoveredIndex_ == index;
    QStyleOptionViewItem row(option);
    if (isSelected || hovered) {
        paintHighlight(painter, option.rect.top(), option.rect.height(), isSelected, hovered, true);
        row.state &= ~(QStyle::State_Selected | QStyle::State_MouseOver);
    }
    return row;
}

void NavigationRows::paintBranch(QPainter* painter, const QRect& rect,
                                 const QModelIndex& index) const {
    const bool isSelected = selected(index);
    const bool hovered = hoveredIndex_ == index;
    if (!isSelected && !hovered)
        return;
    painter->save();
    painter->setClipRect(rect);
    paintHighlight(painter, rect.top(), rect.height(), isSelected, hovered, false);
    painter->restore();
}

}

NavigationTreeView::NavigationTreeView(QWidget* parent) : QTreeView(parent), rows_(*this) {}

void NavigationTreeView::mouseMoveEvent(QMouseEvent* event) {
    rows_.hover(event->position().toPoint());
    QTreeView::mouseMoveEvent(event);
}

void NavigationTreeView::scrollContentsBy(int dx, int dy) {
    QTreeView::scrollContentsBy(dx, dy);
    rows_.refreshHover();
}

bool NavigationTreeView::viewportEvent(QEvent* event) {
    if (event->type() == QEvent::Leave)
        rows_.leave();
    return QTreeView::viewportEvent(event);
}

void NavigationTreeView::drawRow(QPainter* painter, const QStyleOptionViewItem& option,
                                 const QModelIndex& index) const {
    QTreeView::drawRow(painter, rows_.paintRow(painter, option, index), index);
}

void NavigationTreeView::drawBranches(QPainter* painter, const QRect& rect,
                                      const QModelIndex& index) const {
    rows_.paintBranch(painter, rect, index);
    QTreeView::drawBranches(painter, rect, index);
}

NavigationTreeWidget::NavigationTreeWidget(QWidget* parent) : QTreeWidget(parent), rows_(*this) {}

void NavigationTreeWidget::mouseMoveEvent(QMouseEvent* event) {
    rows_.hover(event->position().toPoint());
    QTreeWidget::mouseMoveEvent(event);
}

void NavigationTreeWidget::scrollContentsBy(int dx, int dy) {
    QTreeWidget::scrollContentsBy(dx, dy);
    rows_.refreshHover();
}

bool NavigationTreeWidget::viewportEvent(QEvent* event) {
    if (event->type() == QEvent::Leave)
        rows_.leave();
    return QTreeWidget::viewportEvent(event);
}

void NavigationTreeWidget::drawRow(QPainter* painter, const QStyleOptionViewItem& option,
                                   const QModelIndex& index) const {
    QTreeWidget::drawRow(painter, rows_.paintRow(painter, option, index), index);
}

void NavigationTreeWidget::drawBranches(QPainter* painter, const QRect& rect,
                                        const QModelIndex& index) const {
    rows_.paintBranch(painter, rect, index);
    QTreeWidget::drawBranches(painter, rect, index);
}

QRectF NavigationTreeWidget::highlightRect(int top, int height) const {
    return rows_.highlightRect(top, height);
}

}
