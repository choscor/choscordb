#include "design_system/switch/switch.h"

#include <QCheckBox>

namespace choscordb::design {

QCheckBox* createSwitch(const QString& text, QWidget* parent) {
    auto* control = new QCheckBox(text, parent);
    control->setProperty("designRole", "switch");
    return control;
}

}
