#include "bridge/engine_adapter_p.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::fromRustStrings;
using engine_adapter_detail::savedProfile;
using engine_adapter_detail::toRust;
using engine_adapter_detail::utf8View;

QString EngineAdapter::profileFolderNameError(const QList<ProfileFolder>& folders,
                                              const QString& id, const QString& name) {
    rust::Vec<ProfileFolderDto> known;
    known.reserve(static_cast<std::size_t>(folders.size()));
    for (const auto& folder : folders)
        known.push_back({toRust(folder.id), toRust(folder.name), folder.collapsed});
    const auto idBytes = id.toUtf8(), nameBytes = name.toUtf8();
    return fromRust(
        profile_folder_name_error(std::move(known), utf8View(idBytes), utf8View(nameBytes)));
}

void EngineAdapter::saveProfileFolder(const QString& id, const QString& name,
                                      const QString& profile, quint64 token) {
    const auto idBytes = id.toUtf8(), nameBytes = name.toUtf8(), profileBytes = profile.toUtf8();
    finishProfileSubmit(profile_folder_save(*d_->engine, utf8View(idBytes), utf8View(nameBytes),
                                            utf8View(profileBytes), token),
                        token);
}

void EngineAdapter::deleteProfileFolder(const QString& id, quint64 token) {
    const auto bytes = id.toUtf8();
    finishProfileSubmit(profile_folder_delete(*d_->engine, utf8View(bytes), token), token);
}

void EngineAdapter::collapseProfileFolder(const QString& id, bool collapsed, quint64 token) {
    const auto bytes = id.toUtf8();
    finishProfileSubmit(profile_folder_collapse(*d_->engine, utf8View(bytes), collapsed, token),
                        token);
}

void EngineAdapter::moveProfileToFolder(const QString& profile, const QString& folder,
                                        quint64 token) {
    const auto profileBytes = profile.toUtf8(), folderBytes = folder.toUtf8();
    finishProfileSubmit(
        profile_folder_move(*d_->engine, utf8View(profileBytes), utf8View(folderBytes), token),
        token);
}

void EngineAdapter::publishProfiles(const QString& kind, const BridgeEvent& event) {
    if (kind == "profiles_imported")
        emit profilesImported(event.request_token, fromRustStrings(event.imported_profiles),
                              fromRustStrings(event.imported_folders));
    if (kind != "profiles") {
        emit profileFoldersChanged(event.request_token);
        return;
    }
    QList<SavedProfile> profiles;
    profiles.reserve(static_cast<qsizetype>(event.profiles.size()));
    for (const auto& profile : event.profiles)
        profiles.push_back(savedProfile(profile));
    QList<ProfileFolder> folders;
    folders.reserve(static_cast<qsizetype>(event.profile_folders.size()));
    for (const auto& folder : event.profile_folders)
        folders.push_back({fromRust(folder.id), fromRust(folder.name), folder.collapsed});
    emit profilesReady(event.request_token, profiles, folders);
}

void EngineAdapter::finishProfileSubmit(const Submit& submitted, quint64 token) {
    if (!submitted.accepted)
        emit profileFailed(token, fromRust(submitted.error));
}
}
