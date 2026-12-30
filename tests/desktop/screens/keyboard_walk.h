#pragma once

#include <QStringList>
#include <QWidget>

namespace choscordb::test {
[[nodiscard]] QStringList unnamedControls(const QWidget& surface);
[[nodiscard]] QStringList unevenRows(const QWidget& surface);
[[nodiscard]] QStringList repeatedFailures(const QWidget& surface);
bool comesToRest(QWidget& surface);
QStringList keyboardProblems(QWidget& surface);
}
