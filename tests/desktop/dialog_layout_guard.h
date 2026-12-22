#pragma once

#include <QStringList>
#include <QWidget>

namespace choscordb::test {
QStringList widgetLayoutProblems(const QWidget& surface);
QStringList dialogLayoutProblems(const QWidget& dialog);
}
