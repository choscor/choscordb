#pragma once

#include "design_system/icons.h"

#include <QString>

class QWidget;

namespace choscordb::design {

class Text;

enum class PanelStateKind { Hidden, Empty, NoMatch, Failed };

Text* createPanelStateText(const QString& text, QWidget* parent);
QWidget* createIconPanelState(Icon icon, Text* label, QWidget* parent);
void showPanelState(Text* label, PanelStateKind kind, const QString& text);

}
