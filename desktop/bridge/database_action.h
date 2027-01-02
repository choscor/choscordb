#pragma once
#include <QString>

namespace choscordb {
struct DatabaseActionKindInfo {
    QString code, label;
    bool existing = false, newName = false, encoding = false, collation = false,
         confirmation = false;
};
enum class DatabaseActionField { Action, Name, NewName, Encoding, Collation, Confirmation };
struct DatabaseActionPlan {
    QString sql, warning, doneTitle, doneMessage, error;
    DatabaseActionField field = DatabaseActionField::Action;
    bool missing = false;
};
struct DatabaseAction {
    QString driver, kind, current, name, newName, encoding, collation, confirmation;
};
}
