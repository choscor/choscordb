#include "widgets/saved_sql_tree/saved_sql_tree.h"
#include "widgets/document_io/local_files.h"

namespace choscordb {
SavedSqlTree::SavedSqlTree(QWidget* parent)
    : FolderTree(QStringLiteral("application/x-choscordb-saved-sql"), parent) {}

bool SavedSqlTree::isFolder(const QTreeWidgetItem& item) const {
    return item.data(0, PathRole).toString().isEmpty();
}

QString SavedSqlTree::itemKey(const QTreeWidgetItem& item) const {
    return item.data(0, RelativePathRole).toString();
}

void SavedSqlTree::moveInto(const QString& key, const QString& folder) {
    emit moveRequested(key, folder);
}

QString SavedSqlTree::foreignMimeType() const {
    return QStringLiteral("text/uri-list");
}

bool SavedSqlTree::acceptsForeign(const QMimeData& mime) const {
    return !localFiles(mime).isEmpty();
}

void SavedSqlTree::dropForeign(const QMimeData& mime, const QString& folder) {
    emit importRequested(localFiles(mime), folder);
}

}
