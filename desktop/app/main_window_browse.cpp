#include "app/main_window.h"
#include "app/navigator_controller.h"
#include "app/query_workspace.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include <QSignalBlocker>

namespace choscordb {
void MainWindow::syncVisibleProfiles() {
    QList<quint64> ordered;
    std::optional<quint64> firstUsable;
    const QSignalBlocker selectionBlocked(savedConnectionsList_->selectionModel());
    QStringList shown;
    for (int row = 0; row < savedConnectionsList_->count(); ++row) {
        auto* item = savedConnectionsList_->connectionItem(row);
        const auto profile = ConnectionTree::profile(*item);
        const auto id = profile.id;
        const bool selected = selectedProfileIds_.contains(id);
        item->setSelected(selected);
        item->setData(0, Qt::AccessibleDescriptionRole,
                      selected ? tr("Shown in the object navigator")
                               : tr("Hidden from the object navigator"));
        if (selected)
            shown.append(id);
    }
    for (auto file = dataFiles_.cbegin(); file != dataFiles_.cend(); ++file)
        if (selectedProfileIds_.contains(file.key()))
            shown.append(file.key());
    for (const auto& profileId : std::as_const(shown)) {
        if (pendingBrowseProfiles_.contains(profileId)) {
            ordered.append(pendingBrowseProfiles_.value(profileId).placeholder);
            continue;
        }
        std::optional<quint64> session;
        const auto preferred = selectedSessionIds_.value(profileId, 0);
        for (const auto& live : workspace_->liveConnections()) {
            const auto id = live.id;
            if (id == preferred && workspace_->profileIdForConnection(id) == profileId) {
                session = id;
                sessionProfileIds_.insert(id, profileId);
                break;
            }
        }
        if (!session)
            for (const auto& live : workspace_->liveConnections()) {
                const auto id = live.id;
                if (workspace_->profileIdForConnection(id) == profileId &&
                    !retiredBrowseConnections_.contains(id)) {
                    session = id;
                    sessionProfileIds_.insert(id, profileId);
                    break;
                }
            }
        if (session) {
            ordered.append(*session);
            if (!firstUsable)
                firstUsable = session;
        }
    }
    if (!browsingConnection_ || !ordered.contains(*browsingConnection_))
        browsingConnection_ = firstUsable;
    if (navigatorController_)
        navigatorController_->setVisibleConnections(ordered);
}

void MainWindow::showSession(const QString& profileId, quint64 connection) {
    selectedProfileIds_.insert(profileId);
    retiredBrowseConnections_.remove(connection);
    selectedSessionIds_.insert(profileId, connection);
    browsingConnection_ = connection;
    syncVisibleProfiles();
    emit browsingConnectionChanged(connection);
}

void MainWindow::browseProfile(const SavedProfile& profile, const ProfileSecretDrafts& secrets) {
    settleConnectFailure(profile.id);
    selectedProfileIds_.insert(profile.id);
    for (const auto& live : workspace_->liveConnections()) {
        const auto id = live.id;
        if (workspace_->profileIdForConnection(id) == profile.id) {
            showSession(profile.id, id);
            return;
        }
    }
    const quint64 placeholder = --nextPendingPlaceholder_;
    pendingBrowseProfiles_.insert(profile.id,
                                  PendingBrowse{placeholder, std::nullopt, profile.name});
    if (navigatorController_)
        navigatorController_->setPendingConnection(placeholder, profile.name);
    syncVisibleProfiles();
    submittingBrowseProfileId_ = profile.id;
    submissionError_.clear();
    submittingBrowseProfile_ = true;
    const auto submitted = workspace_->connectSavedProfile(profile, secrets);
    submittingBrowseProfile_ = false;
    submittingBrowseProfileId_.clear();
    if (submitted) {
        if (pendingBrowseProfiles_.contains(profile.id))
            pendingBrowseProfiles_[profile.id].connection = submitted;
        return;
    }
    takePendingBrowse(profile.id);
    selectedProfileIds_.remove(profile.id);
    syncVisibleProfiles();
    if (submissionError_.isEmpty())
        reportNotice(
            tr("Finish or cancel active database work before connecting to %1.").arg(profile.name));
    else
        reportConnectFailure(profile.id, EngineAdapter::failureMessage(
                                             tr("Could not connect to %1").arg(profile.name),
                                             submissionError_, RecoveryHint::CheckConnection));
}

void MainWindow::reportConnectFailure(const QString& profileId, const QString& message) {
    connectFailures_.insert(profileId, message);
    reportError(message);
}

void MainWindow::settleConnectFailure(const QString& profileId) {
    if (const auto message = connectFailures_.take(profileId); !message.isEmpty())
        clearNotice(message);
}

void MainWindow::askForPassword(const SavedProfile& profile, const QString& reason) {
    auto* dialog = new TextPromptDialog({.objectName = "connectionPassword",
                                         .title = tr("Enter the password for %1").arg(profile.name),
                                         .description = reason,
                                         .label = tr("Password"),
                                         .text = {},
                                         .accept = tr("Connect"),
                                         .secret = true,
                                         .option = tr("Save password")},
                                        {}, this);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    connect(dialog, &TextPromptDialog::applied, this,
            [this, profile](const QString& password, bool save) {
                ProfileSecretDrafts secrets;
                secrets.database = password;
                secrets.databaseModified = true;
                if (save) {
                    auto saved = secrets;
                    saved.saveCredentials = true;
                    unsavedPasswords_.insert(profile.id, {profile, saved});
                }
                browseProfile(profile, secrets);
            });
    dialog->open();
}

void MainWindow::savePassword(const QString& profileId) {
    if (!unsavedPasswords_.contains(profileId))
        return;
    const auto [profile, secrets] = unsavedPasswords_.take(profileId);
    workspace_->adapter()->saveProfileDraft(profile, secrets,
                                            trackProfileChange(tr("Could not save the password")));
}

void MainWindow::deleteSavedConnection(const SavedProfile& profile) {
    if (ConfirmationDialog::confirm(
            this, tr("Delete connection"),
            tr("Delete the saved connection “%1” and its saved password?").arg(profile.name),
            tr("Delete"), ConfirmationDialog::Consequence::Destructive))
        workspace_->adapter()->deleteProfile(
            profile.id, trackProfileChange(tr("Could not delete the connection")));
}

void MainWindow::offerDeleteUndo(const QString& profileId, const QString& warning) {
    const auto undo = [this, profileId] {
        workspace_->adapter()->undoDeleteProfile(
            profileId, trackProfileChange(tr("Could not restore the connection")));
    };
    toast_->showToast(tr("Connection deleted"), warning,
                      warning.isEmpty() ? ToastVariant::Success : ToastVariant::Warning,
                      {tr("Undo"), undo});
}

std::optional<QString> MainWindow::editableProfile() const {
    const auto connection = currentConnection();
    auto id = connection ? workspace_->profileIdForConnection(*connection) : QString();
    if (id.isEmpty() || dataFiles_.contains(id))
        return std::nullopt;
    return id;
}
}
