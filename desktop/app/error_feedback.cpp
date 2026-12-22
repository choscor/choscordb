#include "app/error_feedback.h"
#include <QCoreApplication>
namespace choscordb {
void showNotice(QWidget* context, const QString& message, ToastVariant variant) {
    if (auto* toast = windowToast(context))
        toast->showReplacingToast(
            variant == ToastVariant::Danger
                ? QCoreApplication::translate("choscordb::ToastRegion", "Error")
                : QCoreApplication::translate("choscordb::ToastRegion", "Warning"),
            message, variant);
}
void showFailure(QWidget* context, const QString& message) {
    showNotice(context, message, ToastVariant::Danger);
}
void showBlocked(QWidget* context, const QString& message) {
    showNotice(context, message, ToastVariant::Warning);
}
void clearNotice(QWidget* context, const QString& message) {
    if (auto* toast = windowToast(context))
        toast->clearReplacingToast(message);
}
}
