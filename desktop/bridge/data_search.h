#pragma once
#include <QList>
#include <QString>

namespace choscordb {
struct DataSearchMode {
    QString code, label;
    bool usesCase = false;
};
struct DataSearchScope {
    QString label, schema, table;
};
struct DataSearchPathStep {
    QString kind, name;
};
struct DataSearchRequest {
    QString text, mode;
    bool matchCase = false;
    DataSearchScope scope;
    bool includeViews = false;
    QString timeLimit;
};
struct DataSearchMatch {
    QString table, column, value, row, sql;
};
struct DataSearchGap {
    QString table, reason;
};
}
