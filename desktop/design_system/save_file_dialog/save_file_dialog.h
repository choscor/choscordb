#pragma once
#include <QString>

class QWidget;

namespace choscordb::design {
QString chooseSaveFile(QWidget* parent, const QString& title, const QString& suggested,
                       const QString& filter, const QString& suffix);
}
