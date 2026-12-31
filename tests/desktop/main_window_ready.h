#pragma once

#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/workspace_recovery.h"

[[nodiscard]] inline bool mainWindowReady(const choscordb::MainWindow& window) {
    const auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>();
    const auto* appearance = window.findChild<choscordb::AppearanceController*>();
    return (!recovery || recovery->isReady()) && appearance && appearance->isReady();
}
