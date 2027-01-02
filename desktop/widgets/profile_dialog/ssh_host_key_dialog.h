#pragma once
#include "bridge/engine_adapter.h"
#include "design_system/dialog_shell/dialog_shell.h"
class QFormLayout;
class QLabel;
class QLineEdit;
class QListWidget;
class QPushButton;
namespace choscordb {
namespace design {
class FieldValidation;
class StatusLine;
}
class SshHostKeyDialog final : public DialogShell {
    Q_OBJECT
  public:
    SshHostKeyDialog(const QList<SshHostKeyCandidate>& candidates, const QString& knownHostsPath,
                     QWidget* parent = nullptr);
    void finishApproval(const QString& outcome);
    void showFailure(const QString& error);
    void invalidate();

  signals:
    void approvalRequested(const choscordb::SshHostKeyCandidate& candidate, const QString& path);
    void retryRequested();

  private:
    void createCandidateList();
    void selectCandidate();
    void updateActions();
    QList<SshHostKeyCandidate> candidates_;
    QListWidget* list_;
    QFormLayout* form_;
    QLineEdit *original_, *hostname_, *port_, *alias_, *algorithm_, *fingerprint_, *path_;
    QLabel* status_;
    void showPathError(const QString& error);
    design::FieldValidation* pathValidation_;
    QLabel* pathHelp_;
    design::StatusLine* statusLine_;
    QPushButton *approve_, *retry_;
    bool pending_ = false, valid_ = true, approved_ = false;
};
}
