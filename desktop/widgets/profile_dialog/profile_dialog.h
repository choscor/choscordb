#pragma once
#include "bridge/engine_adapter.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "widgets/profile_dialog/ssh_private_key_editor.h"
#include <QButtonGroup>
#include <QHash>
#include <QPointer>
class QComboBox;
class QFormLayout;
class QLabel;
class QLineEdit;
class QListWidget;
class QPushButton;
class QCheckBox;
class QSpinBox;
namespace choscordb {
class SshHostKeyDialog;
class ToastRegion;
namespace design {
class DialogSections;
class FieldValidation;
class StatusLine;
class Text;
}
class ProfileDialog final : public DialogShell {
    Q_OBJECT
  public:
    explicit ProfileDialog(EngineAdapter* adapter, QWidget* parent = nullptr);
    void newProfile();
    void selectProfile(const QString& id);
    void manageProfile(const QString& id, const QString& action);
    void saveDraft(const SavedProfile& profile);
    void testDraft(const SavedProfile& profile);
    [[nodiscard]] bool hasDraft() const override;
  signals:
    void connectionSubmitted(const choscordb::SavedProfile& profile, quint64 id, bool savedProfile);
    void openQueryRequested(quint64 connection);

  private:
    void createTrustControls();
    void inspectHostKeys();
    void updateTrustControls();
    bool stepTrust(ProfileTestEvent event, const QString& detail = {});
    QWidget* validated(QWidget* field);
    design::FieldValidation* validationFor(QWidget* field) const;
    void showFieldError(QWidget* field, const QString& message);
    void createPrivateKeyControls();
    void createTagControls();
    void setTagDraft(const SavedProfile& profile);
    void readTagDraft(SavedProfile& profile) const;
    void updateTagControls();
    void updatePrivateKeyControls();
    void updateRowVisibility();
    void setSecurityDraft(const SavedProfile& profile);
    ProfileSecretDrafts secretDrafts() const;
    QWidget* fieldWidget(const QString& field) const;
    SavedProfile draft() const;
    void setDraft(const SavedProfile& profile);
    void refresh();
    void showTest(ProfileTestState state, const QString& detail = {});
    void present(const Presentation& shown);
    void present(ProfileOperation operation, const QString& detail = {});
    void updateDriver();
    bool discardChanges();
    bool validateConnectionDraft(const SavedProfile& profile);
    void connectDraft(bool openQuery);
    void dispatchProfileAction();
    QPointer<EngineAdapter> adapter_;
    QList<SavedProfile> profiles_;
    SavedProfile current_;
    QString pendingSelection_;
    QString managedProfile_, managedAction_;
    std::optional<Presentation> refreshNotice_;
    bool savingDraft_ = false;
    bool connectAfterSave_ = false;
    bool openQueryAfterConnect_ = false;
    bool preservePasswordOnRefresh_ = false;
    bool preserveSshSecretOnRefresh_ = false;
    bool preserveTlsSecretOnRefresh_ = false;
    quint64 token_ = 0;
    quint64 testToken_ = 0;
    ProfileTestState trustState_ = ProfileTestState::Idle;
    quint64 revision_ = 0;
    bool busy_ = false;
    bool connecting_ = false;
    QString connectionSubmissionError_;
    std::optional<quint64> pendingConnection_;
    bool dirty_ = false;
    bool filling_ = false;
    QListWidget* list_;
    QWidget* form_;
    design::DialogSections* sections_ = nullptr;
    design::Text* heading_ = nullptr;
    QFormLayout* formLayout_ = nullptr;
    QLabel* databaseHelp_ = nullptr;
    QList<QWidget*> sqliteRows_, serverRows_, sshRows_;
    QLineEdit *name_, *path_, *host_, *database_, *user_, *password_;
    QComboBox *driver_, *connectBy_, *sshAuthentication_;
    QCheckBox *readOnly_, *saveCredentials_;
    QSpinBox* port_;
    QCheckBox* sshEnabled_;
    QLineEdit *sshHost_, *sshUser_, *sshIdentityFile_, *sshSecret_;
    QSpinBox* sshPort_;
    QLineEdit* tlsSecret_;
    QWidget* tlsSecretField_ = nullptr;
    QComboBox* sshIdentitySource_ = nullptr;
    QComboBox *environment_ = nullptr, *color_ = nullptr, *safety_ = nullptr;
    QLineEdit* environmentLabel_ = nullptr;
    QWidget* environmentLabelRow_ = nullptr;
    SshPrivateKeyEditor* sshPrivateKey_ = nullptr;
    QLabel* sshPrivateKeyHelp_ = nullptr;
    std::optional<SshPrivateKeyDraft> pendingPrivateKey_;
    QPushButton* inspectSshKeys_ = nullptr;
    quint64 trustToken_ = 0, trustRevision_ = 0;
    QString trustPath_;
    QPointer<SshHostKeyDialog> trustDialog_;
    design::StatusLine* statusLine_;
    QPointer<ToastRegion> feedbackToast_;
    QHash<QWidget*, design::FieldValidation*> validations_;
    design::FieldValidation* nameValidation_;
    QList<QPushButton*> actions_;
    QButtonGroup* driverChoices_;
};
}
