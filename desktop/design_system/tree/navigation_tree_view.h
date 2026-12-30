#pragma once

#include <QPersistentModelIndex>
#include <QRectF>
#include <QTreeView>
#include <QTreeWidget>

namespace choscordb::design {

template <class Tree> class NavigationTree : public Tree {
  public:
    explicit NavigationTree(QWidget* parent = nullptr);

  protected:
    QRectF highlightRect(int top, int height) const;
    void mouseMoveEvent(QMouseEvent* event) override;
    void scrollContentsBy(int dx, int dy) override;
    bool viewportEvent(QEvent* event) override;
    void drawRow(QPainter* painter, const QStyleOptionViewItem& option,
                 const QModelIndex& index) const override;
    void drawBranches(QPainter* painter, const QRect& rect,
                      const QModelIndex& index) const override;

  private:
    void updateHoveredIndex();
    void updateRow(const QModelIndex& index);
    void paintHighlight(QPainter* painter, int top, int height, bool selected, bool hovered,
                        bool outline) const;
    QPoint hoveredPosition_{-1, -1};
    QPersistentModelIndex hoveredIndex_;
};

extern template class NavigationTree<QTreeView>;
extern template class NavigationTree<QTreeWidget>;

class NavigationTreeView final : public NavigationTree<QTreeView> {
  public:
    using NavigationTree::NavigationTree;
};

}
