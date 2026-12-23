#include "widgets/profile_dialog/profile_dialog.h"
#include <QComboBox>
#include <QLabel>
#include <QLineEdit>
namespace choscordb {
void ProfileDialog::createPrivateKeyControls() {
    sshIdentitySource_ = new QComboBox(form_);
    sshIdentitySource_->setObjectName("profileSshIdentitySource");
    sshIdentitySource_->addItem(tr("Key file"), "file");
    sshIdentitySource_->addItem(tr("Paste private key"), "inline");
    addTabRow(Tab::Ssh, tr("Private key source"), sshIdentitySource_);
    addTabRow(Tab::Ssh, tr("Private key file"),
              fileRow(sshIdentityFile_, "profileSshIdentityBrowse", tr("Private key file")));
    sshPrivateKey_ = new SshPrivateKeyEditor("profileSshPrivateKey", form_);
    addTabRow(Tab::Ssh, tr("Private key contents"), sshPrivateKey_);
    sshPrivateKeyHelp_ =
        addHelpRow(Tab::Ssh, tr("Paste a complete private key. Its contents stay hidden."));
    sshPrivateKeyHelp_->setObjectName("profileSshPrivateKeyHelp");
    connect(sshIdentitySource_, &QComboBox::currentIndexChanged, this, [this] {
        if (!filling_)
            sshPrivateKey_->setDraft({});
        touch();
        updatePrivateKeyControls();
    });
    connect(sshPrivateKey_, &SshPrivateKeyEditor::changed, this, &ProfileDialog::touch);
}
void ProfileDialog::updatePrivateKeyControls() {
    if (!sshIdentitySource_)
        return;
    const bool key = sshAuthentication_->currentData() == "public_key";
    const bool inlineKey = key && sshIdentitySource_->currentData() == "inline";
    sshIdentitySource_->setEnabled(key);
    sshIdentityFile_->setEnabled(key && !inlineKey);
    sshPrivateKey_->setEnabled(inlineKey);
    updateRowVisibility();
}
}
