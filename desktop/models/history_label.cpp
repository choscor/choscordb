#include "models/history_label.h"

#include <QCoreApplication>
#include <QDateTime>

namespace choscordb {
QString historyConnectionLabel(const SavedHistoryEntry& entry,
                               const QHash<QString, QString>& profileNames) {
    const auto unlisted = entry.profileName.isEmpty() ? entry.profileId : entry.profileName;
    const auto name = entry.profileId.isEmpty()
                          ? QCoreApplication::translate("History", "Unsaved connection")
                          : profileNames.value(entry.profileId, unlisted);
    return entry.assistant ? QCoreApplication::translate("History", "%1 · AI assistant").arg(name)
                           : name;
}
QString historyTimeLabel(const SavedHistoryEntry& entry) {
    return QDateTime::fromSecsSinceEpoch(entry.timestamp)
        .toLocalTime()
        .toString(QStringLiteral("yyyy-MM-dd HH:mm"));
}
}
