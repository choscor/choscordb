#pragma once
#include "bridge/result_cell.h"
#include <QString>
#include <QStringList>
#include <map>
#include <optional>
#include <utility>
#include <vector>

namespace choscordb {
using ResultRow = std::vector<Cell>;
using ResolvedCells = std::map<std::pair<int, int>, Cell>;
enum class JsonViewScope { Cell, Row, Page };
enum class JsonViewState { Ready, NeedsDeferred, Invalid, Unavailable };
struct JsonViewSnapshot {
    JsonViewScope scope = JsonViewScope::Row;
    std::vector<ResultColumn> columns;
    std::vector<ResultRow> rows;
    std::vector<std::vector<bool>> touched;
    std::vector<bool> inserted;
    ResolvedCells resolved;
    std::size_t byteBudget = 0;
    int column = 0;
};
struct JsonViewEvaluation {
    JsonViewState state = JsonViewState::Invalid;
    QString json;
    QString error;
};
struct CopyCellSnapshot {
    Cell original;
    std::optional<Cell> resolved;
    bool insertedOmitted = false;
};
struct CopyResolutionSnapshot {
    std::optional<Cell> original;
    Cell resolved;
};
struct CopySnapshot {
    std::vector<std::vector<std::optional<CopyCellSnapshot>>> rows;
    std::vector<CopyResolutionSnapshot> resolutions;
    std::size_t byteBudget = 0;
    QString format = QStringLiteral("tsv");
    QString driver;
    QStringList columns;
    QStringList sourceTables;
};
struct CopyEvaluation {
    QString text;
    QString error;
};
std::size_t resultViewBytes();
JsonViewEvaluation renderJsonView(const JsonViewSnapshot& snapshot);
CopyEvaluation renderCopy(const CopySnapshot& snapshot);
}
