#pragma once

#include <QString>
#include <QStringList>

namespace choscordb {

struct ObjectActionRequest {
    QString action{}, driver{}, kind{}, objectId{}, qualifiedName{}, newName{}, relationSubtype{};
    bool cascade = false, restartIdentity = false, withData = false;
};

struct ObjectActionGate {
    bool anotherActionActive = false, connectionAvailable = false, objectCurrent = false;
    bool databaseWorkActive = false, inspectionActive = false, objectDataActive = false;
};

struct ObjectActionRefusal {
    QString message{};
    bool failed = false;
};

struct ObjectActionStatement {
    bool valid = false;
    QString sql{};
    QStringList statements{};
    QString error{};
    QString newObjectId{};
    QString newQualifiedName{};
    QString newName{};
};

}
