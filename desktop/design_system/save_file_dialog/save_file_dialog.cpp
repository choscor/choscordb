#include "design_system/save_file_dialog/save_file_dialog.h"
#include <QFileDialog>

namespace choscordb::design {
QString chooseSaveFile(QWidget* parent, const QString& title, const QString& suggested,
                       const QString& extension, ReplaceQuestion question) {
    const auto filter =
        extension.isEmpty()
            ? QString()
            : QFileDialog::tr("%1 files (*.%2);;All files (*)").arg(extension.toUpper(), extension);
    QFileDialog dialog(parent, title, suggested, filter);
    dialog.setOption(QFileDialog::DontConfirmOverwrite, question == ReplaceQuestion::LeftToCaller);
    dialog.setAcceptMode(QFileDialog::AcceptSave);
    dialog.setDefaultSuffix(extension);
    dialog.selectFile(suggested);
    return dialog.exec() == QDialog::Accepted ? dialog.selectedFiles().constFirst() : QString();
}
}
