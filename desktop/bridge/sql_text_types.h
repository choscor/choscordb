#pragma once
#include <QList>
#include <QString>
#include <cstdint>
#include <optional>

namespace choscordb {
enum class SearchInput : uint8_t { General, Needle, Replacement };
struct TextMatch {
    bool valid = false, found = false, wrapped = false;
    quint64 start = 0, end = 0;
    QString error;
    SearchInput errorField = SearchInput::General;
};
struct TextReplacement {
    bool valid = false;
    QString text, error;
    SearchInput errorField = SearchInput::General;
    quint64 count = 0;
};
struct TextLimits {
    quint64 maxDocumentBytes, maxSearchPatternBytes;
};
struct SqlTextEdit {
    bool valid = false;
    quint64 start = 0;
    quint64 end = 0;
    QString text;
    QString error;
};
struct RowLimitedSql {
    QString sql;
    std::optional<quint32> applied;
};
struct SqlSelection {
    bool valid = false;
    quint64 start = 0;
    quint64 end = 0;
    bool confirmation = false;
    bool readsOnly = false;
    QString unknownWord;
};
struct PlannedStatement {
    quint64 start = 0;
    quint64 end = 0;
    QString label;
};
struct StatementPlan {
    bool valid = false;
    QString error;
    QList<PlannedStatement> statements;
};
enum class SqlGateDecision : uint8_t { Run, Confirm, Reject };
struct SqlGate {
    SqlGateDecision decision = SqlGateDecision::Reject;
    QString title, message, accept;
};
}
