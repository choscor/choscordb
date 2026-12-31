#pragma once
#include "bridge/engine_adapter.h"
#include <QHash>
#include <QString>

namespace choscordb {
QString historyConnectionLabel(const SavedHistoryEntry& entry,
                               const QHash<QString, QString>& profileNames);
QString historyTimeLabel(const SavedHistoryEntry& entry);
}
