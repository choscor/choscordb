#pragma once
#include <QString>

namespace choscordb {
struct ProfileSecretDrafts {
    bool saveCredentials = false;
    QString database;
    bool databaseModified = false;
    QString ssh;
    bool sshModified = false;
    QString tls;
    bool tlsModified = false;
    QString sshPrivateKey;
    bool sshPrivateKeyModified = false;
};
struct ProfileFieldError {
    QString field, message;
};
struct SshHostKeyCandidate {
    QString originalHost, hostname, hostKeyAlias, keyType, publicKey, sha256, opaqueJson;
    quint16 port = 22;
};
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
    QString environment, environmentLabel, color, safety, assistant;
    QString tone, tagLabel, chipLabel;
    quint32 rowLimit = 0;
};
struct DataFile {
    SavedProfile profile;
    QString object, label, error;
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
