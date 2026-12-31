#include "app/main_window.h"

#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/menu/menu.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/connection_import_dialog/connection_import_dialog.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include <QAction>
#include <QMenu>

namespace choscordb {
quint64 MainWindow::trackProfileChange(const QString& failure, bool relists) {
    const auto token = nextRequestToken();
    profileChanges_.insert(token, {failure, relists});
    return token;
}

void MainWindow::connectConnectionFolders(ConnectionTree* connections) {
    auto* adapter = workspace_->adapter();
    connect(adapter, &EngineAdapter::profileFailed, this,
            [this](quint64 token, const QString& error) {
                if (const auto change = profileChanges_.take(token); !change.failure.isEmpty())
                    reportFailure(change.failure, error, RecoveryHint::Retry);
            });
    connect(connections, &ConnectionTree::moveRequested, this,
            [this, adapter](const QString& profile, const QString& folder) {
                adapter->moveProfileToFolder(
                    profile, folder, trackProfileChange(tr("Could not move the connection")));
            });
    connect(connections, &ConnectionTree::folderCollapsed, this,
            [this, adapter](const QString& folder, bool collapsed) {
                adapter->collapseProfileFolder(
                    folder, collapsed,
                    trackProfileChange(tr("Could not save the folder state"), false));
            });
    connect(findChild<QAction*>("newFolder"), &QAction::triggered, this,
            [this] { promptConnectionFolder({}, {}); });
    connect(findChild<QAction*>("importConnections"), &QAction::triggered, this,
            &MainWindow::importConnections);
}

void MainWindow::addConnectionCommands() {
    addMenuItem("newFolder", tr("New connection folder…"));
    addMenuItem("importConnections", tr("Import connections…"));
}

void MainWindow::addConnectionChoices(QMenu* menu) const {
    for (const auto* name : {"newFolder", "importConnections"})
        menu->addAction(findChild<QAction*>(name));
}

void MainWindow::importConnections() {
    auto* dialog = new ConnectionImportDialog(workspace_->adapter(), this);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    connect(dialog, &ConnectionImportDialog::imported, this,
            [this](const QStringList& profiles, const QStringList& folders) {
                const auto undo = [this, profiles, folders] {
                    workspace_->adapter()->undoConnectionImport(
                        profiles, folders, trackProfileChange(tr("Could not undo the import")));
                };
                toast_->showToast(tr("Import complete"),
                                  profiles.size() == 1
                                      ? tr("Imported 1 connection.")
                                      : tr("Imported %1 connections.").arg(profiles.size()),
                                  ToastVariant::Success, {tr("Undo"), undo});
            });
    dialog->open();
}

void MainWindow::promptConnectionFolder(const ProfileFolder& folder, const QString& profile) {
    const bool creates = folder.id.isEmpty();
    auto* dialog = new TextPromptDialog(
        {"connectionFolderPrompt", creates ? tr("New folder") : tr("Rename folder"),
         creates ? tr("Make a folder for connections.") : tr("Give the folder a new name."),
         tr("Name"), folder.name, creates ? tr("Create folder") : tr("Rename")},
        [folders = savedConnectionsList_->folders(), id = folder.id](const QString& name) {
            return EngineAdapter::profileFolderNameError(folders, id, name);
        },
        this);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    connect(dialog, &TextPromptDialog::applied, this,
            [this, creates, id = folder.id, profile](const QString& name) {
                workspace_->adapter()->saveProfileFolder(
                    id, name, profile,
                    trackProfileChange(creates ? tr("Could not create the folder")
                                               : tr("Could not rename the folder")));
            });
    dialog->open();
}

void MainWindow::showConnectionFolderMenu(const ConnectionTree& connections,
                                          const QTreeWidgetItem& item, const QPoint& position) {
    const ProfileFolder folder{ConnectionTree::folderId(item), item.text(0)};
    const bool empty = item.childCount() == 0;
    auto* menu = new QMenu(savedConnectionsList_);
    menu->setObjectName("connectionFolderMenu");
    menu->setAttribute(Qt::WA_DeleteOnClose);
    auto* rename = menu->addAction(tr("Rename…"));
    rename->setObjectName("renameConnectionFolder");
    connect(rename, &QAction::triggered, this,
            [this, folder] { promptConnectionFolder(folder, {}); });
    menu->addAction(findChild<QAction*>("newFolder"));
    menu->addSeparator();
    auto* remove = menu->addAction(tr("Delete folder…"));
    remove->setObjectName("deleteConnectionFolder");
    connect(remove, &QAction::triggered, this, [this, folder, empty] {
        if (!empty &&
            !ConfirmationDialog::confirm(
                this, tr("Delete folder"),
                tr("Delete the folder “%1”? Its connections stay in the list.").arg(folder.name),
                tr("Delete"), ConfirmationDialog::Consequence::Destructive))
            return;
        workspace_->adapter()->deleteProfileFolder(
            folder.id, trackProfileChange(tr("Could not delete the folder")));
    });
    design::popupContextMenu(*menu, connections.viewport()->mapToGlobal(position));
}

void MainWindow::addFolderChoices(QMenu* menu, const SavedProfile& profile) {
    auto* choices = menu->addMenu(tr("Move to folder"));
    choices->setObjectName("moveToFolderMenu");
    const auto add = [this, choices, &profile](const QString& title, const QString& folder) {
        auto* action = choices->addAction(title);
        action->setCheckable(true);
        action->setChecked(profile.groupId == folder);
        action->setEnabled(!action->isChecked());
        connect(action, &QAction::triggered, savedConnectionsList_,
                [this, id = profile.id, folder] {
                    emit savedConnectionsList_->moveRequested(id, folder);
                });
    };
    const auto folders = savedConnectionsList_->folders();
    if (!folders.isEmpty())
        add(tr("No folder"), {});
    for (const auto& folder : folders)
        add(QString(folder.name).replace('&', "&&"), folder.id);
    if (!folders.isEmpty())
        choices->addSeparator();
    auto* create = choices->addAction(tr("New folder…"));
    create->setObjectName("moveToNewFolder");
    connect(create, &QAction::triggered, this,
            [this, id = profile.id] { promptConnectionFolder({}, id); });
}
}
