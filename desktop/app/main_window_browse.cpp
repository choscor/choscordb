#include "app/main_window.h"
#include "app/navigator_controller.h"
#include "app/query_workspace.h"
#include <QListWidget>
#include <QSignalBlocker>

namespace choscordb {
void MainWindow::syncVisibleProfiles() {
    QList<quint64> ordered;
    std::optional<quint64> firstUsable;
    const QSignalBlocker selectionBlocked(savedConnectionsList_->selectionModel());
    QStringList shown;
    for (int row = 0; row < savedConnectionsList_->count(); ++row) {
        auto* item = savedConnectionsList_->item(row);
        const auto profile = item->data(Qt::UserRole).value<SavedProfile>();
        const auto id = profile.id;
        const bool selected = selectedProfileIds_.contains(id);
        item->setSelected(selected);
        item->setData(Qt::AccessibleDescriptionRole, selected
                                                         ? tr("Shown in the object navigator")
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

void MainWindow::browseProfile(const SavedProfile& profile) {
    selectedProfileIds_.insert(profile.id);
    for (const auto& live : workspace_->liveConnections()) {
        const auto id = live.id;
        if (workspace_->profileIdForConnection(id) == profile.id) {
            retiredBrowseConnections_.remove(id);
            selectedSessionIds_.insert(profile.id, id);
            browsingConnection_ = id;
            syncVisibleProfiles();
            emit browsingConnectionChanged(id);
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
    const auto submitted = workspace_->connectSavedProfile(profile);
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
        reportFailure(tr("Could not connect to %1").arg(profile.name), submissionError_,
                      RecoveryHint::CheckConnection);
}

std::optional<QString> MainWindow::editableProfile() const {
    const auto connection = currentConnection();
    const auto id = connection ? workspace_->profileIdForConnection(*connection) : QString();
    if (id.isEmpty() || dataFiles_.contains(id))
        return std::nullopt;
    return id;
}
}
