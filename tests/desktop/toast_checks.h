#pragma once

#include "design_system/toast_region/toast_region.h"

#include <QAbstractButton>

inline QString toastMessage(const QWidget* context) {
    const auto* toast = context->window()->findChild<choscordb::ToastRegion*>("toastRegion");
    return toast && !toast->isHidden() ? toast->accessibleDescription() : QString();
}

inline bool dismissToast(const QWidget* context) {
    const auto* toast = context->window()->findChild<choscordb::ToastRegion*>("toastRegion");
    auto* dismiss = toast ? toast->findChild<QAbstractButton*>("toastDismiss") : nullptr;
    if (!dismiss)
        return false;
    dismiss->click();
    return true;
}
