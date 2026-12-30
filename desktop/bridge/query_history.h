#pragma once
#include <QString>

namespace choscordb {
struct SavedHistoryEntry {
    QString id, profileId, sql;
    qint64 timestamp = 0;
    quint64 durationMs = 0, rowCount = 0;
    QString status;
    bool hasRowCount = false, assistant = false;
    QString profileName = {};
};
struct HistoryPolicy {
    HistoryPolicy();
    bool enabled;
    quint32 maxAgeDays, maxRecords;
};
}
