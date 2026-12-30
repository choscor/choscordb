#pragma once

#include <QList>
#include <QString>
#include <cstdint>
#include <optional>

namespace choscordb {
enum class CellFilterOperator : uint8_t {
    Equals,
    NotEquals,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    In,
    Like,
    IsNull,
    IsNotNull
};
struct CellFilterOption {
    CellFilterOperator operation;
    QString label;
    bool enabled;
    QString reason;
};
struct CellFilterComposition {
    QString expression;
    QString validationError;
    QString error;
};
struct ResultSortKey {
    quint32 column = 0;
    QString direction;
    bool operator==(const ResultSortKey&) const = default;
};
struct HiddenColumnsToggle {
    QStringList hidden;
    QString error;
};
struct ResultSortToggle {
    QList<ResultSortKey> sorts;
    QString error;
};
struct ResultFilterCondition {
    quint32 column = 0;
    QString operation;
    QString valueKind;
    QString value;
    bool operator==(const ResultFilterCondition&) const = default;
};
struct ResultFilterDraft {
    std::optional<ResultFilterCondition> condition;
    QString error;
};
}
