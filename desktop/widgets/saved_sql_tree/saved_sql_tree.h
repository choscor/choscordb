#pragma once

#include "widgets/folder_tree/folder_tree.h"

namespace choscordb {

class SavedSqlTree final : public FolderTree {
    Q_OBJECT

  public:
    static constexpr int PathRole = Qt::UserRole;
    static constexpr int RelativePathRole = Qt::UserRole + 1;
    explicit SavedSqlTree(QWidget* parent = nullptr);

  signals:
    void moveRequested(const QString& source, const QString& targetFolder);
    void importRequested(const QStringList& files, const QString& targetFolder);

  protected:
    bool isFolder(const QTreeWidgetItem& item) const override;
    QString itemKey(const QTreeWidgetItem& item) const override;
    void moveInto(const QString& key, const QString& folder) override;
    QString foreignMimeType() const override;
    bool acceptsForeign(const QMimeData& mime) const override;
    void dropForeign(const QMimeData& mime, const QString& folder) override;
};

}
