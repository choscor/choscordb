#include "bridge/engine_adapter_p.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::profileDto;
using engine_adapter_detail::toRustStrings;
using engine_adapter_detail::utf8View;

QList<ConnectionImportSource> EngineAdapter::connectionImportSources() {
    QList<ConnectionImportSource> sources;
    for (const auto& source : connection_import_sources())
        sources.push_back({fromRust(source.title), fromRust(source.path)});
    return sources;
}

ConnectionImport EngineAdapter::readConnectionImport(const QString& path, const QString& password,
                                                     const QList<SavedProfile>& saved) {
    rust::Vec<ProfileDto> known;
    known.reserve(static_cast<std::size_t>(saved.size()));
    for (const auto& profile : saved)
        known.push_back(profileDto(profile));
    const auto bytes = path.toUtf8();
    const auto secret = password.toUtf8();
    d_->connectionImport.emplace(
        connection_import_read(utf8View(bytes), utf8View(secret), std::move(known)));
    const auto shown = connection_import_shown(**d_->connectionImport);
    ConnectionImport import{{},
                            fromRust(shown.notes),
                            fromRust(shown.error),
                            fromRust(shown.password_note),
                            shown.has_passwords,
                            shown.locked};
    import.rows.reserve(static_cast<qsizetype>(shown.rows.size()));
    for (const auto& row : shown.rows)
        import.rows.push_back({fromRust(row.name), fromRust(row.driver), fromRust(row.address),
                               fromRust(row.folder), fromRust(row.status), row.available,
                               row.selected});
    return import;
}

void EngineAdapter::importConnections(const QList<quint32>& rows, bool passwords, quint64 token) {
    if (!d_->connectionImport)
        return;
    rust::Vec<std::uint32_t> chosen;
    for (const auto row : rows)
        chosen.push_back(row);
    finishProfileSubmit(
        profile_import(*d_->engine, **d_->connectionImport, std::move(chosen), passwords, token),
        token);
}

void EngineAdapter::undoConnectionImport(const QStringList& profiles, const QStringList& folders,
                                         quint64 token) {
    finishProfileSubmit(
        profile_import_undo(*d_->engine, toRustStrings(profiles), toRustStrings(folders), token),
        token);
}

void EngineAdapter::forgetConnectionImport() {
    d_->connectionImport.reset();
}
}
