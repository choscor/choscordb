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
class QProgressBar;
class QSpinBox;
namespace choscordb {
class SshHostKeyDialog;
class ToastRegion;
namespace design {
class DialogSections;
enum class FieldNeed;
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
    void saveDraft(const SavedProfile& profile, bool connectAfter = false);
    void testDraft(const SavedProfile& profile);
    [[nodiscard]] bool hasDraft() const override;
  signals:
    void connectionSubmitted(const choscordb::SavedProfile& profile, quint64 id, bool savedProfile);
    void openQueryRequested(quint64 connection);

  private:
    enum class Tab { General, Ssl, Ssh, Labels };
    void touch();
    QWidget* createDriverChoices();
    void createTabs();
    void setTab(Tab tab);
    QWidget* rowFor(QWidget* field) const;
    void showTabFor(QWidget* field);
    void updateTabs();
    void orderFocus();
    void addTabRow(Tab tab, const QString& label, QWidget* row, design::FieldNeed need = {});
    QLabel* addHelpRow(Tab tab, const QString& text, const QString& label = {});
    QWidget* fileRow(QLineEdit* field, const char* browseName, const QString& title);
    QWidget* hostPortRow(QWidget* host, QSpinBox* port);
    static void setChoices(QComboBox* box, const QList<CodeLabel>& choices);
    void createTlsControls(QLineEdit* rootCertificate, QLineEdit* clientIdentity,
                           QLineEdit* clientKey, QLineEdit* secret);
    void setTlsDraft(const SavedProfile& profile);
    void readTlsDraft(SavedProfile& profile) const;
    void updateTlsControls();
    void createEngineControls();
    void showDriverEngine(const DriverEngine& engine);
    void updateDriverEngine();
    bool isSaved(const QString& id) const;
    void updateTitle();
    void createTrustControls();
    void inspectHostKeys();
    void updateTrustControls();
    bool stepTrust(ProfileTestEvent event, const QString& detail = {});
    QWidget* validated(QWidget* field);
    void trackValidation(QWidget* field, design::FieldValidation* validation);
    design::FieldValidation* validationFor(QWidget* field) const;
    void showFieldError(QWidget* field, const QString& message);
    void createPrivateKeyControls();
    void createUrlControls();
    void promptUrl();
    void fillFromUrl(const QString& url);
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
    bool stepForm(ProfileFormEvent event);
    bool busy() const;
    void connectForm();
    void showProfiles(const QList<SavedProfile>& profiles);
    void showRequested();
    void showFailure(const QString& error);
    void finishChange(ProfileOperation operation, const QString& warning);
    void followConnection(const BridgeEvent& event);
    void endWork();
    void restoreSecrets(const ProfileSecretDrafts& secrets);
    void refresh();
    void loadProfiles();
    void showTest(ProfileTestState state, const QString& detail = {});
    void present(const Presentation& shown);
    void present(ProfileOperation operation, const QString& detail = {});
    void updateDriver();
    bool discardChanges();
    bool validateConnectionDraft(const SavedProfile& profile);
    void connectDraft(bool openQuery);
    void submitConnection(bool openQuery);
    void dispatchProfileAction();
    QPointer<EngineAdapter> adapter_;
    QList<SavedProfile> profiles_;
    SavedProfile current_;
    std::optional<QString> requested_;
    std::optional<ProfileSecretDrafts> heldSecrets_;
    QString managedProfile_, managedAction_;
    std::optional<Presentation> refreshNotice_;
    ProfileFormState formState_ = ProfileFormState::Ready;
    bool openQueryAfterConnect_ = false;
    quint64 token_ = 0;
    ProfileTestState trustState_ = ProfileTestState::Idle;
    quint64 revision_ = 0;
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
    Tab tab_ = Tab::General;
    QButtonGroup* tabs_ = nullptr;
    QHash<QWidget*, Tab> rowTabs_;
    QPointer<QWidget> focusBeforeWork_;
    QList<QWidget*> fileRows_, serverRows_, sshRows_;
    QLabel* engineText_ = nullptr;
    QProgressBar* engineProgress_ = nullptr;
    QPushButton* engineAction_ = nullptr;
    QTimer* enginePoll_ = nullptr;
    DriverEngine engine_;
    QLineEdit *name_, *path_, *host_, *database_, *user_, *password_;
    QComboBox *driver_, *connectBy_, *sshAuthentication_;
    QCheckBox *readOnly_, *saveCredentials_;
    QSpinBox* port_;
    QCheckBox* sshEnabled_;
    QLineEdit *sshHost_, *sshUser_, *sshIdentityFile_, *sshSecret_;
    QSpinBox* sshPort_;
    QCheckBox* tlsEnabled_ = nullptr;
    QComboBox* tlsMode_ = nullptr;
    QLineEdit *rootCertificate_ = nullptr, *tlsClientIdentity_ = nullptr;
    QLineEdit *tlsClientKey_ = nullptr, *tlsSecret_ = nullptr;
    QLabel *tlsOffHelp_ = nullptr, *tlsModeBadge_ = nullptr, *tlsModeHelp_ = nullptr;
    QLabel* tlsNote_ = nullptr;
    QList<QWidget*> rootCertificateRows_, tlsClientRows_;
    bool tlsChecksCertificate_ = false;
    QComboBox* sshIdentitySource_ = nullptr;
    QComboBox *environment_ = nullptr, *color_ = nullptr, *safety_ = nullptr, *assistant_ = nullptr;
    QLineEdit* environmentLabel_ = nullptr;
    SshPrivateKeyEditor* sshPrivateKey_ = nullptr;
    QLabel* sshPrivateKeyHelp_ = nullptr;
    QPushButton* inspectSshKeys_ = nullptr;
    quint64 trustToken_ = 0, trustRevision_ = 0;
    QString trustPath_;
    QPointer<SshHostKeyDialog> trustDialog_;
    design::StatusLine* statusLine_ = nullptr;
    QPointer<ToastRegion> feedbackToast_;
    std::optional<Presentation> toastShown_;
    QHash<QWidget*, design::FieldValidation*> validations_;
    design::FieldValidation* nameValidation_;
    QList<QPushButton*> actions_;
    QButtonGroup* driverChoices_;
};
}
