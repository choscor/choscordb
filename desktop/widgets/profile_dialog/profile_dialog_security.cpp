#include "widgets/profile_dialog/profile_dialog.h"
#include <QComboBox>
namespace choscordb {
void ProfileDialog::setSecurityDraft(const SavedProfile& value) {
    sshIdentitySource_->setCurrentIndex(sshIdentitySource_->findData(value.sshIdentitySource));
    sshPrivateKey_->setDraft({{}, false}, !value.sshPrivateKeyRef.isEmpty());
    updatePrivateKeyControls();
}
}
