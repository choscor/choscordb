#pragma once
#include "bridge/result_cell.h"
#include <QString>
#include <QStringList>
#include <vector>
namespace choscordb {
struct RelatedTable {
    QString object, qualifiedName, name;
    QStringList sourceColumns, targetColumns;
};
struct RelatedRows {
    QString filter, summary, gap;
};
struct SourceRow {
    bool stored = false;
    QStringList columns;
    std::vector<Cell> cells;
};
}
