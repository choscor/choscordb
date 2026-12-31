#pragma once

#include <QList>
#include <QString>

namespace choscordb {
struct ConnectionImportSource {
    QString title, path;
};
struct ConnectionImportRow {
    QString name, driver, address, folder, status;
    bool available = false;
    bool selected = false;
};
struct ConnectionImport {
    QList<ConnectionImportRow> rows;
    QString notes, error, passwordNote;
    bool hasPasswords = false;
    bool locked = false;
};
}
