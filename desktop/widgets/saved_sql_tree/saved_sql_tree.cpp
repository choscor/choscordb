#include "widgets/saved_sql_tree/saved_sql_tree.h"

#include "bridge/engine_adapter.h"
#include <QCursor>
#include <QDrag>
#include <QDragEnterEvent>
#include <QMimeData>
#include <QPainter>
#include <QStyleOption>
#include <QUrl>

namespace choscordb {
namespace {
constexpr auto SavedSqlMimeType = "application/x-choscordb-saved-sql";

QStringList localFiles(const QMimeData& mime) {
    QStringList files;
    for (const auto& url : mime.urls())
        if (url.isLocalFile())
            files.append(url.toLocalFile());
    return files;
}
}

SavedSqlTree::SavedSqlTree(QWidget* parent) : NavigationTreeWidget(parent) {
    setDragEnabled(true);
    setAcceptDrops(true);
    setDropIndicatorShown(false);
    setDragDropMode(QAbstractItemView::DragDrop);
    setDefaultDropAction(Qt::MoveAction);
    setAutoExpandDelay(EngineAdapter::savedSqlDragExpandMs());
}

QStringList SavedSqlTree::mimeTypes() const {
    return {SavedSqlMimeType, QStringLiteral("text/uri-list")};
}

QMimeData* SavedSqlTree::mimeData(const QList<QTreeWidgetItem*>& items) const {
    if (items.size() != 1)
        return nullptr;
    auto* mime = new QMimeData;
    mime->setData(SavedSqlMimeType, items.front()->data(0, RelativePathRole).toString().toUtf8());
    return mime;
}

Qt::DropActions SavedSqlTree::supportedDropActions() const {
    return Qt::MoveAction | Qt::CopyAction;
}

void SavedSqlTree::startDrag(Qt::DropActions) {
    auto* item = currentItem();
    if (!item)
        return;
    auto* drag = new QDrag(this);
    drag->setMimeData(mimeData({item}));
    const auto row = rowRect(indexFromItem(item));
    drag->setPixmap(viewport()->grab(row));
    drag->setHotSpot(viewport()->mapFromGlobal(QCursor::pos()) - row.topLeft());
    drag->exec(Qt::MoveAction);
}

std::optional<SavedSqlTree::DropTarget> SavedSqlTree::dropTargetAt(const QPoint& position,
                                                                   const QMimeData& mime) const {
    const bool internal = mime.hasFormat(SavedSqlMimeType);
    if (!internal && localFiles(mime).isEmpty())
        return std::nullopt;
    auto* item = itemAt(position);
    if (item && !item->data(0, PathRole).toString().isEmpty())
        item = item->parent();
    DropTarget target{item ? QPersistentModelIndex(indexFromItem(item)) : QPersistentModelIndex(),
                      item ? item->data(0, RelativePathRole).toString() : QString()};
    if (internal && QString::fromUtf8(mime.data(SavedSqlMimeType)) == target.relativePath && item)
        return std::nullopt;
    return target;
}

QRect SavedSqlTree::dropTargetRect() const {
    if (!dropTarget_)
        return {};
    if (!dropTarget_->folder.isValid())
        return viewport()->rect();
    return rowRect(dropTarget_->folder);
}

QRect SavedSqlTree::rowRect(const QModelIndex& index) const {
    const auto row = visualRect(index);
    return highlightRect(row.top(), row.height()).toAlignedRect();
}

void SavedSqlTree::setDropTarget(std::optional<DropTarget> target) {
    const auto previous = dropTargetRect();
    dropTarget_ = std::move(target);
    viewport()->update(previous);
    viewport()->update(dropTargetRect());
}

void SavedSqlTree::dragEnterEvent(QDragEnterEvent* event) {
    NavigationTreeWidget::dragEnterEvent(event);
    dragMoveEvent(event);
}

void SavedSqlTree::dragMoveEvent(QDragMoveEvent* event) {
    NavigationTreeWidget::dragMoveEvent(event);
    auto target = dropTargetAt(event->position().toPoint(), *event->mimeData());
    if (!target) {
        setDropTarget(std::nullopt);
        event->ignore();
        return;
    }
    setDropTarget(std::move(target));
    event->setDropAction(event->mimeData()->hasFormat(SavedSqlMimeType) ? Qt::MoveAction
                                                                        : Qt::CopyAction);
    event->accept();
}

void SavedSqlTree::dragLeaveEvent(QDragLeaveEvent* event) {
    setDropTarget(std::nullopt);
    NavigationTreeWidget::dragLeaveEvent(event);
}

void SavedSqlTree::dropEvent(QDropEvent* event) {
    const auto target = dropTargetAt(event->position().toPoint(), *event->mimeData());
    setDropTarget(std::nullopt);
    stopAutoScroll();
    setState(NoState);
    if (!target) {
        event->ignore();
        return;
    }
    const auto& mime = *event->mimeData();
    if (mime.hasFormat(SavedSqlMimeType)) {
        event->setDropAction(Qt::MoveAction);
        event->accept();
        emit moveRequested(QString::fromUtf8(mime.data(SavedSqlMimeType)), target->relativePath);
        return;
    }
    event->setDropAction(Qt::CopyAction);
    event->accept();
    emit importRequested(localFiles(mime), target->relativePath);
}

void SavedSqlTree::paintEvent(QPaintEvent* event) {
    NavigationTreeWidget::paintEvent(event);
    if (!dropTarget_)
        return;
    QPainter painter(viewport());
    QStyleOption option;
    option.initFrom(this);
    option.rect = dropTargetRect();
    style()->drawPrimitive(QStyle::PE_IndicatorItemViewItemDrop, &option, &painter, this);
}

}
