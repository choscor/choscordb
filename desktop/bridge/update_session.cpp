#include "bridge/update_session.h"

#include "bridge/rust_text.h"
#include <utility>

namespace choscordb {
namespace {
using bridge_detail::byteView;
using bridge_detail::fromRust;
using bridge_detail::utf8View;

struct LaunchTarget {
    QByteArray appImage = QString::fromLocal8Bit(qgetenv("APPIMAGE")).toUtf8();
    QByteArray invoked = QString::fromLocal8Bit(qgetenv("ARGV0")).toUtf8();
};
}

struct UpdateSession::State {
    rust::Box<RustUpdateSession> session;
};

UpdateSession::UpdateSession(const UpdateSource& source)
    : state_(new State{update_session_new(utf8View(source.feedBase), byteView(source.publicKey),
                                          utf8View(source.platform), utf8View(source.architecture),
                                          utf8View(source.repository))}) {}
UpdateSession::UpdateSession(const QString& failingFeedUrl)
    : state_(new State{update_session_new_failure_fixture(utf8View(failingFeedUrl.toUtf8()))}) {}
UpdateSession::~UpdateSession() = default;

void UpdateSession::beginCheck() const {
    update_session_begin_check(*state_->session);
}
UpdateCheck UpdateSession::check(const QString& baseline) const {
    const auto version = baseline.toUtf8();
    const auto dto = update_session_check(*state_->session, utf8View(version));
    UpdateCheck result{.record = {}, .error = fromRust(dto.error)};
    if (dto.found)
        result.record = UpdateRecord{fromRust(dto.record.version), QUrl(fromRust(dto.record.url)),
                                     fromRust(dto.record.notes)};
    return result;
}
UpdateDownload UpdateSession::download() const {
    const LaunchTarget target;
    const auto dto = update_session_download(*state_->session, utf8View(target.appImage),
                                             utf8View(target.invoked));
    return {dto.success, dto.cancelled, dto.staging_unavailable, fromRust(dto.error)};
}
UpdateProgress UpdateSession::progress() const {
    const auto dto = update_session_progress(*state_->session);
    return {dto.known ? std::optional(int(dto.permille)) : std::nullopt, dto.verifying};
}
UpdateInstall UpdateSession::install(qint64 parentPid) const {
    const LaunchTarget target;
    const auto dto = update_session_install(*state_->session, utf8View(target.appImage),
                                            utf8View(target.invoked), uint32_t(parentPid));
    return {dto.success, dto.invalid_package, fromRust(dto.error)};
}
void UpdateSession::cancel() const {
    update_session_cancel(*state_->session);
}
void UpdateSession::discardStaged() const {
    update_session_discard_staged(*state_->session);
}

std::chrono::seconds updateCheckInterval() {
    return std::chrono::seconds(update_check_interval_seconds());
}
std::chrono::milliseconds updateProgressPollInterval() {
    return std::chrono::milliseconds(update_progress_poll_milliseconds());
}
std::chrono::milliseconds updateStartupCheckDelay() {
    return std::chrono::milliseconds(update_startup_check_delay_milliseconds());
}
bool takeWindowsUpdateFailure() {
    return update_take_windows_failure_marker();
}
SavedUpdateConsent loadUpdateConsent(const QString& directory, const QString& legacyIni) {
    const auto path = directory.toUtf8();
    const auto dto = legacyIni.isEmpty()
                         ? update_consent_load_native(utf8View(path))
                         : update_consent_load_legacy_ini(
                               utf8View(path), bridge_detail::toRustStrings({legacyIni}));
    return {dto.has_value ? std::optional(dto.value) : std::nullopt, fromRust(dto.error)};
}
QString saveUpdateConsent(const QString& directory, bool enabled) {
    const auto path = directory.toUtf8();
    return fromRust(update_consent_save(utf8View(path), enabled));
}
UpdateHelperResult runLinuxUpdateHelper(const QStringList& arguments, const QByteArray& publicKey,
                                        const QString& version, const QByteArray& repository) {
    const LaunchTarget target;
    const auto installed = version.toUtf8();
    const auto dto = update_run_linux_helper(
        bridge_detail::toRustStrings(arguments), byteView(publicKey), utf8View(installed),
        utf8View(repository), utf8View(target.appImage), utf8View(target.invoked));
    return {dto.success, fromRust(dto.error), QUrl(fromRust(dto.manual_url))};
}
}
