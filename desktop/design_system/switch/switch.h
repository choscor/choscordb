#pragma once

#include <QString>

class QCheckBox;
class QWidget;

namespace choscordb::design {

QCheckBox* createSwitch(const QString& text, QWidget* parent);

}
