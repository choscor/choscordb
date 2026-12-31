#pragma once
#include "bridge/result_cell.h"
#include <QList>
#include <QString>
#include <QStringList>
#include <cstdint>
#include <optional>
#include <vector>

namespace choscordb {
enum class CellKind : uint8_t {
    Null,
    Boolean,
    Integer,
    Real,
    Decimal,
    Text,
    Date,
    Time,
    Timestamp,
    Uuid,
    Json,
    Binary,
    FallbackText,
    DeferredFallback,
    Unavailable,
    Deferred,
    InvalidUnicode
};
enum class GridHistoryAction : uint8_t {
    EditCell,
    SetNull,
    Paste,
    AddRow,
    DuplicateRow,
    DeleteRows,
    RestoreRows,
    Discard,
    ChangeStructure
};
struct ReviewedEditStatement {
    QString sql;
    std::vector<Cell> params;
    std::vector<CellKind> paramKinds;
    std::optional<quint64> expectedRows;
};
struct GridEditColumn {
    QString name, resultName, databaseType, enumSourceColumn;
    QStringList enumChoices;
    bool key = false, generated = false;
};
struct GridEditRow {
    std::vector<Cell> current, original;
    std::vector<bool> touched;
    std::vector<QString> expressions;
    bool inserted = false, deleted = false;
};
struct GridTemporalText {
    QString text;
    QString error;
};
struct GridPasteCell {
    int row = 0, column = 0;
    QString text;
};
struct GridPastePlan {
    QString error;
    QList<GridPasteCell> cells;
};
struct GridSetValue {
    QString outcome;
    QString text;
    QString expression;
    QString error;
};
struct GridEditRequest {
    QString driver, qualifiedName, parameterStyle, reason;
    bool objectReadOnly = false;
    std::vector<GridEditColumn> columns;
    std::vector<GridEditRow> rows;
};
struct GridEditEligibility {
    std::vector<bool> editable, insertEditable, keyColumns;
    bool canInsert = false, canDelete = false;
    QString reason;
};
struct GridEditPlan {
    std::vector<ReviewedEditStatement> statements;
    QString review;
    QString history;
    QString error;
};
struct EditHistoryRecord {
    QString text;
    QString profileId;
};
}
