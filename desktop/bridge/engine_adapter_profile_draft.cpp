#include "bridge/engine_adapter_p.h"
namespace choscordb {
namespace engine_adapter_detail {
SavedProfile savedProfile(const ProfileDto& dto) {
    SavedProfile value;
    value.groupId = fromRust(dto.group_id);
    value.id = fromRust(dto.id);
    value.name = fromRust(dto.name);
    value.driver = fromRust(dto.driver);
    value.path = fromRust(dto.path);
    value.readOnly = dto.read_only;
    value.host = fromRust(dto.host);
    value.port = dto.port;
    value.database = fromRust(dto.database);
    value.connectBy = fromRust(dto.connect_by);
    value.user = fromRust(dto.user);
    value.tls = fromRust(dto.tls);
    value.tlsEnabled = dto.tls_enabled;
    value.rootCertificate = fromRust(dto.root_certificate);
    value.tlsClientIdentity = fromRust(dto.tls_client_identity);
    value.tlsClientKey = fromRust(dto.tls_client_key);
    value.tlsCredentialRef = fromRust(dto.tls_credential_ref);
    value.proxyOptions = fromRust(dto.proxy_options);
    value.proxyCredentialRef = fromRust(dto.proxy_credential_ref);
    value.sshJumpCredentialRefs = fromRust(dto.ssh_jump_credential_refs);
    value.sshPrivateKeyRef = fromRust(dto.ssh_private_key_ref);
    value.sshJumpPrivateKeyRefs = fromRust(dto.ssh_jump_private_key_refs);
    value.sshOptions = fromRust(dto.ssh_options);
    value.credentialRef = fromRust(dto.credential_ref);
    value.sshCredentialRef = fromRust(dto.ssh_credential_ref);
    value.sshEnabled = dto.ssh_enabled;
    value.sshHost = fromRust(dto.ssh_host);
    value.sshPort = dto.ssh_port;
    value.sshUser = fromRust(dto.ssh_user);
    value.sshAuthentication = fromRust(dto.ssh_authentication);
    value.sshIdentitySource = fromRust(dto.ssh_identity_source);
    value.sshIdentityFile = fromRust(dto.ssh_identity_file);
    value.environment = fromRust(dto.environment);
    value.environmentLabel = fromRust(dto.environment_label);
    value.color = fromRust(dto.color);
    value.safety = fromRust(dto.safety);
    value.assistant = fromRust(dto.assistant);
    value.tone = fromRust(dto.tone);
    value.tagLabel = fromRust(dto.tag_label);
    value.chipLabel = fromRust(dto.chip_label);
    value.rowLimit = dto.row_limit;
    return value;
}
}
using engine_adapter_detail::fromRust;
using engine_adapter_detail::profileDto;
using engine_adapter_detail::savedProfile;
using engine_adapter_detail::secretDraftsDto;
using engine_adapter_detail::utf8View;
namespace {
DriverEngine driverEngineValue(const DriverEngineDto& engine) {
    return {engine.required, engine.busy,           engine.failed,
            engine.percent,  fromRust(engine.text), fromRust(engine.action)};
}
}
SavedProfile EngineAdapter::profileDraftDefaults(const SavedProfile& profile) {
    return savedProfile(profile_draft_defaults(profileDto(profile)));
}
SavedProfile EngineAdapter::normalizeProfileDraft(const SavedProfile& original,
                                                  const SavedProfile& edited,
                                                  const ProfileSecretDrafts& secrets) {
    return savedProfile(profile_draft_normalize(profileDto(original), profileDto(edited),
                                                secretDraftsDto(secrets)));
}
ProfileFieldError EngineAdapter::validateProfileDraft(const SavedProfile& profile,
                                                      const ProfileSecretDrafts& secrets) {
    const auto error = profile_draft_validate(profileDto(profile), secretDraftsDto(secrets));
    return {fromRust(error.field), fromRust(error.message)};
}
QString EngineAdapter::profileHostForDriver(const QString& host, const QString& driver) {
    const auto hostBytes = host.toUtf8(), driverBytes = driver.toUtf8();
    return fromRust(profile_host_for_driver(utf8View(hostBytes), utf8View(driverBytes)));
}
quint16 EngineAdapter::profilePortForDriver(quint16 port, const QString& driver) {
    const auto bytes = driver.toUtf8();
    return profile_port_for_driver(port, utf8View(bytes));
}
ProfileDriverForm EngineAdapter::profileDriverForm(const QString& driver) {
    const auto bytes = driver.toUtf8();
    const auto form = profile_driver_form(utf8View(bytes));
    ProfileDriverForm value;
    value.server = form.server;
    value.fileExample = fromRust(form.file_example);
    value.userOptional = form.user_optional;
    value.databaseRequired = form.database_required;
    value.databaseLabel = fromRust(form.database_label);
    value.userLabel = fromRust(form.user_label);
    value.passwordLabel = fromRust(form.password_label);
    value.databaseHelp = fromRust(form.database_help);
    value.certificateFiles = form.certificate_files;
    value.tlsNote = fromRust(form.tls_note);
    for (const auto& choice : form.connect_by)
        value.connectBy.append({fromRust(choice.code), fromRust(choice.label)});
    for (const auto& mode : form.tls_modes)
        value.tlsModes.append({fromRust(mode.code), fromRust(mode.label), fromRust(mode.badge),
                               fromRust(mode.help), mode.checks_certificate, mode.checks_host});
    return value;
}
DriverEngine EngineAdapter::driverEngine(const QString& driver) const {
    const auto bytes = driver.toUtf8();
    return driverEngineValue(driver_engine_status(*d_->engine, utf8View(bytes)));
}
DriverEngine EngineAdapter::downloadDriverEngine(const QString& driver) {
    const auto bytes = driver.toUtf8();
    return driverEngineValue(driver_engine_download(*d_->engine, utf8View(bytes)));
}
DriverEngine EngineAdapter::cancelDriverEngine(const QString& driver) {
    const auto bytes = driver.toUtf8();
    return driverEngineValue(driver_engine_cancel(*d_->engine, utf8View(bytes)));
}
QString EngineAdapter::profileTlsOffHelp(const QString& driver, const QString& tls) {
    const auto driverBytes = driver.toUtf8();
    const auto tlsBytes = tls.toUtf8();
    return fromRust(profile_tls_off_help(utf8View(driverBytes), utf8View(tlsBytes)));
}
std::optional<ProfileSecretDrafts>
EngineAdapter::heldProfileSecrets(const SavedProfile& profile, const ProfileSecretDrafts& secrets) {
    const auto held = profile_held_secrets(profileDto(profile), secretDraftsDto(secrets));
    if (!held.held)
        return std::nullopt;
    const auto& kept = held.secrets;
    return ProfileSecretDrafts{kept.save_credentials,
                               fromRust(kept.database),
                               kept.database_modified,
                               fromRust(kept.ssh),
                               kept.ssh_modified,
                               fromRust(kept.tls),
                               kept.tls_modified,
                               fromRust(kept.ssh_private_key),
                               kept.ssh_private_key_modified};
}
bool EngineAdapter::profileHasSavedCredentials(const SavedProfile& profile) {
    return profile_has_saved_credentials(profileDto(profile));
}
}
