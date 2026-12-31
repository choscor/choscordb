#include "design_system/save_file_dialog/save_file_dialog.h"
#include <QFileDialog>

namespace choscordb::design {
QString chooseSaveFile(QWidget* parent, const QString& title, const QString& suggested,
                       const QString& filter, const QString& suffix) {
    QFileDialog dialog(parent, title, suggested, filter);
    dialog.setAcceptMode(QFileDialog::AcceptSave);
    dialog.setDefaultSuffix(suffix);
    dialog.selectFile(suggested);
    return dialog.exec() == QDialog::Accepted ? dialog.selectedFiles().constFirst() : QString();
}
}
