#pragma once
#include <QList>
#include <QString>
#include <QStringList>
#include <optional>
#include <utility>

namespace choscordb {
enum class ObjectInspectionPane { Columns = 0, Indexes = 1, Keys = 2, Ddl = 3, Triggers = 6 };
struct ClosingQuestion {
    QString text, action;
};
struct CodeLabel {
    QString code;
    QString label;
};
struct StructureField {
    QString key, label, input, names;
    bool required = false;
    QString hint;
    QList<CodeLabel> choices;
};
struct StructureChangeKindInfo {
    QString code, label, unavailable;
    ObjectInspectionPane pane = ObjectInspectionPane::Columns;
    QList<StructureField> fields;
};
struct StructureColumn {
    QString name, dataType;
    bool nullable = true;
};
struct StructureKey {
    QString name, kind;
};
struct StructureTable {
    QString driver;
    bool existing = true;
    QString qualifiedName, parentKind, parentQualified, tableName;
    QList<StructureColumn> columns;
    QStringList indexes;
    QList<StructureKey> keys;
};
struct StructureChange {
    QString kind;
    QList<std::pair<QString, QString>> values;
    bool operator==(const StructureChange&) const = default;
};
struct StructurePlan {
    bool valid = false;
    QString error;
    QStringList summaries, statements;
    QString note;
    bool deletesData = false;
};
enum class StructureGridRowKind { Column, Added, New };
enum class StructureGridState { Unchanged, Changed, Added, Dropped };
enum class StructureGridAction { Set, Drop, Revert };
struct StructureGridRow {
    StructureGridRowKind kind = StructureGridRowKind::New;
    QString column;
    qsizetype change = 0;
};
struct StructureGridField {
    QString code, property, input;
    QList<CodeLabel> choices;
};
struct StructureGridCell {
    std::optional<QString> pending, value;
    QString unavailable;
};
struct StructureGridLine {
    StructureGridRow row;
    StructureGridState state = StructureGridState::Unchanged;
    QList<StructureGridCell> cells;
    QString dropUnavailable;
};
struct StructureGrid {
    QString error;
    QList<StructureGridField> fields;
    QList<StructureGridLine> lines;
};
struct StructureGridEdit {
    StructureGridAction action = StructureGridAction::Set;
    StructureGridRow row;
    QString field, value;
};
}
