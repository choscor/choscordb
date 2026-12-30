#include "app/error_feedback.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "widgets/connection_tree/connection_tree.h"
#include <QKeyEvent>
#include <QLabel>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
void MainWindow::reportError(const QString& message) {
    showFailure(this, message);
}
void MainWindow::reportFailure(const QString& failure, const QString& detail, RecoveryHint hint) {
    reportError(EngineAdapter::failureMessage(failure, detail, hint));
}
void MainWindow::showInternalFaults() {
    connect(workspace_->adapter(), &EngineAdapter::internalFault, this,
            [this](const QString& error) {
                QWidget* dialog = design::DialogPresentation::activeDialog(this);
                showFailure(dialog ? dialog : this, error);
            });
}
void MainWindow::reportNotice(const QString& message, ToastVariant variant) {
    showNotice(this, message, variant);
}
void MainWindow::clearNotice(const QString& message) {
    choscordb::clearNotice(this, message);
}

bool MainWindow::eventFilter(QObject* watched, QEvent* event) {
    if (watched == savedConnectionsList_.data() && event->type() == QEvent::KeyPress) {
        const auto* key = static_cast<QKeyEvent*>(event);
        if ((key->key() == Qt::Key_Space || key->key() == Qt::Key_Select ||
             key->key() == Qt::Key_Return || key->key() == Qt::Key_Enter) &&
            key->modifiers() == Qt::NoModifier && activateFocusedSavedProfile_) {
            activateFocusedSavedProfile_();
            return true;
        }
    }
    return QMainWindow::eventFilter(watched, event);
}

}
