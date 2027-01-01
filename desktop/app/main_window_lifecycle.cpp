#include "app/main_window.h"

#include "app/appearance_controller.h"
#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/main_window_widgets.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QDockWidget>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QMessageBox>
#include <QPushButton>
#include <QSplitter>
#include <QStackedWidget>
#include <QTabWidget>
#include <QTimer>
#include <QToolBar>
#include <QWidget>
#include <memory>
#include <utility>

namespace choscordb {
void MainWindow::open() {
    if (appearance_->isReady())
        return show();
    connect(appearance_, &AppearanceController::readyChanged, this, &QWidget::show,
            Qt::SingleShotConnection);
}
void MainWindow::showRestoredTabs(bool hasTabs) {
    screens_->setCurrentIndex(static_cast<int>(hasTabs ? Screen::Sql : Screen::Start));
    if (auto* object = qobject_cast<ObjectExplorer*>(editors_->currentWidget()))
        object->activateRestoredObject();
    if (hasTabs && editors_->currentWidget())
        editors_->currentWidget()->setFocus();
}
void MainWindow::connectLifecycle(const Ui& ui, const QString& storagePath) {
    const auto navigator = ui.navigator;
    const auto sidebarPanels = ui.sidebarPanels;
    const auto resetLayout = ui.resetLayout;
    const auto toolbar = ui.toolbar;
    const auto splitter = ui.splitter;
    const auto workspaceTabs = ui.workspaceTabs;
    const auto toolbarHost = ui.toolbarHost;
    const auto toast = ui.toast;
    if (!storagePath.isEmpty()) {
        recovery_ = new WorkspaceRecoveryController(editors_, [this] { return addEditor(); }, this);
        recovery_->setObjectFactory([this](const SavedWorkspaceTab& tab) -> QWidget* {
            auto* explorer = initialObjectExplorer_;
            initialObjectExplorer_ = nullptr;
            if (!explorer)
                explorer = makeObjectExplorer();
            explorer->setProperty("objectProfileId", tab.profileId);
            explorer->setProperty("objectConnection", QVariant::fromValue<qulonglong>(0));
            explorer->setProperty("objectId", tab.objectId);
            explorer->setProperty("objectType", tab.objectType);
            explorer->setProperty("objectLabel", tab.label);
            explorer->restoreObject(std::nullopt, tab.objectId, tab.label, tab.objectType);
            explorer->selectPane(int(EngineAdapter::savedObjectPane(tab.pane)));
            return explorer;
        });
        auto* recoveryMenu = findChild<QMenu*>("workspaceRecoveryMenu", Qt::FindDirectChildrenOnly);
        recoveryMenu->menuAction()->setVisible(true);
        auto* retry = recoveryMenu->addAction(tr("Retry workspace recovery"));
        retry->setObjectName("retryWorkspaceRecovery");
        auto* startNew = recoveryMenu->addAction(tr("Start new workspace"));
        startNew->setObjectName("startNewWorkspace");
        auto* discardClose = recoveryMenu->addAction(tr("Close without recovery"));
        discardClose->setObjectName("closeWithoutRecovery");
        auto* cancelClose = recoveryMenu->addAction(tr("Keep workspace open"));
        cancelClose->setObjectName("cancelRecoveryClose");
        auto* recoveryHeader = new QWidget;
        recoveryHeader->setObjectName("workspaceToolbar");
        auto* recoveryHeaderLayout = new QHBoxLayout(recoveryHeader);
        recoveryHeaderLayout->setContentsMargins(0, 0, 0, 0);
        recoveryHeaderLayout->setSpacing(0);
        recoveryHeaderLayout->addWidget(toolbarHost, 1);
        workspaceTabs->workspaceBar()->setHeader(recoveryHeader);
        for (auto* action : {retry, startNew, discardClose, cancelClose})
            action->setEnabled(false);
        const auto showRecovery = [toolbar, retry] {
            toolbar->setEnabled(false);
            retry->setEnabled(true);
        };
        const auto hideRecovery = [toolbar, toast, retry, startNew, discardClose, cancelClose] {
            toast->clearPinnedToast();
            for (auto* action : {retry, startNew, discardClose, cancelClose})
                action->setEnabled(false);
            toolbar->setEnabled(true);
        };
        connect(retry, &QAction::triggered, recovery_, &WorkspaceRecoveryController::retry);
        connect(startNew, &QAction::triggered, recovery_, &WorkspaceRecoveryController::startEmpty);
        connect(startNew, &QAction::triggered, this, [this, hideRecovery, workspaceTabs] {
            if (!recovery_->isReady())
                return;
            workspaceTabs->workspaceBar()->setProperty("recoveryActive", false);
            workspaceTabs->workspaceBar()->setHeaderVisible(
                qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr);
            hideRecovery();
        });
        connect(discardClose, &QAction::triggered, recovery_,
                &WorkspaceRecoveryController::closeWithoutRecovery);
        connect(cancelClose, &QAction::triggered, this, [this, hideRecovery, workspaceTabs] {
            updateInstall_ = {};
            appearanceCloseApproved_ = false;
            workspaceTabs->workspaceBar()->setProperty("recoveryActive", false);
            workspaceTabs->workspaceBar()->setHeaderVisible(
                qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr);
            if (!editors_->count())
                screens_->setCurrentIndex(static_cast<int>(Screen::Start));
            hideRecovery();
            recovery_->cancelClose();
        });
        connect(recovery_, &WorkspaceRecoveryController::mutationEnabled, this,
                [this](bool enabled) {
                    documentsEditable_ = enabled;
                    findChild<QMenu*>("editMenu")->setEnabled(enabled);
                    syncTabCommands();
                });
        connect(recovery_, &WorkspaceRecoveryController::restoreTabsRequested,
                workspace_->adapter(), &EngineAdapter::restoreWorkspaceTabs);
        connect(recovery_, &WorkspaceRecoveryController::saveTabsRequested, workspace_->adapter(),
                &EngineAdapter::saveWorkspaceTabs);
        connect(workspace_->adapter(), &EngineAdapter::workspaceTabsRestored, recovery_,
                &WorkspaceRecoveryController::restoredTabs);
        connect(workspace_->adapter(), &EngineAdapter::workspaceSaved, recovery_,
                &WorkspaceRecoveryController::saved);
        connect(workspace_->adapter(), &EngineAdapter::recoveryFailed, recovery_,
                &WorkspaceRecoveryController::failed);
        connect(recovery_, &WorkspaceRecoveryController::persistenceSucceeded, this,
                [this, hideRecovery, workspaceTabs] {
                    workspaceTabs->workspaceBar()->setProperty("recoveryActive", false);
                    workspaceTabs->workspaceBar()->setHeaderVisible(
                        qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr);
                    hideRecovery();
                });
        connect(recovery_, &WorkspaceRecoveryController::errorOccurred, this,
                [this, showRecovery, toast, startNew, discardClose, cancelClose,
                 workspaceTabs](const QString& error, bool closing) {
                    if (closing && updateInstall_) {
                        updateInstall_ = {};
                        appearanceCloseApproved_ = false;
                        recoveryCloseApproved_ = false;
                        recovery_->cancelClose();
                        reportNotice(tr("Update postponed: %1").arg(error));
                        return;
                    }
                    const auto title = closing ? tr("Could not save workspace before closing")
                                       : recovery_->isReady()
                                           ? tr("Could not save workspace for recovery")
                                           : tr("Could not restore workspace");
                    toast->showPinnedToast(
                        title, tr("%1\nRecovery actions: Help → Workspace recovery.").arg(error),
                        ToastVariant::Danger);
                    startNew->setEnabled(!closing && !recovery_->isReady());
                    discardClose->setEnabled(closing);
                    cancelClose->setEnabled(closing);
                    showRecovery();
                    workspaceTabs->workspaceBar()->setProperty("recoveryActive", true);
                    screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
                    workspaceTabs->workspaceBar()->setHeaderVisible(true);
                });
        connect(recovery_, &WorkspaceRecoveryController::closeReady, this, [this] {
            recoveryCloseApproved_ = true;
            QTimer::singleShot(0, this, [this] { close(); });
        });
        connect(recovery_, &WorkspaceRecoveryController::mutationEnabled, search_,
                &QWidget::setEnabled);
        connect(recovery_, &WorkspaceRecoveryController::restoreCompleted, this,
                &MainWindow::showRestoredTabs);
    }
    appearance_ = new AppearanceController(theme_, workspace_->adapter(), this, navigator, splitter,
                                           {findChild<QAction*>("toggleSidebar"),
                                            sidebarPanels,
                                            {findChild<QAbstractButton*>("sidebarConnections"),
                                             findChild<QAbstractButton*>("sidebarSaved"),
                                             findChild<QAbstractButton*>("sidebarHistory")}},
                                           resultColumnWidths_);
    preferences_->setAppearanceController(appearance_);
    connect(resetLayout, &QAction::triggered, appearance_, &AppearanceController::resetLayout);
    connect(appearance_, &AppearanceController::warningChanged, this,
            [this, shown = std::make_shared<QString>()](const QString& warning) {
                clearNotice(std::exchange(*shown, warning));
                if (!warning.isEmpty())
                    reportNotice(warning);
            });
    const auto closeNotice = std::make_shared<QString>();
    connect(appearance_, &AppearanceController::flushFailed, this,
            [this, closeNotice](const QString& error) {
                updateInstall_ = {};
                appearanceCloseApproved_ = false;
                *closeNotice = tr("Close postponed: %1").arg(error);
                reportNotice(*closeNotice);
            });
    connect(appearance_, &AppearanceController::flushReady, this, [this, closeNotice] {
        clearNotice(std::exchange(*closeNotice, {}));
        appearanceCloseApproved_ = true;
        QTimer::singleShot(0, this, [this] { close(); });
    });
    connectHistory(ui);
    connect(workspace_->adapter(), &EngineAdapter::shutdownReady, this, [this] {
        databaseClosePending_ = false;
        databaseCloseApproved_ = true;
        QTimer::singleShot(0, this, [this] { close(); });
    });
    connect(workspace_->adapter(), &EngineAdapter::shutdownFailed, this,
            [this](const QString& error, bool retryable) {
                QTimer::singleShot(0, this, [this, error, retryable] {
                    setEnabled(true);
                    if (updateInstall_) {
                        updateInstall_ = {};
                        databaseClosePending_ = false;
                        appearanceCloseApproved_ = false;
                        recoveryCloseApproved_ = false;
                        if (recovery_)
                            recovery_->cancelClose();
                        workspace_->cancelShutdown();
                        reportNotice(tr("Update postponed: %1").arg(error));
                        return;
                    }
                    ConfirmationDialog box(QMessageBox::Warning, tr("History could not be flushed"),
                                           error, QMessageBox::Cancel, this);
                    box.setTextFormat(Qt::PlainText);
                    auto* discard = box.addActionButton(
                        tr("Close without history"), ConfirmationDialog::Consequence::Destructive);
                    auto* retry = retryable
                                      ? box.addActionButton(tr("Retry"),
                                                            ConfirmationDialog::Consequence::Safe)
                                      : nullptr;
                    box.setDefaultButton(QMessageBox::Cancel);
                    box.exec();
                    if (retry && box.clickedButton() == retry) {
                        setEnabled(false);
                        workspace_->beginShutdown();
                    } else if (box.clickedButton() == discard) {
                        workspace_->shutdown();
                        databaseCloseApproved_ = true;
                        databaseClosePending_ = false;
                        QTimer::singleShot(0, this, [this] { close(); });
                    } else {
                        databaseClosePending_ = false;
                        appearanceCloseApproved_ = false;
                        recoveryCloseApproved_ = false;
                        if (recovery_)
                            recovery_->cancelClose();
                        workspace_->cancelShutdown();
                    }
                });
            });
}
}
