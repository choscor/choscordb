#include "widgets/folder_tree/folder_tree.h"

#include "bridge/engine_adapter.h"
#include <QCursor>
#include <QDrag>
#include <QDragEnterEvent>
#include <QMimeData>
#include <QPainter>
#include <QStyleOption>
#include <utility>

namespace choscordb {
FolderTree::FolderTree(QString mimeType, QWidget* parent)
    : NavigationTreeWidget(parent), mimeType_(std::move(mimeType)) {
    setDragEnabled(true);
    setAcceptDrops(true);
    setDropIndicatorShown(false);
    setDragDropMode(QAbstractItemView::DragDrop);
    setDefaultDropAction(Qt::MoveAction);
    setAutoExpandDelay(EngineAdapter::savedSqlDragExpandMs());
}

QString FolderTree::foreignMimeType() const {
    return {};
}

bool FolderTree::acceptsForeign(const QMimeData&) const {
    return false;
}

void FolderTree::dropForeign(const QMimeData&, const QString&) {}

QStringList FolderTree::mimeTypes() const {
    QStringList types{mimeType_};
    if (const auto foreign = foreignMimeType(); !foreign.isEmpty())
        types.append(foreign);
    return types;
}

QMimeData* FolderTree::mimeData(const QList<QTreeWidgetItem*>& items) const {
    if (items.size() != 1)
        return nullptr;
    auto* mime = new QMimeData;
    mime->setData(mimeType_, itemKey(*items.front()).toUtf8());
    return mime;
}

Qt::DropActions FolderTree::supportedDropActions() const {
    return Qt::MoveAction | Qt::CopyAction;
}

void FolderTree::startDrag(Qt::DropActions) {
    auto* item = currentItem();
    if (!item || !item->flags().testFlag(Qt::ItemIsDragEnabled))
        return;
    auto* drag = new QDrag(this);
    drag->setMimeData(mimeData({item}));
    const auto row = rowRect(indexFromItem(item));
    drag->setPixmap(viewport()->grab(row));
    drag->setHotSpot(viewport()->mapFromGlobal(QCursor::pos()) - row.topLeft());
    drag->exec(Qt::MoveAction);
}

std::optional<FolderTree::DropTarget> FolderTree::dropTargetAt(const QPoint& position,
                                                               const QMimeData& mime) const {
    const bool internal = mime.hasFormat(mimeType_);
    if (!internal && !acceptsForeign(mime))
        return std::nullopt;
    auto* item = itemAt(position);
    if (item && !isFolder(*item))
        item = item->parent();
    DropTarget target{item ? QPersistentModelIndex(indexFromItem(item)) : QPersistentModelIndex(),
                      item ? itemKey(*item) : QString()};
    if (internal && item && QString::fromUtf8(mime.data(mimeType_)) == target.key)
        return std::nullopt;
    return target;
}

QRect FolderTree::dropTargetRect() const {
    if (!dropTarget_)
        return {};
    if (!dropTarget_->folder.isValid())
        return viewport()->rect();
    return rowRect(dropTarget_->folder);
}

QRect FolderTree::rowRect(const QModelIndex& index) const {
    const auto row = visualRect(index);
    return highlightRect(row.top(), row.height()).toAlignedRect();
}

void FolderTree::setDropTarget(std::optional<DropTarget> target) {
    const auto previous = dropTargetRect();
    dropTarget_ = std::move(target);
    viewport()->update(previous);
    viewport()->update(dropTargetRect());
}

void FolderTree::dragEnterEvent(QDragEnterEvent* event) {
    NavigationTreeWidget::dragEnterEvent(event);
    dragMoveEvent(event);
}

void FolderTree::dragMoveEvent(QDragMoveEvent* event) {
    NavigationTreeWidget::dragMoveEvent(event);
    auto target = dropTargetAt(event->position().toPoint(), *event->mimeData());
    if (!target) {
        setDropTarget(std::nullopt);
        event->ignore();
        return;
    }
    setDropTarget(std::move(target));
    event->setDropAction(event->mimeData()->hasFormat(mimeType_) ? Qt::MoveAction : Qt::CopyAction);
    event->accept();
}

void FolderTree::dragLeaveEvent(QDragLeaveEvent* event) {
    setDropTarget(std::nullopt);
    NavigationTreeWidget::dragLeaveEvent(event);
}

void FolderTree::dropEvent(QDropEvent* event) {
    const auto target = dropTargetAt(event->position().toPoint(), *event->mimeData());
    setDropTarget(std::nullopt);
    stopAutoScroll();
    setState(NoState);
    if (!target) {
        event->ignore();
        return;
    }
    const auto& mime = *event->mimeData();
    const bool internal = mime.hasFormat(mimeType_);
    event->setDropAction(internal ? Qt::MoveAction : Qt::CopyAction);
    event->accept();
    if (internal)
        moveInto(QString::fromUtf8(mime.data(mimeType_)), target->key);
    else
        dropForeign(mime, target->key);
}

void FolderTree::paintEvent(QPaintEvent* event) {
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
