#pragma once
#include "bridge/completion_service.h"
#include <QList>
#include <QString>
#include <QStringList>

namespace choscordb {
struct SavedSqlEntry {
    QString path;
    QString relativePath;
    bool folder = false;
    QString keyword;
};
struct SavedSqlListing {
    QList<SavedSqlEntry> entries;
    QList<CompletionCandidate> snippets;
    QStringList errors;
    QString error;
    bool hasMore = false;
    quint32 limit = 0;
};
struct SavedSqlIdentity {
    QString path;
    QString error;
};
SavedSqlListing loadSavedSql(const QString& root, const QString& sort);
SavedSqlIdentity savedSqlIdentity(const QString& path);
QString savedSqlRoot(const QString& storagePath, const QString& defaultDataDirectory);
QString prepareSavedSqlDirectory(const QString& root);
}
