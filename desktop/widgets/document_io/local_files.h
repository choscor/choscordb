#pragma once
#include "bridge/engine_adapter.h"
#include <QMimeData>
#include <QStringList>
#include <QUrl>

namespace choscordb {
inline QStringList localFiles(const QMimeData& mime) {
    QStringList files;
    for (const auto& url : mime.urls())
        if (url.isLocalFile())
            files.append(url.toLocalFile());
    return files;
}
inline QStringList dataFiles(const QMimeData& mime) {
    QStringList files;
    for (const auto& path : localFiles(mime))
        if (EngineAdapter::isDataFile(path))
            files.append(path);
    return files;
}
}
