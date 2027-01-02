#include "widgets/connection_tree/connection_tree.h"

#include "design_system/navigation_profile_row/navigation_profile_row.h"
#include <QApplication>
#include <QMouseEvent>
#include <QSignalBlocker>
#include <QTreeWidgetItemIterator>

namespace choscordb {
ConnectionTree::ConnectionTree(QWidget* parent)
    : FolderTree(QStringLiteral("application/x-choscordb-connection"), parent) {
    setHeaderHidden(true);
    setSelectionMode(QAbstractItemView::MultiSelection);
    setExpandsOnDoubleClick(false);
    setItemDelegate(new design::NavigationProfileDelegate(this));
    connect(this, &QTreeWidget::itemClicked, this, [this](QTreeWidgetItem* item) {
        if (!secondClick_)
            choose(item);
    });
    connect(this, &QTreeWidget::itemActivated, this, [this](QTreeWidgetItem* item) {
        if (!secondClick_ && !isFolder(*item))
            choose(item);
    });
    connect(this, &QTreeWidget::itemExpanded, this,
            [this](QTreeWidgetItem* item) { emit folderCollapsed(folderId(*item), false); });
    connect(this, &QTreeWidget::itemCollapsed, this,
            [this](QTreeWidgetItem* item) { emit folderCollapsed(folderId(*item), true); });
}

void ConnectionTree::showConnections(const QList<SavedProfile>& profiles,
                                     const QList<ProfileFolder>& folders) {
    const auto focused = currentItem() ? itemKey(*currentItem()) : QString();
    {
        const QSignalBlocker blocked(this);
        const QSignalBlocker selectionBlocked(selectionModel());
        clear();
        connections_.clear();
        connectionsById_.clear();
        folders_ = folders;
        setRootIsDecorated(!folders.isEmpty());
        QHash<QString, QTreeWidgetItem*> parents;
        for (const auto& folder : folders) {
            auto* item = new QTreeWidgetItem(this, {folder.name});
            item->setData(0, FolderIdRole, folder.id);
            item->setData(0, design::NavigationProfileDelegate::FolderRole, true);
            item->setFlags(Qt::ItemIsEnabled | Qt::ItemIsDropEnabled);
            item->setChildIndicatorPolicy(QTreeWidgetItem::ShowIndicator);
            item->setToolTip(0, folder.name);
            parents.insert(folder.id, item);
            if (folder.id == focused)
                setCurrentItem(item, 0, QItemSelectionModel::NoUpdate);
        }
        for (const auto& profile : profiles) {
            auto* item = new QTreeWidgetItem({profile.name});
            item->setData(0, ProfileRole, QVariant::fromValue(profile));
            connectionsById_.insert(profile.id, item);
            item->setData(0, design::NavigationProfileDelegate::DriverRole, profile.driver);
            item->setToolTip(0, profile.tagLabel.isEmpty()
                                    ? profile.name
                                    : tr("%1 · %2").arg(profile.name, profile.tagLabel));
            item->setFlags(Qt::ItemIsEnabled | Qt::ItemIsSelectable | Qt::ItemIsDragEnabled);
            if (auto* parent = parents.value(profile.groupId))
                parent->addChild(item);
            else
                addTopLevelItem(item);
            if (profile.id == focused)
                setCurrentItem(item, 0, QItemSelectionModel::NoUpdate);
        }
        for (const auto& folder : folders)
            parents.value(folder.id)->setExpanded(!folder.collapsed);
        for (QTreeWidgetItemIterator item(this); *item; ++item)
            if (!isFolder(**item))
                connections_.append(*item);
    }
    emit contentsReplaced();
}

SavedProfile ConnectionTree::profile(const QTreeWidgetItem& item) {
    return item.data(0, ProfileRole).value<SavedProfile>();
}

QString ConnectionTree::folderId(const QTreeWidgetItem& item) {
    return item.data(0, FolderIdRole).toString();
}

bool ConnectionTree::isFolder(const QTreeWidgetItem& item) const {
    return !folderId(item).isEmpty();
}

QString ConnectionTree::itemKey(const QTreeWidgetItem& item) const {
    return isFolder(item) ? folderId(item) : profile(item).id;
}

void ConnectionTree::moveInto(const QString& key, const QString& folder) {
    const auto* item = connectionItem(key);
    if (item && profile(*item).groupId != folder)
        emit moveRequested(key, folder);
}

QItemSelectionModel::SelectionFlags ConnectionTree::selectionCommand(const QModelIndex&,
                                                                     const QEvent*) const {
    return QItemSelectionModel::NoUpdate;
}

void ConnectionTree::mousePressEvent(QMouseEvent* event) {
    const auto position = event->position().toPoint();
    const auto* item = itemAt(position);
    dragOrigin_.reset();
    clicked_ = true;
    if (event->button() == Qt::LeftButton && item && !isFolder(*item))
        dragOrigin_ = position;
    FolderTree::mousePressEvent(event);
}

void ConnectionTree::mouseDoubleClickEvent(QMouseEvent* event) {
    secondClick_ = clicked_;
    FolderTree::mouseDoubleClickEvent(event);
}

void ConnectionTree::mouseReleaseEvent(QMouseEvent* event) {
    FolderTree::mouseReleaseEvent(event);
    secondClick_ = false;
}

void ConnectionTree::leaveEvent(QEvent* event) {
    clicked_ = false;
    FolderTree::leaveEvent(event);
}

void ConnectionTree::mouseMoveEvent(QMouseEvent* event) {
    if (!event->buttons().testFlag(Qt::LeftButton) || !dragOrigin_) {
        FolderTree::mouseMoveEvent(event);
        return;
    }
    const auto distance = (event->position().toPoint() - *dragOrigin_).manhattanLength();
    if (distance < QApplication::startDragDistance())
        return;
    dragOrigin_.reset();
    startDrag(Qt::MoveAction);
}

void ConnectionTree::chooseCurrent() {
    if (auto* item = currentItem())
        choose(item);
}

void ConnectionTree::choose(QTreeWidgetItem* item) {
    if (isFolder(*item))
        item->setExpanded(!item->isExpanded());
    else
        emit connectionChosen(item);
}
}
