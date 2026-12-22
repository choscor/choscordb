#include "widgets/profile_dialog/profile_dialog.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "design_system/switch/switch.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include "design_system/wrap_layout/wrap_layout.h"
#include "widgets/profile_dialog/ssh_host_key_dialog.h"
#include "widgets/screen_state/screen_state.h"
#include <QButtonGroup>
#include <QCheckBox>
#include <QComboBox>
#include <QFormLayout>
#include <QGuiApplication>
#include <QHideEvent>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMessageBox>
#include <QPushButton>
#include <QScreen>
#include <QScrollArea>
#include <QSignalBlocker>
#include <QSpinBox>
#include <QTimer>
#include <QVBoxLayout>
namespace choscordb {

namespace {
void addDrivers(QComboBox& drivers) {
    drivers.addItem(ProfileDialog::tr("SQLite"), "sqlite");
    drivers.addItem(ProfileDialog::tr("PostgreSQL"), "postgres");
    drivers.addItem(ProfileDialog::tr("MySQL"), "mysql");
    drivers.addItem(ProfileDialog::tr("MariaDB"), "mariadb");
    drivers.addItem(ProfileDialog::tr("Oracle"), "oracle");
    drivers.addItem(ProfileDialog::tr("SQL Server"), "sqlserver");
    drivers.addItem(ProfileDialog::tr("DuckDB"), "duckdb");
    drivers.addItem(ProfileDialog::tr("ClickHouse"), "clickhouse");
}
}
ProfileDialog::ProfileDialog(EngineAdapter* adapter, QWidget* parent)
    : DialogShell(parent), adapter_(adapter) {
    setObjectName("profileDialog");
    setWindowTitle(tr("New connection"));
    setAppModal();
    const auto available = QGuiApplication::primaryScreen()->availableGeometry().size();
    const auto margin = design::spacing(design::Spacing::Four);
    resize(design::dialogInitialSize(design::DialogSize::Profiles)
               .boundedTo(available - QSize(margin * 2, margin * 2)));
    sections_ = createSections();
    auto* sections = sections_;
    sections->setObjectName("profileSections");
    heading_ = new design::Text(tr("New connection"), sections);
    heading_->setObjectName("profileHeading");
    heading_->setTextStyle(design::TextStyle::Headline);
    sections->headerLayout()->addWidget(heading_);
    auto* dismiss = sections->addDismissButton(tr("Close connection dialog"));
    dismiss->setObjectName("profileDismiss");
    connect(dismiss, &QPushButton::clicked, this, &QDialog::reject);
    list_ = new QListWidget(this);
    list_->setObjectName("profileList");
    list_->hide();
    auto* formScroll = new QScrollArea(this);
    formScroll->setObjectName("profileFormScroll");
    formScroll->setFrameShape(QFrame::NoFrame);
    formScroll->setWidgetResizable(true);
    formScroll->viewport()->setAutoFillBackground(false);
    form_ = new QWidget(formScroll);
    formScroll->setWidget(form_);
    form_->setAutoFillBackground(false);
    const auto bodyMargins = sections->bodyLayout()->contentsMargins();
    sections->bodyLayout()->setContentsMargins({});
    sections->bodyLayout()->setSpacing(0);
    sections->bodyLayout()->addWidget(formScroll);
    formLayout_ = new QFormLayout(form_);
    design::DialogSections::configureForm(formLayout_);
    formLayout_->setContentsMargins(bodyMargins -
                                    QMargins(0, 0, 0, formLayout_->verticalSpacing()));
    driver_ = new QComboBox(form_);
    driver_->setObjectName("profileDriver");
    addDrivers(*driver_);
    driver_->hide();
    auto* driverRow = new QWidget(form_);
    driverRow->setObjectName("profileDriverChoices");
    auto* drivers = new design::WrapLayout(driverRow);
    drivers->setContentsMargins(0, 0, 0, 0);
    drivers->setSpacing(design::spacing(design::Spacing::Two));
    driverChoices_ = new QButtonGroup(this);
    const auto choice = [&](const QString& title, const char* object, int index) {
        auto* button = new design::Button({}, driverRow);
        button->setObjectName(object);
        button->setToolTip(title);
        button->setAccessibleName(title);
        button->setVariant(design::ButtonVariant::Outline);
        button->setButtonContext(design::ButtonContext::Choice);
        button->setDesignIcon(design::driverIcon(driver_->itemData(index).toString()));
        button->setCheckable(true);
        driverChoices_->addButton(button, index);
        drivers->addWidget(button);
        connect(button, &QPushButton::clicked, this,
                [this, index] { driver_->setCurrentIndex(index); });
    };
    choice(tr("PostgreSQL"), "profileDriverPostgres", 1);
    choice(tr("MySQL"), "profileDriverMysql", 2);
    choice(tr("MariaDB"), "profileDriverMariadb", 3);
    choice(tr("Oracle"), "profileDriverOracle", 4);
    choice(tr("SQL Server"), "profileDriverSqlServer", 5);
    choice(tr("ClickHouse"), "profileDriverClickHouse", 7);
    choice(tr("SQLite"), "profileDriverSqlite", 0);
    choice(tr("DuckDB"), "profileDriverDuckdb", 6);
    sections->addFormRow(formLayout_, tr("Type"), driverRow);
    auto line = [this](const char* object) {
        auto* edit = new QLineEdit(form_);
        edit->setObjectName(object);
        connect(edit, &QLineEdit::textEdited, this, &ProfileDialog::touch);
        return edit;
    };
    const auto port = [this](const char* object, const QString& name) {
        auto* spin = new QSpinBox(form_);
        spin->setObjectName(object);
        spin->setAccessibleName(name);
        spin->setRange(1, 65535);
        spin->setButtonSymbols(QAbstractSpinBox::NoButtons);
        return spin;
    };
    name_ = line("profileName");
    nameValidation_ = new design::FieldValidation(name_, form_);
    sections->addFormRow(formLayout_, tr("Name"), nameValidation_);
    createTabs();
    connect(name_, &QLineEdit::textChanged, this, [this] { nameValidation_->setError({}); });
    path_ = line("profilePath");
    path_->setAccessibleName(tr("Database file"));
    auto* pathRow = fileRow(path_, "profileBrowse", tr("database file"));
    addTabRow(Tab::General, tr("Database file"), pathRow);
    readOnly_ = design::createSwitch(tr("Open read-only"), form_);
    readOnly_->setObjectName("profileReadOnly");
    addTabRow(Tab::General, {}, readOnly_);
    auto* readOnlyHelp = addHelpRow(Tab::General, tr("Browse without changes to the file."));
    fileRows_ = {pathRow, readOnly_, readOnlyHelp};
    createEngineControls();
    host_ = line("profileHost");
    host_->setPlaceholderText(tr("localhost"));
    host_->setToolTip(
        tr("TCP hostname/IP address, or Unix socket path (PostgreSQL directory; MySQL file). "
           "Unix sockets use a local connection without SSL or SSH. Enter TCP ports separately. "
           "With SSH enabled, this address is reached from the SSH server; "
           "localhost refers to that server."));
    database_ = line("profileDatabase");
    user_ = line("profileUser");
    port_ = port("profilePort", tr("Port"));
    password_ = line("profilePassword");
    password_->setEchoMode(QLineEdit::Password);
    password_->setMaxLength(EngineAdapter::profileSecretMaxBytes());
    connectBy_ = new QComboBox(form_);
    connectBy_->setObjectName("profileConnectBy");
    auto* hostField = validated(host_);
    auto* connectByField = validated(connectBy_);
    auto* databaseField = validated(database_);
    auto* userField = validated(user_);
    auto* passwordField = validated(password_);
    auto* hostRow = hostPortRow(hostField, port_);
    addTabRow(Tab::General, tr("Host"), hostRow);
    addTabRow(Tab::General, tr("Connect by"), connectByField);
    addTabRow(Tab::General, tr("Database"), databaseField, design::FieldNeed::Optional);
    connect(connectBy_, &QComboBox::currentIndexChanged, this, [this] {
        updateDriver();
        touch();
    });
    databaseHelp_ = addHelpRow(Tab::General, {});
    databaseHelp_->setObjectName("profileDatabaseHelp");
    addTabRow(Tab::General, tr("Username"), userField);
    addTabRow(Tab::General, tr("Password"), passwordField, design::FieldNeed::Optional);
    saveCredentials_ = design::createSwitch(tr("Save credentials in OS credential store"), form_);
    saveCredentials_->setObjectName("profileSaveCredentials");
    addTabRow(Tab::General, {}, saveCredentials_);
    connect(saveCredentials_, &QCheckBox::toggled, this, &ProfileDialog::touch);
    createTlsControls(line("profileRootCertificate"), line("profileTlsClientIdentity"),
                      line("profileTlsClientKey"), line("profileTlsSecret"));
    sshEnabled_ = design::createSwitch(tr("Connect through SSH tunnel"), form_);
    sshEnabled_->setObjectName("profileSshEnabled");
    auto* sshEnabledField = validated(sshEnabled_);
    addTabRow(Tab::Ssh, {}, sshEnabledField);
    serverRows_ = {hostRow,       databaseField,    userField,
                   passwordField, saveCredentials_, sshEnabledField};
    connect(host_, &QLineEdit::textChanged, this,
            [this] { validationFor(sshEnabled_)->setError({}); });
    sshHost_ = line("profileSshHost");
    sshHost_->setPlaceholderText(tr("bastion.example.com"));
    sshUser_ = line("profileSshUser");
    sshAuthentication_ = new QComboBox(form_);
    sshAuthentication_->setObjectName("profileSshAuthentication");
    sshAuthentication_->addItem(tr("SSH agent"), "agent");
    sshAuthentication_->addItem(tr("Public key"), "public_key");
    sshAuthentication_->addItem(tr("Password"), "password");
    sshIdentityFile_ = line("profileSshIdentityFile");
    sshIdentityFile_->setPlaceholderText(tr("~/.ssh/id_ed25519"));
    sshSecret_ = line("profileSshSecret");
    sshSecret_->setEchoMode(QLineEdit::Password);
    sshSecret_->setMaxLength(EngineAdapter::profileSecretMaxBytes());
    sshPort_ = port("profileSshPort", tr("SSH port"));
    auto* sshHostField = validated(sshHost_);
    auto* sshUserField = validated(sshUser_);
    auto* sshHostRow = hostPortRow(sshHostField, sshPort_);
    addTabRow(Tab::Ssh, tr("SSH host"), sshHostRow);
    auto* sshHostHelp = addHelpRow(Tab::Ssh, tr("The SSH server that this computer can reach."));
    sshHostHelp->setObjectName("profileSshHostHelp");
    addTabRow(Tab::Ssh, tr("SSH username"), sshUserField);
    addTabRow(Tab::Ssh, tr("Authentication"), sshAuthentication_);
    sshRows_ = {sshHostRow, sshHostHelp, sshUserField, sshAuthentication_};
    createPrivateKeyControls();
    addTabRow(Tab::Ssh, tr("SSH password"), validated(sshSecret_));
    createTrustControls();
    sshRows_.append(inspectSshKeys_);
    connect(sshEnabled_, &QCheckBox::toggled, this, [this] {
        updateRowVisibility();
        touch();
    });
    connect(sshPort_, &QSpinBox::valueChanged, this, &ProfileDialog::touch);
    const auto updateSshAuthentication = [this] {
        const bool publicKey = sshAuthentication_->currentData().toString() == "public_key";
        sections_->relabelFormRow(formLayout_, validationFor(sshSecret_),
                                  publicKey ? tr("Key passphrase") : tr("SSH password"),
                                  publicKey ? design::FieldNeed::Optional
                                            : design::FieldNeed::Required);
        updatePrivateKeyControls();
    };
    connect(sshAuthentication_, &QComboBox::currentIndexChanged, this,
            [this, updateSshAuthentication] {
                if (!filling_) {
                    sshSecret_->clear();
                    sshSecret_->setModified(false);
                    if (sshPrivateKey_)
                        sshPrivateKey_->setDraft({});
                }
                updateSshAuthentication();
                touch();
            });
    updateSshAuthentication();
    createTagControls();
    formLayout_->addItem(new QSpacerItem(0, 0, QSizePolicy::Minimum, QSizePolicy::Expanding));
    orderFocus();
    statusLine_ = sections->addStatusLine();
    statusLine_->setInset({bodyMargins.left(), design::spacing(design::Spacing::Two),
                           bodyMargins.right(), bodyMargins.top()});
    statusLine_->setObjectName("profileStatusLine");
    auto* status = statusLine_->findChild<QLabel*>("statusMessage");
    status->setObjectName("profileStatus");
    status->setTextFormat(Qt::PlainText);
    feedbackToast_ = windowToast(this);
    auto hidden = [this](const QString& title, const char* object) {
        auto* result = new design::Button(title, this);
        result->setObjectName(object);
        result->hide();
        actions_.append(result);
        return result;
    };
    auto* create = hidden(tr("New"), "profileNew");
    auto* duplicate = hidden(tr("Duplicate"), "profileDuplicate");
    auto* remove = hidden(tr("Delete"), "profileDelete");
    remove->setVariant(design::ButtonVariant::Destructive);
    auto* open = hidden(tr("Connect"), "profileConnect");
    auto action = [this](design::DialogActionRole role, const QString& title, const char* object) {
        auto* result = sections_->addAction(role, title);
        result->setObjectName(object);
        actions_.append(result);
        return result;
    };
    auto* test = action(design::DialogActionRole::Utility, tr("Test connection"), "profileTest");
    auto* save = action(design::DialogActionRole::Utility, tr("Save connection"), "profileSave");
    auto* close = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    close->setObjectName("profileCancel");
    auto* saveConnect =
        action(design::DialogActionRole::Primary, tr("Save && connect"), "profileSaveConnect");
    connect(close, &QPushButton::clicked, this, &QDialog::reject);
    connect(driver_, &QComboBox::currentIndexChanged, this, [this] {
        if (!filling_)
            port_->setValue(EngineAdapter::profilePortForDriver(
                static_cast<quint16>(port_->value()), driver_->currentData().toString()));
        updateDriver();
        touch();
    });
    connect(readOnly_, &QCheckBox::toggled, this, &ProfileDialog::touch);
    connect(port_, &QSpinBox::valueChanged, this, &ProfileDialog::touch);
    connect(create, &QPushButton::clicked, this, &ProfileDialog::newProfile);
    connect(save, &QPushButton::clicked, this, [this] { saveDraft(draft()); });
    connect(saveConnect, &QPushButton::clicked, this, [this] {
        if (busy_ || !adapter_)
            return;
        connectAfterSave_ = true;
        saveDraft(draft());
        if (!busy_)
            connectAfterSave_ = false;
    });
    connect(test, &QPushButton::clicked, this, [this] { testDraft(draft()); });
    connect(open, &QPushButton::clicked, this, [this] { connectDraft(false); });
    connect(duplicate, &QPushButton::clicked, this, [this] {
        if (busy_ || !adapter_ || current_.id.isEmpty())
            return;
        present(ProfileOperation::Duplicating);
        adapter_->duplicateProfile(current_.id, name_->text(), ++token_);
    });
    connect(remove, &QPushButton::clicked, this, [this] {
        if (busy_ || !adapter_ || current_.id.isEmpty())
            return;
        const auto id = current_.id;
        const auto token = token_;
        const auto revision = revision_;
        if (!ConfirmationDialog::confirm(this, tr("Delete connection"),
                                         tr("Delete the saved connection “%1”?").arg(current_.name),
                                         tr("Delete"),
                                         ConfirmationDialog::Consequence::Destructive))
            return;
        if (busy_ || !adapter_ || current_.id != id || token_ != token || revision_ != revision)
            return;
        present(ProfileOperation::Deleting);
        adapter_->deleteProfile(id, ++token_);
    });
    connect(list_, &QListWidget::currentRowChanged, this, [this](int row) {
        if (filling_ || row < 0 || row >= profiles_.size())
            return;
        const auto selected = profiles_[row];
        if (discardChanges())
            setDraft(selected);
        else {
            QSignalBlocker blocker(list_);
            list_->setCurrentRow(-1);
            for (qsizetype index = 0; index < profiles_.size(); ++index) {
                if (profiles_[index].id == current_.id) {
                    list_->setCurrentRow(static_cast<int>(index));
                    break;
                }
            }
        }
    });
    connect(
        adapter, &EngineAdapter::profilesReady, this,
        [this](quint64 token, const QList<SavedProfile>& profiles) {
            if (token != token_)
                return;
            profiles_ = profiles;
            QSignalBlocker blocker(list_);
            list_->clear();
            for (const auto& profile : profiles_)
                list_->addItem(profile.name);
            const bool connectsNext =
                connectAfterSave_ && refreshNotice_ && refreshNotice_->tone == Tone::Success;
            present(refreshNotice_ && !connectsNext
                        ? *refreshNotice_
                        : EngineAdapter::profileOperationPresentation(ProfileOperation::Listed));
            if (isVisible() && focusWidget() == findChild<QPushButton*>("profileDismiss"))
                name_->setFocus(Qt::OtherFocusReason);
            refreshNotice_.reset();
            const auto sessionPassword = preservePasswordOnRefresh_ ? password_->text() : QString();
            const bool passwordModified = password_->isModified();
            const auto sessionSshSecret =
                preserveSshSecretOnRefresh_ ? sshSecret_->text() : QString();
            const bool sshSecretModified = sshSecret_->isModified();
            const auto sessionTlsSecret =
                preserveTlsSecretOnRefresh_ ? tlsSecret_->text() : QString();
            const bool tlsSecretModified = tlsSecret_->isModified();
            if (!pendingSelection_.isEmpty()) {
                const auto id = pendingSelection_;
                pendingSelection_.clear();
                selectProfile(id);
            }
            if (preservePasswordOnRefresh_) {
                password_->setText(sessionPassword);
                password_->setModified(passwordModified);
                preservePasswordOnRefresh_ = false;
            }
            if (preserveSshSecretOnRefresh_) {
                sshSecret_->setText(sessionSshSecret);
                sshSecret_->setModified(sshSecretModified);
                preserveSshSecretOnRefresh_ = false;
            }
            if (preserveTlsSecretOnRefresh_) {
                tlsSecret_->setText(sessionTlsSecret);
                tlsSecret_->setModified(tlsSecretModified);
                preserveTlsSecretOnRefresh_ = false;
            }
            if (pendingPrivateKey_) {
                sshPrivateKey_->setDraft(*pendingPrivateKey_);
                pendingPrivateKey_.reset();
            }
            if (connectAfterSave_) {
                connectAfterSave_ = false;
                connectDraft(true);
            }
            dispatchProfileAction();
        });
    connect(adapter, &EngineAdapter::profileSaved, this,
            [this](quint64 token, const SavedProfile& profile, const QString& warning) {
                if (token != token_)
                    return;
                pendingPrivateKey_ =
                    savingDraft_ && profile.sshEnabled && profile.sshIdentitySource == "inline" &&
                            !saveCredentials_->isChecked()
                        ? std::optional<SshPrivateKeyDraft>(sshPrivateKey_->draft())
                        : std::nullopt;
                preserveTlsSecretOnRefresh_ = savingDraft_ && !saveCredentials_->isChecked() &&
                                              !profile.tlsClientIdentity.isEmpty();
                preservePasswordOnRefresh_ = savingDraft_ && !saveCredentials_->isChecked();
                preserveSshSecretOnRefresh_ = savingDraft_ && !saveCredentials_->isChecked() &&
                                              sshAuthentication_->currentData() != "agent";
                const auto sessionPassword =
                    preservePasswordOnRefresh_ ? password_->text() : QString();
                const bool passwordModified = password_->isModified();
                const auto sessionSshSecret =
                    preserveSshSecretOnRefresh_ ? sshSecret_->text() : QString();
                const bool sshSecretModified = sshSecret_->isModified();
                const auto sessionTlsSecret =
                    preserveTlsSecretOnRefresh_ ? tlsSecret_->text() : QString();
                const bool tlsSecretModified = tlsSecret_->isModified();
                savingDraft_ = false;
                setDraft(profile);
                if (pendingPrivateKey_)
                    sshPrivateKey_->setDraft(*pendingPrivateKey_);
                if (preservePasswordOnRefresh_) {
                    password_->setText(sessionPassword);
                    password_->setModified(passwordModified);
                }
                if (preserveSshSecretOnRefresh_) {
                    sshSecret_->setText(sessionSshSecret);
                    sshSecret_->setModified(sshSecretModified);
                }
                if (preserveTlsSecretOnRefresh_) {
                    tlsSecret_->setText(sessionTlsSecret);
                    tlsSecret_->setModified(tlsSecretModified);
                }
                refreshNotice_ =
                    EngineAdapter::profileOperationPresentation(ProfileOperation::Saved, warning);
                pendingSelection_ = profile.id;
                updateTitle();
                refresh();
            });
    connect(adapter, &EngineAdapter::profileDeleted, this,
            [this](quint64 token, const QString&, const QString& warning) {
                if (token != token_)
                    return;
                setDraft({});
                refreshNotice_ =
                    EngineAdapter::profileOperationPresentation(ProfileOperation::Deleted, warning);
                refresh();
            });
    connect(adapter, &EngineAdapter::profileFailed, this,
            [this](quint64 token, const QString& error) {
                if (token == token_) {
                    savingDraft_ = false;
                    pendingPrivateKey_.reset();
                    preservePasswordOnRefresh_ = false;
                    preserveTlsSecretOnRefresh_ = false;
                    connectAfterSave_ = false;
                    if (std::exchange(testToken_, 0) == token) {
                        showTest(ProfileTestState::Failed, error);
                        return;
                    }
                    present(refreshNotice_ ? ProfileOperation::ListRefreshFailed
                                           : ProfileOperation::Failed,
                            error);
                    refreshNotice_.reset();
                }
            });
    connect(adapter, &EngineAdapter::profileTested, this, [this](quint64 token) {
        if (token == token_ && std::exchange(testToken_, 0) == token)
            showTest(ProfileTestState::Succeeded);
    });
    connect(adapter, &EngineAdapter::profileConnectFailed, this, [this](const QString& error) {
        if (connecting_)
            connectionSubmissionError_ = error;
    });
    connect(adapter, &EngineAdapter::eventReady, this, [this](const BridgeEvent& event) {
        if (!pendingConnection_ || event.id != *pendingConnection_)
            return;
        const auto kind = bridge_detail::fromRust(event.kind);
        if (kind != "connected" && kind != "connection_failed" && kind != "disconnected")
            return;
        const auto connection = *pendingConnection_;
        pendingConnection_.reset();
        if (kind == "connected") {
            if (openQueryAfterConnect_) {
                present(ProfileOperation::Connected);
                openQueryAfterConnect_ = false;
                emit openQueryRequested(connection);
                accept();
            } else
                present(ProfileOperation::Connected);
        } else if (kind == "disconnected") {
            present(ProfileOperation::ConnectionClosed);
        } else {
            auto message = bridge_detail::fromRust(event.error);
            if (!event.vendor_code.empty()) {
                message += tr(" [Code: %1]").arg(bridge_detail::fromRust(event.vendor_code));
            }
            present(ProfileOperation::Failed, message);
        }
    });
    setDraft({});
    refresh();
}
void ProfileDialog::touch() {
    if (filling_)
        return;
    dirty_ = true;
    ++revision_;
    if (statusLine_ && !busy_ && !trustToken_ && !trustDialog_)
        statusLine_->clearReport();
}
bool ProfileDialog::hasDraft() const {
    return dirty_ && !busy_;
}

QWidget* ProfileDialog::validated(QWidget* field) {
    auto* validation = new design::FieldValidation(field, form_);
    trackValidation(field, validation);
    return validation;
}

void ProfileDialog::trackValidation(QWidget* field, design::FieldValidation* validation) {
    validations_.insert(field, validation);
    if (auto* line = qobject_cast<QLineEdit*>(field))
        connect(line, &QLineEdit::textChanged, validation,
                [validation] { validation->setError({}); });
    if (auto* select = qobject_cast<QComboBox*>(field))
        connect(select, &QComboBox::currentIndexChanged, validation,
                [validation] { validation->setError({}); });
    if (auto* check = qobject_cast<QCheckBox*>(field))
        connect(check, &QCheckBox::toggled, validation, [validation] { validation->setError({}); });
}

design::FieldValidation* ProfileDialog::validationFor(QWidget* field) const {
    return validations_.value(field, nullptr);
}

void ProfileDialog::showFieldError(QWidget* field, const QString& message) {
    if (auto* validation = validationFor(field))
        validation->setError(message);
    else if (field == name_)
        nameValidation_->setError(message);
    showTabFor(field);
    field->setFocus();
    if (auto* scroll = findChild<QScrollArea*>("profileFormScroll"))
        scroll->ensureWidgetVisible(field);
}

void ProfileDialog::showTest(ProfileTestState state, const QString& detail) {
    present(EngineAdapter::profileTestPresentation(state, detail));
}
void ProfileDialog::present(ProfileOperation operation, const QString& detail) {
    present(EngineAdapter::profileOperationPresentation(operation, detail));
}
void ProfileDialog::present(const Presentation& shown) {
    if (shown.busy && !busy_)
        focusBeforeWork_ = focusWidget();
    if (toastShown_ && feedbackToast_)
        feedbackToast_->withdrawToast(toastShown_->toastTitle, *toastShown_->toast);
    toastShown_.reset();
    busy_ = shown.busy;
    list_->setEnabled(!busy_);
    form_->setEnabled(!busy_);
    for (auto* action : actions_)
        action->setEnabled(!busy_ && adapter_);
    updateTrustControls();
    if (!busy_ && focusBeforeWork_) {
        focusBeforeWork_->setFocus(Qt::OtherFocusReason);
        focusBeforeWork_.clear();
    }
    if (shown.toast && isVisible()) {
        feedbackToast_ = windowToast(this);
        if (feedbackToast_) {
            statusLine_->clearReport();
            showPresentationToast(this, shown);
            toastShown_ = shown;
            return;
        }
    }
    if (shown.message.isEmpty()) {
        statusLine_->clearReport();
        return;
    }
    statusLine_->setMessage(shown.message);
    statusLine_->setBusy(shown.busy);
    statusLine_->setState(statusLineState(shown.tone));
    statusLine_->show();
}
void ProfileDialog::refresh() {
    if (!adapter_)
        return;
    present(ProfileOperation::Loading);
    adapter_->listProfiles(++token_);
}
void ProfileDialog::selectProfile(const QString& id) {
    if (busy_) {
        pendingSelection_ = id;
        updateTitle();
        return;
    }
    for (qsizetype row = 0; row < profiles_.size(); ++row) {
        if (profiles_[row].id == id) {
            QSignalBlocker blocker(list_);
            list_->setCurrentRow(static_cast<int>(row));
            setDraft(profiles_[row]);
            return;
        }
    }
}
void ProfileDialog::manageProfile(const QString& id, const QString& action) {
    if (action != "edit" && action != "test" && action != "duplicate" && action != "delete")
        return;
    managedProfile_ = id;
    managedAction_ = action;
    selectProfile(id);
    dispatchProfileAction();
}
void ProfileDialog::dispatchProfileAction() {
    if (busy_ || managedAction_.isEmpty())
        return;
    const auto action = managedAction_;
    managedAction_.clear();
    if (current_.id != managedProfile_) {
        present(ProfileOperation::ProfileMissing);
        return;
    }
    if (action == "edit")
        return;
    const auto id = current_.id;
    QTimer::singleShot(0, this, [this, id, action] {
        if (busy_ || current_.id != id)
            return;
        const auto object = action == "test"        ? "profileTest"
                            : action == "duplicate" ? "profileDuplicate"
                                                    : "profileDelete";
        if (auto* button = findChild<QPushButton*>(object))
            button->click();
    });
}
void ProfileDialog::newProfile() {
    if (discardChanges()) {
        pendingSelection_.clear();
        managedProfile_.clear();
        managedAction_.clear();
        list_->setCurrentRow(-1);
        setTab(Tab::General);
        setDraft({});
    }
}

bool ProfileDialog::discardChanges() {
    if (busy_ || !adapter_)
        return false;
    if (!dirty_)
        return true;
    const auto token = token_;
    const auto revision = revision_;
    if (!confirmDiscardDraft())
        return false;
    return !busy_ && adapter_ && token_ == token && revision_ == revision;
}
}
