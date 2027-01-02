#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/folder_tree/folder_tree.h"
#include <QHash>
#include <QItemSelectionModel>
#include <QList>
#include <optional>

namespace choscordb {
class ConnectionTree final : public FolderTree {
    Q_OBJECT
  public:
    enum { ProfileRole = Qt::UserRole, FolderIdRole = Qt::UserRole + 1 };
    explicit ConnectionTree(QWidget* parent = nullptr);
    void showConnections(const QList<SavedProfile>& profiles, const QList<ProfileFolder>& folders);
    [[nodiscard]] const QList<ProfileFolder>& folders() const { return folders_; }
    [[nodiscard]] int count() const { return static_cast<int>(connections_.size()); }
    [[nodiscard]] QTreeWidgetItem* connectionItem(int index) const {
        return connections_.value(index, nullptr);
    }
    [[nodiscard]] QTreeWidgetItem* connectionItem(const QString& id) const {
        return connectionsById_.value(id, nullptr);
    }
    [[nodiscard]] static SavedProfile profile(const QTreeWidgetItem& item);
    [[nodiscard]] static QString folderId(const QTreeWidgetItem& item);
    void chooseCurrent();
  signals:
    void connectionChosen(QTreeWidgetItem* item);
    void contentsReplaced();
    void moveRequested(const QString& profile, const QString& folder);
    void folderCollapsed(const QString& folder, bool collapsed);

  protected:
    bool isFolder(const QTreeWidgetItem& item) const override;
    QString itemKey(const QTreeWidgetItem& item) const override;
    void moveInto(const QString& key, const QString& folder) override;
    QItemSelectionModel::SelectionFlags selectionCommand(const QModelIndex& index,
                                                         const QEvent* event) const override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseDoubleClickEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;
    void leaveEvent(QEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;

  private:
    void choose(QTreeWidgetItem* item);
    std::optional<QPoint> dragOrigin_;
    bool clicked_ = false;
    bool secondClick_ = false;
    QList<QTreeWidgetItem*> connections_;
    QHash<QString, QTreeWidgetItem*> connectionsById_;
    QList<ProfileFolder> folders_;
};
}
