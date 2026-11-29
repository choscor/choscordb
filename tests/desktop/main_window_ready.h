#pragma once

#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/workspace_recovery.h"

[[nodiscard]] inline bool mainWindowReady(const choscordb::MainWindow& window) {
    const auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>();
    if (!recovery)
        return true;
    const auto* appearance = window.findChild<choscordb::AppearanceController*>();
    return recovery->isReady() && appearance && appearance->isReady();
}
