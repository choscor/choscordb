#pragma once
#include "bridge/engine_adapter.h"
#include "bridge/rust_text.h"
#include <optional>

namespace choscordb {
class UpdateFlow final {
  public:
    using Event = UpdateFlowEventDto;
    using DownloadEnd = UpdateDownloadEndDto;
    struct Step {
        bool allowed = false;
        QString error;
    };

    UpdateFlow() : flow_(update_flow_new()) {}

    [[nodiscard]] UpdaterState state() const { return state_; }
    [[nodiscard]] bool staged() const { return staged_; }
    [[nodiscard]] QString offeredVersion() const {
        return bridge_detail::fromRust(update_flow_offered_version(*flow_));
    }
    [[nodiscard]] QString baseline(const QString& installed) const {
        const auto bytes = installed.toUtf8();
        return bridge_detail::fromRust(
            update_flow_baseline(*flow_, bridge_detail::utf8View(bytes)));
    }
    Step step(Event event) { return keep(update_flow_step(*flow_, event)); }
    Step download(const QString& version) {
        const auto bytes = version.toUtf8();
        return keep(update_flow_download(*flow_, bridge_detail::utf8View(bytes)));
    }
    DownloadEnd downloaded(bool success, bool cancelled) {
        const auto end = update_flow_downloaded(*flow_, success, cancelled);
        keep(update_flow_state(*flow_));
        return end;
    }

  private:
    Step keep(const UpdateFlowStepDto& dto) {
        state_ = static_cast<UpdaterState>(dto.state);
        staged_ = dto.staged;
        return {dto.allowed, bridge_detail::fromRust(dto.error)};
    }
    rust::Box<RustUpdateFlow> flow_;
    UpdaterState state_ = UpdaterState::Idle;
    bool staged_ = false;
};

class UpdateConsentState final {
  public:
    UpdateConsentState() : consent_(update_consent_state_new()) {}
    void loaded(bool value) { update_consent_loaded(*consent_, value); }
    quint64 begin() { return update_consent_begin(*consent_); }
    void saved(quint64 generation, bool value) {
        update_consent_saved(*consent_, generation, value);
    }
    std::optional<bool> failed(quint64 generation) const {
        const auto restore = update_consent_failed(*consent_, generation);
        return restore.restore ? std::optional(restore.value) : std::nullopt;
    }

  private:
    rust::Box<RustUpdateConsent> consent_;
};
}
