#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/switch/switch.h"
#include "design_system/theme.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include <QCheckBox>
#include <QComboBox>
#include <QLabel>
#include <QLineEdit>
#include <QVBoxLayout>
namespace choscordb {
void ProfileDialog::createTlsControls(QLineEdit* rootCertificate, QLineEdit* clientIdentity,
                                      QLineEdit* clientKey, QLineEdit* secret) {
    rootCertificate_ = rootCertificate;
    tlsClientIdentity_ = clientIdentity;
    tlsClientKey_ = clientKey;
    tlsSecret_ = secret;
    tlsEnabled_ = design::createSwitch(tr("Use SSL"), form_);
    tlsEnabled_->setObjectName("profileTlsEnabled");
    addTabRow(Tab::Ssl, {}, tlsEnabled_);
    tlsOffHelp_ = addHelpRow(Tab::Ssl, {});
    tlsOffHelp_->setObjectName("profileTlsOffHelp");
    tlsMode_ = new QComboBox(form_);
    tlsMode_->setObjectName("profileTlsMode");
    addTabRow(Tab::Ssl, tr("Mode"), validated(tlsMode_));
    tlsModeHelp_ = addHelpRow(Tab::Ssl, {});
    tlsModeHelp_->setObjectName("profileTlsModeHelp");
    tlsModeBadge_ = new QLabel(tlsModeHelp_->parentWidget());
    tlsModeBadge_->setObjectName("profileTlsModeBadge");
    tlsModeBadge_->setProperty("designRole", "badge");
    static_cast<QVBoxLayout*>(tlsModeHelp_->parentWidget()->layout())
        ->insertWidget(0, tlsModeBadge_, 0, Qt::AlignLeft);
    tlsNote_ = addHelpRow(Tab::Ssl, {});
    tlsNote_->setObjectName("profileTlsNote");
    rootCertificate_->setPlaceholderText(tr("/path/to/ca.pem"));
    auto* rootRow = fileRow(rootCertificate_, "profileRootCertificateBrowse", tr("CA file"));
    addTabRow(Tab::Ssl, tr("CA file"), rootRow, design::FieldNeed::Optional);
    auto* rootHelp = addHelpRow(Tab::Ssl, tr("If empty, the system certificates are used."));
    rootCertificateRows_ = {rootRow, rootHelp};
    tlsClientIdentity_->setPlaceholderText(tr("/path/to/client.pem"));
    auto* identityRow =
        fileRow(tlsClientIdentity_, "profileTlsClientIdentityBrowse", tr("Client certificate"));
    addTabRow(Tab::Ssl, tr("Client certificate"), identityRow, design::FieldNeed::Optional);
    auto* identityHelp =
        addHelpRow(Tab::Ssl, tr("Only if the server asks for one. Use a PEM, .p12 or .pfx file."));
    tlsClientKey_->setPlaceholderText(tr("/path/to/client.key"));
    auto* keyRow = fileRow(tlsClientKey_, "profileTlsClientKeyBrowse", tr("Client key"));
    addTabRow(Tab::Ssl, tr("Client key"), keyRow, design::FieldNeed::Optional);
    auto* keyHelp = addHelpRow(Tab::Ssl, tr("Leave empty if the certificate file has the key."));
    tlsClientRows_ = {identityRow, identityHelp, keyRow, keyHelp};
    tlsSecret_->setEchoMode(QLineEdit::Password);
    tlsSecret_->setMaxLength(EngineAdapter::profileSecretMaxBytes());
    addTabRow(Tab::Ssl, tr("Key password"), validated(tlsSecret_), design::FieldNeed::Optional);
    connect(tlsEnabled_, &QCheckBox::toggled, this, [this] {
        updateTlsControls();
        updateRowVisibility();
        touch();
    });
    connect(tlsMode_, &QComboBox::currentIndexChanged, this, [this] {
        updateTlsControls();
        updateRowVisibility();
        touch();
    });
    connect(tlsClientIdentity_, &QLineEdit::textChanged, this, &ProfileDialog::updateRowVisibility);
}

void ProfileDialog::setTlsDraft(const SavedProfile& value) {
    tlsEnabled_->setChecked(value.tlsEnabled);
    tlsMode_->setCurrentIndex(std::max(0, tlsMode_->findData(value.tls)));
    rootCertificate_->setText(value.rootCertificate);
    tlsClientIdentity_->setText(value.tlsClientIdentity);
    tlsClientKey_->setText(value.tlsClientKey);
    tlsSecret_->clear();
    tlsSecret_->setModified(false);
    tlsSecret_->setPlaceholderText(value.tlsCredentialRef.isEmpty() ? QString()
                                                                    : tr("Saved password"));
}

void ProfileDialog::readTlsDraft(SavedProfile& value) const {
    value.tlsEnabled = tlsEnabled_->isChecked();
    if (value.tlsEnabled)
        value.tls = tlsMode_->currentData().toString();
    value.rootCertificate = rootCertificate_->text();
    value.tlsClientIdentity = tlsClientIdentity_->text();
    value.tlsClientKey = tlsClientKey_->text();
}

void ProfileDialog::updateTlsControls() {
    const auto driver = driver_->currentData().toString();
    const auto form = EngineAdapter::profileDriverForm(driver);
    QList<CodeLabel> choices;
    for (const auto& mode : form.tlsModes)
        choices.append({mode.code, mode.label});
    setChoices(tlsMode_, choices);
    tlsOffHelp_->setText(EngineAdapter::profileTlsOffHelp(driver, current_.tls));
    tlsNote_->setText(form.tlsNote);
    const auto mode = form.tlsModes.value(tlsMode_->currentIndex());
    tlsChecksCertificate_ = mode.checksCertificate;
    tlsModeBadge_->setText(mode.badge);
    tlsModeHelp_->setText(mode.help);
    tlsModeBadge_->setProperty("variant", mode.checksHost ? "success" : "warning");
}
}
