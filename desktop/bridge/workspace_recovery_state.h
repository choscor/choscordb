#pragma once
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"

namespace choscordb {
class WorkspaceRecoveryState final {
  public:
    using Event = RecoveryEventDto;
    using Effect = RecoveryEffectDto;
    struct Step {
        bool allowed = false;
        Effect effect = Effect::None;
    };

    WorkspaceRecoveryState() : recovery_(workspace_recovery_new()) {}

    Step step(Event event, bool fileBusy) {
        const auto next = workspace_recovery_step(*recovery_, event, fileBusy);
        return {next.allowed, next.effect};
    }
    [[nodiscard]] RecoveryStatusDto status() const { return workspace_recovery_status(*recovery_); }

  private:
    rust::Box<RustWorkspaceRecovery> recovery_;
};
}
