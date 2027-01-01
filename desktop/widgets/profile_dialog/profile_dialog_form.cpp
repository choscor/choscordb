#include "bridge/engine_adapter.h"
#include "bridge/rust_text.h"
#include "design_system/status_line/status_line.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/profile_dialog/ssh_host_key_dialog.h"
#include "widgets/screen_state/screen_state.h"
#include <QLineEdit>
#include <QListWidget>
#include <QPushButton>
#include <QSignalBlocker>
#include <QTimer>
#include <algorithm>
#include <utility>
namespace choscordb {
bool ProfileDialog::stepForm(ProfileFormEvent event) {
    const auto next = EngineAdapter::profileFormTransition(formState_, event);
    if (next.allowed)
        formState_ = next.state;
    return next.allowed;
}

bool ProfileDialog::busy() const {
    return formState_ != ProfileFormState::Ready;
}

void ProfileDialog::connectForm() {
    auto* adapter = adapter_.data();
    connect(this, &QDialog::finished, this, &ProfileDialog::endWork);
    connect(this, &QDialog::rejected, this, [this] {
        if (!unsavedCopy_.isEmpty())
            emit copyDiscarded(std::exchange(unsavedCopy_, {}));
    });
    connect(adapter, &EngineAdapter::profilesReady, this,
            [this](quint64 token, const QList<SavedProfile>& profiles) {
                if (token == token_)
                    showProfiles(profiles);
            });
    connect(adapter, &EngineAdapter::profileSaved, this,
            [this](quint64 token, const SavedProfile& profile, const QString& warning) {
                if (token != token_)
                    return;
                unsavedCopy_ = token == copyToken_ ? profile.id : QString();
                if (!requested_) {
                    setDraft(profile);
                    if (heldSecrets_)
                        restoreSecrets(*heldSecrets_);
                    requested_ = profile.id;
                    updateTitle();
                }
                finishChange(unsavedCopy_.isEmpty() ? ProfileOperation::Saved
                                                    : ProfileOperation::Duplicated,
                             warning);
            });
    connect(adapter, &EngineAdapter::profileDeleted, this,
            [this](quint64 token, const QString&, const QString&) {
                if (token != token_)
                    return;
                if (!requested_)
                    setDraft({});
                if (stepForm(ProfileFormEvent::Stored))
                    loadProfiles();
            });
    connect(adapter, &EngineAdapter::profileFailed, this,
            [this](quint64 token, const QString& error) {
                if (token == token_)
                    showFailure(error);
            });
    connect(adapter, &EngineAdapter::profileTested, this, [this](quint64 token) {
        if (token == token_ && stepForm(ProfileFormEvent::Finished))
            showTest(ProfileTestState::Succeeded);
    });
    connect(adapter, &EngineAdapter::profileConnectFailed, this, [this](const QString& error) {
        if (formState_ == ProfileFormState::Connecting && !pendingConnection_)
            connectionSubmissionError_ = error;
    });
    connect(adapter, &EngineAdapter::eventReady, this, &ProfileDialog::followConnection);
}

void ProfileDialog::showProfiles(const QList<SavedProfile>& profiles) {
    profiles_ = profiles;
    {
        QSignalBlocker blocker(list_);
        list_->clear();
        for (const auto& profile : profiles_)
            list_->addItem(profile.name);
    }
    stepForm(ProfileFormEvent::Listed);
    const bool connects = formState_ == ProfileFormState::Connecting;
    const auto notice = std::exchange(refreshNotice_, std::nullopt);
    present(notice && !(connects && notice->tone == Tone::Success)
                ? *notice
                : EngineAdapter::profileOperationPresentation(ProfileOperation::Listed));
    const auto* focused = focusWidget();
    if (isVisible() && (focused == findChild<QPushButton*>("profileDismiss") ||
                        focused == findChild<QPushButton*>("profileFromUrl")))
        name_->setFocus(Qt::OtherFocusReason);
    showRequested();
    if (connects)
        submitConnection(true);
    else
        dispatchProfileAction();
}

void ProfileDialog::showFailure(const QString& error) {
    const auto failed = formState_;
    const auto notice = std::exchange(refreshNotice_, std::nullopt);
    if (!stepForm(ProfileFormEvent::Failed))
        return;
    showRequested();
    if (failed == ProfileFormState::Testing) {
        showTest(ProfileTestState::Failed, error);
    } else if (isVisible()) {
        present(notice ? ProfileOperation::ListRefreshFailed : ProfileOperation::Failed, error);
    } else {
        present(ProfileOperation::Listed);
        if (failed == ProfileFormState::Changing)
            showPresentationToast(this, EngineAdapter::profileOperationPresentation(
                                            ProfileOperation::FailedAfterClose, error));
    }
    dispatchProfileAction();
}

void ProfileDialog::finishChange(ProfileOperation operation, const QString& warning) {
    refreshNotice_ = EngineAdapter::profileOperationPresentation(operation, warning);
    if (stepForm(ProfileFormEvent::Stored))
        loadProfiles();
}

void ProfileDialog::followConnection(const BridgeEvent& event) {
    if (!pendingConnection_ || event.id != *pendingConnection_)
        return;
    const auto kind = bridge_detail::fromRust(event.kind);
    if (kind != "connected" && kind != "connection_failed" && kind != "disconnected")
        return;
    const auto connection = *pendingConnection_;
    pendingConnection_.reset();
    stepForm(kind == "connected" ? ProfileFormEvent::Finished : ProfileFormEvent::Failed);
    if (kind == "connected") {
        present(ProfileOperation::Connected);
        if (std::exchange(openQueryAfterConnect_, false)) {
            accept();
            emit openQueryRequested(connection);
        }
    } else if (kind == "disconnected") {
        present(ProfileOperation::ConnectionClosed);
    } else {
        present(ProfileOperation::Failed, EngineAdapter::connectionFailure(event));
    }
}

void ProfileDialog::endWork() {
    const bool stopped =
        formState_ == ProfileFormState::Testing || formState_ == ProfileFormState::Connecting;
    stepForm(ProfileFormEvent::Close);
    heldSecrets_.reset();
    requested_.reset();
    managedAction_.clear();
    dirty_ = false;
    if (trustDialog_)
        trustDialog_->close();
    trustToken_ = 0;
    if (trustState_ != ProfileTestState::Idle)
        stepTrust(ProfileTestEvent::Edit);
    if (!stopped)
        return;
    ++token_;
    if (const auto connection = std::exchange(pendingConnection_, std::nullopt);
        connection && adapter_)
        adapter_->disconnectConnection(*connection);
    present(ProfileOperation::Listed);
}

void ProfileDialog::refresh() {
    if (adapter_ && stepForm(ProfileFormEvent::Load))
        loadProfiles();
}

void ProfileDialog::loadProfiles() {
    present(ProfileOperation::Loading);
    adapter_->listProfiles(++token_);
}

void ProfileDialog::selectProfile(const QString& id) {
    requested_ = id;
    updateTitle();
    refresh();
}

void ProfileDialog::showRequested() {
    if (const auto requested = std::exchange(requested_, std::nullopt)) {
        const auto& id = *requested;
        const auto found = std::find_if(profiles_.cbegin(), profiles_.cend(),
                                        [&id](const auto& profile) { return profile.id == id; });
        if (found != profiles_.cend()) {
            QSignalBlocker blocker(list_);
            list_->setCurrentRow(static_cast<int>(found - profiles_.cbegin()));
            const bool sameDraft = current_.id == id;
            setDraft(*found);
            if (sameDraft && heldSecrets_)
                restoreSecrets(*heldSecrets_);
        } else if (id.isEmpty()) {
            setDraft({});
        } else {
            updateTitle();
        }
    }
    heldSecrets_.reset();
}

void ProfileDialog::manageProfile(const QString& id, const QString& action) {
    if (action != "edit" && action != "test" && action != "duplicate" && action != "delete")
        return;
    managedProfile_ = id;
    managedAction_ = action;
    selectProfile(id);
}

void ProfileDialog::dispatchProfileAction() {
    if (busy() || managedAction_.isEmpty())
        return;
    const auto action = std::exchange(managedAction_, QString());
    if (current_.id != managedProfile_) {
        present(ProfileOperation::ProfileMissing);
        return;
    }
    if (action == "edit")
        return;
    const auto id = current_.id;
    QTimer::singleShot(0, this, [this, id, action] {
        if (busy() || current_.id != id)
            return;
        const auto object = action == "test"        ? "profileTest"
                            : action == "duplicate" ? "profileDuplicate"
                                                    : "profileDelete";
        if (auto* button = findChild<QPushButton*>(object))
            button->click();
    });
}

void ProfileDialog::newProfile() {
    const bool waits = busy() && !isVisible();
    if (!waits && !discardChanges())
        return;
    managedAction_.clear();
    setTab(Tab::General);
    if (waits) {
        requested_ = QString();
        updateTitle();
        return;
    }
    requested_.reset();
    list_->setCurrentRow(-1);
    setDraft({});
    statusLine_->clearReport();
}

bool ProfileDialog::discardChanges() {
    if (busy() || !adapter_)
        return false;
    if (!dirty_)
        return true;
    const auto token = token_;
    const auto revision = revision_;
    if (!confirmDiscardDraft())
        return false;
    return !busy() && adapter_ && token_ == token && revision_ == revision;
}
}
