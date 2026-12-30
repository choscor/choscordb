#pragma once

#include "bridge/engine_adapter.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QByteArray>
#include <QHash>
#include <QQueue>
#include <QSet>
#include <QThread>
#include <memory>

namespace choscordb {
namespace engine_adapter_detail {
using bridge_detail::fromRust;
using bridge_detail::fromRustStrings;
using bridge_detail::toRust;
using bridge_detail::toRustStrings;
using bridge_detail::utf8View;
inline ProfileDto profileDto(const SavedProfile& value) {
    ProfileDto dto;
    dto.group_id = toRust(value.groupId);
    dto.id = toRust(value.id);
    dto.name = toRust(value.name);
    dto.driver = toRust(value.driver);
    dto.path = toRust(value.path);
    dto.read_only = value.readOnly;
    dto.host = toRust(value.host);
    dto.port = value.port;
    dto.database = toRust(value.database);
    dto.connect_by = toRust(value.connectBy);
    dto.user = toRust(value.user);
    dto.tls = toRust(value.tls);
    dto.tls_enabled = value.tlsEnabled;
    dto.root_certificate = toRust(value.rootCertificate);
    dto.tls_client_identity = toRust(value.tlsClientIdentity);
    dto.tls_client_key = toRust(value.tlsClientKey);
    dto.tls_credential_ref = toRust(value.tlsCredentialRef);
    dto.proxy_options = toRust(value.proxyOptions);
    dto.proxy_credential_ref = toRust(value.proxyCredentialRef);
    dto.ssh_jump_credential_refs = toRust(value.sshJumpCredentialRefs);
    dto.ssh_private_key_ref = toRust(value.sshPrivateKeyRef);
    dto.ssh_jump_private_key_refs = toRust(value.sshJumpPrivateKeyRefs);
    dto.ssh_options = toRust(value.sshOptions);
    dto.credential_ref = toRust(value.credentialRef);
    dto.ssh_credential_ref = toRust(value.sshCredentialRef);
    dto.ssh_enabled = value.sshEnabled;
    dto.ssh_host = toRust(value.sshHost);
    dto.ssh_port = value.sshPort;
    dto.ssh_user = toRust(value.sshUser);
    dto.ssh_authentication = toRust(value.sshAuthentication);
    dto.ssh_identity_source = toRust(value.sshIdentitySource);
    dto.ssh_identity_file = toRust(value.sshIdentityFile);
    dto.environment = toRust(value.environment);
    dto.environment_label = toRust(value.environmentLabel);
    dto.color = toRust(value.color);
    dto.safety = toRust(value.safety);
    dto.assistant = toRust(value.assistant);
    dto.row_limit = value.rowLimit;
    return dto;
}
SavedProfile savedProfile(const ProfileDto& dto);
inline ProfileDto withConnectionTimeout(const SavedProfile& profile, quint32 timeout) {
    auto dto = profileDto(profile);
    dto.session_connection_timeout_seconds = timeout;
    return dto;
}
inline ProfileSecretDraftsDto secretDraftsDto(const ProfileSecretDrafts& value) {
    ProfileSecretDraftsDto dto;
    dto.save_credentials = value.saveCredentials;
    dto.database = toRust(value.database);
    dto.database_modified = value.databaseModified;
    dto.ssh = toRust(value.ssh);
    dto.ssh_modified = value.sshModified;
    dto.tls = toRust(value.tls);
    dto.tls_modified = value.tlsModified;
    dto.ssh_private_key = toRust(value.sshPrivateKey);
    dto.ssh_private_key_modified = value.sshPrivateKeyModified;
    return dto;
}
QList<SshHostKeyCandidate> hostKeyCandidates(const rust::Vec<SshHostKeyCandidateDto>& values);
ObjectGraph objectGraph(const ObjectGraphDto& dto);
}
struct EngineAdapter::Private {
    explicit Private(const QString& path);
    rust::Box<BridgeEngine> engine;
    rust::Box<EventWaiter> waiter;
    std::unique_ptr<QThread> waiting;
    QSet<quint64> pendingHistoryClears;
    QSet<quint64> connections;
    quint32 connectionTimeoutSeconds;
    struct InspectionRequest {
        quint64 connection, token;
        QString object;
        ObjectInspectionPane pane;
    };
    QHash<quint64, InspectionRequest> inspections;
    struct GraphRequest {
        quint64 connection, token;
        QString object;
    };
    QHash<quint64, GraphRequest> graphs;
    quint64 nextInspectionToken = quint64(1) << 63;
    bool closing = false, stopping = false;
    std::optional<quint64> shutdownToken;
    QString shutdownHistoryError;
    struct Transfer {
        quint64 reserved = 0;
        std::optional<quint64> retainedPayload;
        bool retainedWhole = false;
        bool released = false;
        bool retained() const { return retainedWhole || retainedPayload; }
    };
    QHash<quint64, Transfer> transfers;
    std::shared_ptr<const BridgeEvent> dispatching;
    std::optional<rust::Box<OpenedConnectionImport>> connectionImport;
};
}

namespace choscordb::engine_adapter_detail {
Presentation fromDto(const PresentationDto& dto);
SqlGate gateFrom(const SqlGateDto& dto);
template <typename State, typename Dto> Transition<State> fromDto(const Dto& dto) {
    return {dto.allowed, static_cast<State>(dto.state), fromRust(dto.error)};
}
}

#define CHOSCORDB_SAME_ENUMERATOR(cpp, dto, name) static_assert(int(cpp::name) == int(dto::name))
