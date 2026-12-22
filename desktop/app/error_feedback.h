#pragma once
#include "design_system/toast_region/toast_region.h"
#include <QString>
class QWidget;
namespace choscordb {
void showNotice(QWidget* context, const QString& message, ToastVariant variant);
void showFailure(QWidget* context, const QString& message);
void showBlocked(QWidget* context, const QString& message);
void clearNotice(QWidget* context, const QString& message);
}
