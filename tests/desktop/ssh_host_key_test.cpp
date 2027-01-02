#include "design_system/spinner/spinner.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/profile_dialog/ssh_host_key_dialog.h"
#include "workspace_test.h"
#include "workspace_test_fixture.h"
#include <QDir>

void WorkspaceTest::sshHostKeyReviewRequiresSelectionAndShowsExactFingerprint() {
    choscordb::SshHostKeyCandidate candidate;
    candidate.originalHost = "jump-alias";
    candidate.hostname = "2001:db8::7";
    candidate.port = 2207;
    candidate.hostKeyAlias = "trusted-server-alias";
    candidate.keyType = "ssh-ed25519";
    candidate.sha256 = "SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDE01";
    candidate.publicKey = "public-key-payload";
    candidate.opaqueJson = "opaque-candidate-payload";
    QWidget host;
    host.resize(900, 600);
    host.show();
    choscordb::SshHostKeyDialog review({candidate}, {}, &host);
    QSignalSpy approved(&review, &choscordb::SshHostKeyDialog::approvalRequested);
    QSignalSpy retried(&review, &choscordb::SshHostKeyDialog::retryRequested);
    review.show();
    QApplication::processEvents();
    auto* candidates = review.findChild<QListWidget*>("sshHostKeyCandidates");
    auto* approve = review.findChild<QPushButton*>("sshHostKeyApprove");
    auto* retry = review.findChild<QPushButton*>("sshHostKeyRetry");
    auto* path = review.findChild<QLineEdit*>("sshHostKeyKnownHosts");
    QVERIFY(candidates && approve && retry && path);
    QVERIFY(QDir::isAbsolutePath(path->text()) && path->text().endsWith("known_hosts"));
    QCOMPARE(candidates->currentRow(), -1);
    QVERIFY(!approve->isEnabled());
    auto* alias = review.findChild<QLineEdit*>("sshHostKeyAlias");
    QVERIFY(alias->placeholderText().isEmpty());
    QVERIFY(!alias->isVisibleTo(&review));
    candidates->setCurrentRow(0);
    QVERIFY(alias->isVisibleTo(&review));
    QVERIFY(approve->isEnabled());
    QCOMPARE(review.findChild<QLineEdit*>("sshHostKeyOriginalHost")->text(), QString("jump-alias"));
    QCOMPARE(review.findChild<QLineEdit*>("sshHostKeyHostname")->text(), QString("2001:db8::7"));
    QCOMPARE(review.findChild<QLineEdit*>("sshHostKeyPort")->text(), QString("2207"));
    QCOMPARE(review.findChild<QLineEdit*>("sshHostKeyAlias")->text(),
             QString("trusted-server-alias"));
    QCOMPARE(review.findChild<QLineEdit*>("sshHostKeyFingerprint")->text(), candidate.sha256);
    QCOMPARE(review.findChild<QLineEdit*>("sshHostKeyAlgorithm")->text(), QString("ssh-ed25519"));
    for (const auto& invalid : QStringList{
             "/tmp/invalid\"known-hosts", "relative-known-hosts", ":/known-hosts", "/tmp/known-%h",
             "/tmp/${HOME}-known-hosts", "/tmp/invalid\\hosts", "/tmp/invalid\nhosts"}) {
        path->setText(invalid);
        QVERIFY2(approve->isEnabled(), qPrintable(invalid));
        approve->click();
        QVERIFY2(approved.isEmpty(), qPrintable(invalid));
        int shownErrors = 0;
        for (auto* label : review.findChildren<QLabel*>())
            shownErrors += label->property("designRole").toString() == "fieldError" &&
                           label->isVisible() && !label->text().isEmpty();
        QVERIFY2(shownErrors == 1, qPrintable(invalid));
    }
    const auto knownHosts = QDir::rootPath() + QStringLiteral("tmp/explicit known hosts");
    path->setText(knownHosts);
    QVERIFY(approve->isEnabled());
    QVERIFY(approved.isEmpty());
    approve->click();
    QCOMPARE(approved.count(), 1);
    auto* loading = review.findChild<choscordb::design::Spinner*>("statusLoadingIcon");
    QVERIFY(loading && loading->isVisible());
    QCOMPARE(approved.first().at(1).toString(), knownHosts);
    const auto selected = qvariant_cast<choscordb::SshHostKeyCandidate>(approved.first().at(0));
    QCOMPARE(selected.opaqueJson, candidate.opaqueJson);
    QCOMPARE(selected.sha256, candidate.sha256);
    QVERIFY(!approve->isEnabled());
    review.finishApproval("outcome_unknown");
    auto* status = review.findChild<QLabel*>("sshHostKeyStatus");
    QVERIFY(status && status->isVisible());
    QVERIFY(!loading->isVisible());
    QVERIFY(status->text().contains("unknown"));
    QVERIFY(!host.findChild<choscordb::ToastRegion*>("toastRegion", Qt::FindDirectChildrenOnly));
    review.showFailure("Approval failed for the selected key.");
    QCOMPARE(status->text(), QString("Approval failed for the selected key."));
    QVERIFY(status->isVisible());
    QVERIFY(!retry->isEnabled());
    QVERIFY(approve->isEnabled());
    QCOMPARE(approved.count(), 1);
    approve->click();
    QCOMPARE(approved.count(), 2);
    review.finishApproval("approved");
    QVERIFY(!status->text().contains("Key approved"));
    QVERIFY(status->text().contains("Retry"));
    auto* toast =
        host.findChild<choscordb::ToastRegion*>("toastRegion", Qt::FindDirectChildrenOnly);
    QVERIFY(toast);
    QTRY_VERIFY(toast->text().contains("Key approved"));
    QVERIFY(status->isVisible());
    QVERIFY(retried.isEmpty());
    QVERIFY(retry->isEnabled());
    retry->click();
    QCOMPARE(retried.count(), 1);
    review.invalidate();
    QVERIFY(status->text().contains("The connection profile changed"));
    QVERIFY(status->isVisible());
    QVERIFY(!retry->isEnabled());
    QVERIFY(!approve->isEnabled());
    choscordb::SshHostKeyDialog cancelled({candidate}, "/tmp/unused known hosts");
    QSignalSpy cancelledApproval(&cancelled, &choscordb::SshHostKeyDialog::approvalRequested);
    cancelled.findChild<QListWidget*>("sshHostKeyCandidates")->setCurrentRow(0);
    cancelled.findChild<QPushButton*>("sshHostKeyClose")->click();
    QVERIFY(cancelledApproval.isEmpty());
}
