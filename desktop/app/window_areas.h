#pragma once

#include <QList>

class QWidget;

namespace choscordb {
void appendAreasOf(QList<QWidget*>& areas, const QWidget& container);
QWidget* orderTabsAfter(QWidget* previous, const QWidget& container);
bool focusNextArea(const QList<QWidget*>& areas, int step);
}
