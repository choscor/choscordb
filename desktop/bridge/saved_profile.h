#pragma once

#include <QString>
#include <QtTypes>

namespace choscordb {
struct SavedProfile {
    QString id, name, groupId, driver, path, host, database, connectBy, user;
    QString tls, rootCertificate, credentialRef, sshCredentialRef;
    QString tlsClientIdentity, tlsClientKey, tlsCredentialRef, sshOptions;
    QString proxyOptions, proxyCredentialRef;
    QString sshJumpCredentialRefs;
    QString sshPrivateKeyRef, sshJumpPrivateKeyRefs;
    bool readOnly = false, tlsEnabled = false;
    quint16 port = 0;
    bool sshEnabled = false;
    QString sshHost, sshUser, sshAuthentication, sshIdentityFile;
    QString sshIdentitySource;
    quint16 sshPort = 0;
    QString environment, environmentLabel, color, safety;
    QString tone, tagLabel, chipLabel;
    quint32 rowLimit = 0;
};
struct ConnectionUrlFill {
    SavedProfile profile;
    QString password, sshSecret, notes, error;
};
struct ProfileFolder {
    QString id, name;
    bool collapsed = false;
};
}
