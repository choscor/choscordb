#pragma once
#include "design_system/tree/navigation_tree_view.h"
#include <QPersistentModelIndex>
#include <optional>

namespace choscordb {
class FolderTree : public design::NavigationTreeWidget {
  public:
    FolderTree(QString mimeType, QWidget* parent);

  protected:
    [[nodiscard]] virtual bool isFolder(const QTreeWidgetItem& item) const = 0;
    [[nodiscard]] virtual QString itemKey(const QTreeWidgetItem& item) const = 0;
    virtual void moveInto(const QString& key, const QString& folder) = 0;
    [[nodiscard]] virtual QString foreignMimeType() const;
    [[nodiscard]] virtual bool acceptsForeign(const QMimeData& mime) const;
    virtual void dropForeign(const QMimeData& mime, const QString& folder);

    QStringList mimeTypes() const override;
    QMimeData* mimeData(const QList<QTreeWidgetItem*>& items) const override;
    Qt::DropActions supportedDropActions() const override;
    void startDrag(Qt::DropActions supportedActions) override;
    void dragEnterEvent(QDragEnterEvent* event) override;
    void dragMoveEvent(QDragMoveEvent* event) override;
    void dragLeaveEvent(QDragLeaveEvent* event) override;
    void dropEvent(QDropEvent* event) override;
    void paintEvent(QPaintEvent* event) override;

  private:
    struct DropTarget {
        QPersistentModelIndex folder;
        QString key;
    };
    std::optional<DropTarget> dropTargetAt(const QPoint& position, const QMimeData& mime) const;
    QRect dropTargetRect() const;
    QRect rowRect(const QModelIndex& index) const;
    void setDropTarget(std::optional<DropTarget> target);
    QString mimeType_;
    std::optional<DropTarget> dropTarget_;
};
}
