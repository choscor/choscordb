#include "design_system/tree/navigation_tree_view.h"
#include "design_system/theme.h"
#include <QItemSelectionModel>
#include <QMouseEvent>
#include <QPainter>

namespace choscordb::design {

template <class Tree> NavigationTree<Tree>::NavigationTree(QWidget* parent) : Tree(parent) {
    this->setProperty("designSurface", "sidebar");
    this->setProperty("designNavigationTree", true);
    this->setMouseTracking(true);
}

template <class Tree> void NavigationTree<Tree>::mouseMoveEvent(QMouseEvent* event) {
    hoveredPosition_ = event->position().toPoint();
    updateHoveredIndex();
    Tree::mouseMoveEvent(event);
}

template <class Tree> void NavigationTree<Tree>::scrollContentsBy(int dx, int dy) {
    Tree::scrollContentsBy(dx, dy);
    updateHoveredIndex();
}

template <class Tree> void NavigationTree<Tree>::updateHoveredIndex() {
    const QModelIndex hovered =
        hoveredPosition_.x() >= 0 ? this->indexAt(hoveredPosition_) : QModelIndex{};
    if (hoveredIndex_ != hovered) {
        updateRow(hoveredIndex_);
        hoveredIndex_ = hovered;
        updateRow(hoveredIndex_);
    }
}

template <class Tree> void NavigationTree<Tree>::updateRow(const QModelIndex& index) {
    const QRect item = index.isValid() ? this->visualRect(index) : QRect{};
    if (item.isValid())
        this->viewport()->update(QRect(0, item.top(), this->viewport()->width(), item.height()));
}

template <class Tree> bool NavigationTree<Tree>::viewportEvent(QEvent* event) {
    if (event->type() == QEvent::Leave) {
        hoveredPosition_ = {-1, -1};
        if (hoveredIndex_.isValid()) {
            updateRow(hoveredIndex_);
            hoveredIndex_ = QModelIndex{};
        }
    }
    return Tree::viewportEvent(event);
}

template <class Tree> QRectF NavigationTree<Tree>::highlightRect(int top, int height) const {
    const qreal gap = layoutMetrics().navigationHighlightGap;
    return {0, top + gap / 2, qreal(this->viewport()->width() - spacing(Spacing::One)),
            height - gap};
}

template <class Tree>
void NavigationTree<Tree>::paintHighlight(QPainter* painter, int top, int height, bool selected,
                                          bool hovered, bool outline) const {
    const auto theme = resolvedThemeForWidget(*this);
    const auto& colors = theme.colors;
    const int rounding = radius(Radius::Large);
    const auto highlight = highlightRect(top, height);
    painter->save();
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setPen(outline && theme.forcedContrast && selected
                        ? QPen(colors.brand, focusSpec().ringWidth)
                        : QPen(Qt::NoPen));
    const auto base = selected ? colors.tint : colors.elevated;
    painter->setBrush(hovered ? composite(colors.tint, base) : base);
    painter->drawRoundedRect(highlight, rounding, rounding);
    painter->restore();
}

template <class Tree>
void NavigationTree<Tree>::drawRow(QPainter* painter, const QStyleOptionViewItem& option,
                                   const QModelIndex& index) const {
    const bool selected = this->selectionModel() && this->selectionModel()->isSelected(index);
    const bool hovered = hoveredIndex_ == index;
    if (!selected && !hovered) {
        Tree::drawRow(painter, option, index);
        return;
    }
    paintHighlight(painter, option.rect.top(), option.rect.height(), selected, hovered, true);
    QStyleOptionViewItem unselected(option);
    unselected.state &= ~(QStyle::State_Selected | QStyle::State_MouseOver);
    Tree::drawRow(painter, unselected, index);
}

template <class Tree>
void NavigationTree<Tree>::drawBranches(QPainter* painter, const QRect& rect,
                                        const QModelIndex& index) const {
    const bool selected = this->selectionModel() && this->selectionModel()->isSelected(index);
    const bool hovered = hoveredIndex_ == index;
    if (selected || hovered) {
        painter->save();
        painter->setClipRect(rect);
        paintHighlight(painter, rect.top(), rect.height(), selected, hovered, false);
        painter->restore();
    }
    Tree::drawBranches(painter, rect, index);
}

template class NavigationTree<QTreeView>;
template class NavigationTree<QTreeWidget>;

}
