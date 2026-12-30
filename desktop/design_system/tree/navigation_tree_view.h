#pragma once

#include <QPersistentModelIndex>
#include <QRectF>
#include <QStyleOptionViewItem>
#include <QTreeView>
#include <QTreeWidget>

namespace choscordb::design {

namespace detail {
class NavigationRows {
  public:
    explicit NavigationRows(QTreeView& tree);
    void hover(const QPoint& position);
    void refreshHover();
    void leave();
    QRectF highlightRect(int top, int height) const;
    QStyleOptionViewItem paintRow(QPainter* painter, const QStyleOptionViewItem& option,
                                  const QModelIndex& index) const;
    void paintBranch(QPainter* painter, const QRect& rect, const QModelIndex& index) const;

  private:
    void updateRow(const QModelIndex& index);
    bool selected(const QModelIndex& index) const;
    void paintHighlight(QPainter* painter, int top, int height, bool selected, bool hovered,
                        bool outline) const;
    QTreeView& tree_;
    QPoint hoveredPosition_{-1, -1};
    QPersistentModelIndex hoveredIndex_;
};
}

class NavigationTreeView final : public QTreeView {
  public:
    explicit NavigationTreeView(QWidget* parent = nullptr);

  protected:
    void mouseMoveEvent(QMouseEvent* event) override;
    void scrollContentsBy(int dx, int dy) override;
    bool viewportEvent(QEvent* event) override;
    void drawRow(QPainter* painter, const QStyleOptionViewItem& option,
                 const QModelIndex& index) const override;
    void drawBranches(QPainter* painter, const QRect& rect,
                      const QModelIndex& index) const override;

  private:
    detail::NavigationRows rows_;
};

class NavigationTreeWidget : public QTreeWidget {
  public:
    explicit NavigationTreeWidget(QWidget* parent = nullptr);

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
    detail::NavigationRows rows_;
};

}
