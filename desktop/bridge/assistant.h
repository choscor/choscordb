#pragma once
#include <QString>

namespace choscordb {
struct AssistantQuestion {
    quint64 question = 0;
    QString title, reason, sql;
};
struct AssistantSetup {
    QString claudeCode, configuration;
};
}
