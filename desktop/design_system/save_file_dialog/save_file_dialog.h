#pragma once
#include <QString>

class QWidget;

namespace choscordb::design {
enum class ReplaceQuestion { InPicker, LeftToCaller };
QString chooseSaveFile(QWidget* parent, const QString& title, const QString& suggested,
                       const QString& extension, ReplaceQuestion question);
}
