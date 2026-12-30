#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/text/text.h"
#include "widgets/driver_engine/driver_engine_status.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include <QCheckBox>
#include <QComboBox>
#include <QFormLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QSignalBlocker>
#include <QSpinBox>
#include <algorithm>
namespace choscordb {
ProfileSecretDrafts ProfileDialog::secretDrafts() const {
    ProfileSecretDrafts secrets;
    secrets.saveCredentials = saveCredentials_->isChecked();
    secrets.database = password_->text();
    secrets.databaseModified = password_->isModified();
    secrets.ssh = sshSecret_->text();
    secrets.sshModified = sshSecret_->isModified();
    secrets.tls = tlsSecret_->text();
    secrets.tlsModified = tlsSecret_->isModified();
    const auto privateKey = sshPrivateKey_->draft();
    secrets.sshPrivateKey = privateKey.secret;
    secrets.sshPrivateKeyModified = privateKey.modified;
    return secrets;
}

QWidget* ProfileDialog::fieldWidget(const QString& field) const {
    const QHash<QString, QWidget*> fields{
        {"name", name_},
        {"path", path_},
        {"host", host_},
        {"connect_by", connectBy_},
        {"database", database_},
        {"user", user_},
        {"password", password_},
        {"ssh_enabled", sshEnabled_},
        {"tls", tlsMode_},
        {"root_certificate", rootCertificate_},
        {"tls_client_identity", tlsClientIdentity_},
        {"ssh_host", sshHost_},
        {"ssh_user", sshUser_},
        {"ssh_identity_file", sshIdentityFile_},
        {"ssh_secret", sshSecret_},
        {"tls_secret", tlsSecret_},
        {"ssh_private_key", sshPrivateKey_},
    };
    return fields.value(field, nullptr);
}

void ProfileDialog::connectDraft(bool openQuery) {
    if (adapter_ && stepForm(ProfileFormEvent::Connect))
        submitConnection(openQuery);
}

void ProfileDialog::submitConnection(bool openQuery) {
    const auto value = draft();
    if (!validateConnectionDraft(value))
        return;
    ++token_;
    present(ProfileOperation::Connecting);
    connectionSubmissionError_.clear();
    const auto id = adapter_->connectProfileDraft(value, secretDrafts());
    if (!id) {
        stepForm(ProfileFormEvent::Failed);
        if (connectionSubmissionError_.isEmpty())
            present(ProfileOperation::ConnectUnsubmitted);
        else
            present(ProfileOperation::Failed, connectionSubmissionError_);
        return;
    }
    pendingConnection_ = id;
    openQueryAfterConnect_ = openQuery;
    emit connectionSubmitted(value, *id, isSaved(value.id));
}

bool ProfileDialog::isSaved(const QString& id) const {
    return std::any_of(profiles_.cbegin(), profiles_.cend(),
                       [&id](const SavedProfile& profile) { return profile.id == id; });
}

void ProfileDialog::updateTitle() {
    const bool saved = requested_ ? !requested_->isEmpty() : isSaved(current_.id);
    const auto title = saved ? tr("Edit connection") : tr("New connection");
    heading_->setText(title);
    setWindowTitle(title);
}

SavedProfile ProfileDialog::draft() const {
    auto value = current_;
    value.name = name_->text();
    value.driver = driver_->currentData().toString();
    value.path = path_->text();
    value.readOnly = readOnly_->isChecked();
    value.host = host_->text();
    value.port = static_cast<quint16>(port_->value());
    value.database = database_->text();
    value.connectBy = connectBy_->currentData().toString();
    value.user = user_->text();
    value.sshEnabled = sshEnabled_->isChecked();
    value.sshHost = sshHost_->text();
    value.sshPort = static_cast<quint16>(sshPort_->value());
    value.sshUser = sshUser_->text();
    value.sshAuthentication = sshAuthentication_->currentData().toString();
    value.sshIdentitySource = sshIdentitySource_->currentData().toString();
    value.sshIdentityFile = sshIdentityFile_->text();
    readTlsDraft(value);
    readTagDraft(value);
    return EngineAdapter::normalizeProfileDraft(current_, value, secretDrafts());
}

void ProfileDialog::setDraft(const SavedProfile& profile) {
    nameValidation_->setError({});
    for (auto* validation : validations_)
        validation->setError({});
    filling_ = true;
    ++revision_;
    const auto value = EngineAdapter::profileDraftDefaults(profile);
    current_ = value;
    name_->setText(value.name);
    driver_->setCurrentIndex(driver_->findData(value.driver));
    path_->setText(value.path);
    readOnly_->setChecked(value.readOnly);
    host_->setText(value.host);
    port_->setValue(value.port);
    database_->setText(value.database);
    user_->setText(value.user);
    sshEnabled_->setChecked(value.sshEnabled);
    sshHost_->setText(value.sshHost);
    sshPort_->setValue(value.sshPort);
    sshUser_->setText(value.sshUser);
    const auto sshAuthenticationIndex = sshAuthentication_->findData(value.sshAuthentication);
    sshAuthentication_->setCurrentIndex(sshAuthenticationIndex < 0 ? 0 : sshAuthenticationIndex);
    sshIdentityFile_->setText(value.sshIdentityFile);
    sshSecret_->clear();
    sshSecret_->setModified(false);
    sshSecret_->setPlaceholderText(value.sshCredentialRef.isEmpty() ? QString()
                                                                    : tr("Saved password"));
    password_->clear();
    password_->setModified(false);
    password_->setPlaceholderText(value.credentialRef.isEmpty() ? QString() : tr("Saved password"));
    saveCredentials_->setChecked(EngineAdapter::profileHasSavedCredentials(value));
    setSecurityDraft(value);
    setTagDraft(value);
    updateDriver();
    setTlsDraft(value);
    connectBy_->setCurrentIndex(std::max(0, connectBy_->findData(value.connectBy)));
    filling_ = false;
    dirty_ = false;
    updateTitle();
    updateDriver();
}

void ProfileDialog::updateDriver() {
    const auto form = EngineAdapter::profileDriverForm(driver_->currentData().toString());
    sections_->relabelFormRow(formLayout_, validationFor(user_), tr("Username"),
                              form.userOptional ? design::FieldNeed::Optional
                                                : design::FieldNeed::Required);
    setChoices(connectBy_, form.connectBy);
    sections_->relabelFormRow(formLayout_, validationFor(database_),
                              connectBy_->count() > 0 ? connectBy_->currentText() : tr("Database"),
                              form.databaseRequired ? design::FieldNeed::Required
                                                    : design::FieldNeed::Optional);
    databaseHelp_->setText(form.databaseHelp);
    path_->setPlaceholderText(form.fileExample);
    engineStatus_->setDriver(driver_->currentData().toString());
    updateTrustControls();
    if (auto* choice = driverChoices_->button(driver_->currentIndex()))
        choice->setChecked(true);
    updateTlsControls();
    updateTabs();
}

void ProfileDialog::saveDraft(const SavedProfile& profile, bool connectAfter) {
    if (busy() || !adapter_ || !validateConnectionDraft(profile))
        return;
    const auto secrets = secretDrafts();
    setDraft(profile);
    restoreSecrets(secrets);
    dirty_ = true;
    ++revision_;
    heldSecrets_.reset();
    if (!secrets.saveCredentials) {
        heldSecrets_ = secrets;
        if (profile.sshAuthentication == "agent") {
            heldSecrets_->ssh.clear();
            heldSecrets_->sshModified = false;
        }
        if (profile.tlsClientIdentity.isEmpty()) {
            heldSecrets_->tls.clear();
            heldSecrets_->tlsModified = false;
        }
        if (!profile.sshEnabled || profile.sshIdentitySource != "inline") {
            heldSecrets_->sshPrivateKey.clear();
            heldSecrets_->sshPrivateKeyModified = false;
        }
    }
    stepForm(connectAfter ? ProfileFormEvent::ChangeToConnect : ProfileFormEvent::Change);
    present(ProfileOperation::Saving);
    adapter_->saveProfileDraft(profile, secrets, ++token_);
}

void ProfileDialog::restoreSecrets(const ProfileSecretDrafts& secrets) {
    saveCredentials_->setChecked(secrets.saveCredentials);
    sshPrivateKey_->setDraft({secrets.sshPrivateKey, secrets.sshPrivateKeyModified},
                             !current_.sshPrivateKeyRef.isEmpty());
    password_->setText(secrets.database);
    password_->setModified(secrets.databaseModified);
    sshSecret_->setText(secrets.ssh);
    sshSecret_->setModified(secrets.sshModified);
    tlsSecret_->setText(secrets.tls);
    tlsSecret_->setModified(secrets.tlsModified);
}

void ProfileDialog::testDraft(const SavedProfile& profile) {
    if (busy() || !adapter_ || !validateConnectionDraft(profile))
        return;
    stepForm(ProfileFormEvent::Test);
    showTest(ProfileTestState::Testing);
    adapter_->testProfileDraft(profile, secretDrafts(), ++token_);
}

bool ProfileDialog::validateConnectionDraft(const SavedProfile& profile) {
    const auto error = EngineAdapter::validateProfileDraft(profile, secretDrafts());
    if (error.message.isEmpty())
        return true;
    stepForm(ProfileFormEvent::Failed);
    auto* field = fieldWidget(error.field);
    present(ProfileOperation::Failed, field ? QString() : error.message);
    if (field)
        showFieldError(field, error.message);
    return false;
}
}
