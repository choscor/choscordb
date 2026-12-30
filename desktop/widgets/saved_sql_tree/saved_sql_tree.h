#pragma once

#include "design_system/tree/navigation_tree_view.h"
#include <QPersistentModelIndex>
#include <optional>

namespace choscordb {

class SavedSqlTree final : public design::NavigationTree<QTreeWidget> {
    Q_OBJECT

  public:
    static constexpr int PathRole = Qt::UserRole;
    static constexpr int RelativePathRole = Qt::UserRole + 1;
    explicit SavedSqlTree(QWidget* parent = nullptr);

  signals:
    void moveRequested(const QString& source, const QString& targetFolder);
    void importRequested(const QStringList& files, const QString& targetFolder);

  protected:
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
        QString relativePath;
    };
    std::optional<DropTarget> dropTargetAt(const QPoint& position, const QMimeData& mime) const;
    QRect dropTargetRect() const;
    QRect rowRect(const QModelIndex& index) const;
    void setDropTarget(std::optional<DropTarget> target);
    std::optional<DropTarget> dropTarget_;
};

}
