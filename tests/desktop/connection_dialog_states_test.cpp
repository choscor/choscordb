#include "bridge/engine_adapter.h"
#include "confirmation_checks.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include "workspace_test.h"
#include "workspace_test_fixture.h"
#include <QCheckBox>
#include <QComboBox>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QPushButton>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QtTest>

namespace {
choscordb::SavedProfile silentProfile(const QString& id, const QTcpServer& server) {
    choscordb::SavedProfile profile;
    profile.id = id;
    profile.name = id;
    profile.driver = "postgres";
    profile.host = "127.0.0.1";
    profile.port = server.serverPort();
    profile.database = "shop";
    profile.user = "shop";
    profile.tls = "disable";
    return profile;
}

struct SilentServerDialog {
    WorkspaceFixture fixture;
    QTcpServer server;
    choscordb::ProfileDialog* dialog = nullptr;

    bool open() {
        if (!server.listen(QHostAddress::LocalHost))
            return false;
        auto* adapter = fixture.workspace.adapter();
        QSignalSpy saved(adapter, &choscordb::EngineAdapter::profileSaved);
        adapter->saveProfile(silentProfile("Shop", server), 9001);
        adapter->saveProfile(silentProfile("Archive", server), 9002);
        if (!QTest::qWaitFor([&] { return saved.count() == 2; }))
            return false;
        fixture.workspace.manageSavedProfile("Shop", "edit");
        dialog = fixture.parent.findChild<choscordb::ProfileDialog*>("profileDialog");
        return dialog && QTest::qWaitFor([this] { return shownName() == "Shop"; });
    }
    QString shownName() const { return dialog->findChild<QLineEdit*>("profileName")->text(); }
    void press(const char* button) const {
        dialog->findChild<QPushButton*>(QLatin1String(button))->click();
    }
};
}

void WorkspaceTest::closingTheConnectionDialogStopsItsWork_data() {
    QTest::addColumn<QString>("action");
    QTest::addColumn<int>("attempts");
    QTest::newRow("while it saves") << "profileSaveConnect" << 0;
    QTest::newRow("while it connects") << "profileConnect" << 1;
}

void WorkspaceTest::closingTheConnectionDialogStopsItsWork() {
    QFETCH(QString, action);
    QFETCH(int, attempts);
    SilentServerDialog f;
    QVERIFY(f.open());
    QSignalSpy submitted(f.dialog, &choscordb::ProfileDialog::connectionSubmitted);
    QSignalSpy arrived(&f.server, &QTcpServer::newConnection);
    f.press(action.toLatin1().constData());
    if (attempts > 0)
        QTRY_COMPARE(arrived.count(), attempts);
    f.press("profileCancel");
    QVERIFY(!f.dialog->isVisible());
    QTest::qWait(500);
    QCOMPARE(submitted.count(), attempts);
    if (attempts > 0) {
        auto* socket = f.server.nextPendingConnection();
        QVERIFY(socket);
        QTRY_COMPARE(socket->state(), QAbstractSocket::UnconnectedState);
        const auto status = [&f] {
            return f.fixture.editor.property("resultStatus").toMap().value("state").toInt();
        };
        QTRY_VERIFY(status() != static_cast<int>(choscordb::QueryState::Connecting));
    }
}

void WorkspaceTest::theConnectionDialogShowsTheRequestedConnection() {
    SilentServerDialog f;
    QVERIFY(f.open());
    QSignalSpy arrived(&f.server, &QTcpServer::newConnection);
    f.press("profileConnect");
    QTRY_COMPARE(arrived.count(), 1);
    f.press("profileCancel");
    f.fixture.workspace.manageSavedProfile("Archive", "edit");
    QTRY_COMPARE(f.shownName(), QString("Archive"));
    QTRY_VERIFY(f.dialog->findChild<QPushButton*>("profileSave")->isEnabled());
}

void WorkspaceTest::discardedConnectionChangesDoNotComeBack() {
    SilentServerDialog f;
    QVERIFY(f.open());
    QTest::keyClicks(f.dialog->findChild<QLineEdit*>("profileName"), "x");
    {
        const auto prompt = confirmNextPrompt();
        f.press("profileCancel");
        QCOMPARE(*prompt, QString("Discard changes?"));
    }
    QVERIFY(!f.dialog->isVisible());
    {
        const auto prompt = confirmNextPrompt();
        f.fixture.newConnection.trigger();
        QCOMPARE(*prompt, QString());
    }
    QCOMPARE(f.shownName(), QString());
}

void WorkspaceTest::aFailedSaveIsReportedAfterTheConnectionDialogCloses() {
    SilentServerDialog f;
    QVERIFY(f.open());
    auto* password = f.dialog->findChild<QLineEdit*>("profilePassword");
    password->setText("private-marker");
    password->setModified(true);
    f.dialog->findChild<QCheckBox*>("profileSaveCredentials")->setChecked(true);
    f.press("profileSave");
    f.press("profileCancel");
    QVERIFY(!f.dialog->isVisible());
    const auto* toast = f.fixture.parent.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(toast);
    QTRY_VERIFY(toast->text().contains("Could not change the saved connection"));
    QVERIFY(!toast->text().contains("private-marker"));
    f.fixture.workspace.manageSavedProfile("Shop", "edit");
    QTRY_VERIFY(f.dialog->findChild<QPushButton*>("profileSave")->isEnabled());
    QCOMPARE(password->text(), QString());
}

void WorkspaceTest::aConnectionEditKeepsTheRowLimitThatWasSetOutside() {
    SilentServerDialog f;
    QVERIFY(f.open());
    f.press("profileCancel");
    auto* adapter = f.fixture.workspace.adapter();
    QSignalSpy listed(adapter, &choscordb::EngineAdapter::profilesReady);
    const auto limit = choscordb::EngineAdapter::rowLimitChoices().constLast();
    const auto storedLimit = [&](quint64 token) {
        listed.clear();
        adapter->listProfiles(token);
        if (!QTest::qWaitFor([&] {
                return !listed.isEmpty() && listed.constLast().at(0).toULongLong() == token;
            }))
            return -1;
        for (const auto& profile : listed.constLast().at(1).value<QList<choscordb::SavedProfile>>())
            if (profile.id == "Shop")
                return static_cast<int>(profile.rowLimit);
        return -1;
    };
    QVERIFY(storedLimit(9003) != static_cast<int>(limit));
    adapter->setProfileRowLimit("Shop", limit, 9004);
    QCOMPARE(storedLimit(9005), static_cast<int>(limit));
    f.fixture.workspace.manageSavedProfile("Shop", "edit");
    auto* save = f.dialog->findChild<QPushButton*>("profileSave");
    QTRY_VERIFY(save->isEnabled());
    save->click();
    QTRY_VERIFY(save->isEnabled());
    QCOMPARE(storedLimit(9006), static_cast<int>(limit));
}

void WorkspaceTest::anSshKeyCheckEndsWithTheConnectionDialog() {
    SilentServerDialog f;
    QVERIFY(f.open());
    f.dialog->findChild<QCheckBox*>("profileSshEnabled")->setChecked(true);
    f.dialog->findChild<QLineEdit*>("profileSshHost")->setText("127.0.0.1");
    f.dialog->findChild<QLineEdit*>("profileSshUser")->setText("operator");
    auto* inspect = f.dialog->findChild<QPushButton*>("profileSshInspectHostKeys");
    QVERIFY(inspect->isEnabled());
    inspect->click();
    QVERIFY(!inspect->isEnabled());
    const auto prompt = confirmNextPrompt();
    f.press("profileCancel");
    QVERIFY(!f.dialog->isVisible());
    f.fixture.workspace.manageSavedProfile("Archive", "edit");
    QTRY_COMPARE(f.shownName(), QString("Archive"));
    QTRY_VERIFY(f.dialog->findChild<QPushButton*>("profileSave")->isEnabled());
    QVERIFY(!f.dialog->findChild<QWidget*>("profileStatusLine")->isVisible());
    f.dialog->findChild<QCheckBox*>("profileSshEnabled")->setChecked(true);
    QVERIFY(inspect->isEnabled());
}

void WorkspaceTest::aConnectionUrlFillsTheForm() {
    WorkspaceFixture f;
    f.newConnection.trigger();
    auto* dialog = f.parent.findChild<choscordb::ProfileDialog*>("profileDialog");
    QVERIFY(dialog);
    QTRY_VERIFY(dialog->findChild<QPushButton*>("profileTest")->isEnabled());
    const auto text = [dialog](const char* field) {
        return dialog->findChild<QLineEdit*>(field)->text();
    };
    dialog->findChild<QPushButton*>("profileFromUrl")->click();
    const QPointer<choscordb::TextPromptDialog> prompt =
        f.parent.findChild<choscordb::TextPromptDialog*>("connectionUrlPrompt");
    QVERIFY(prompt);
    auto* url = prompt->findChild<QLineEdit*>();
    url->setText("not a url");
    QTest::keyClick(url, Qt::Key_Return);
    QTRY_VERIFY(url->accessibleDescription().contains("postgresql://"));
    url->setText("postgresql://ada:s%40fe@db.example.com:6543/shop?application_name=x");
    QTest::keyClick(url, Qt::Key_Return);
    QTRY_COMPARE(text("profileHost"), QString("db.example.com"));
    QTRY_VERIFY(!prompt);
    QCOMPARE(text("profileUser"), QString("ada"));
    QCOMPARE(text("profilePassword"), QString("s@fe"));
    QCOMPARE(text("profileDatabase"), QString("shop"));
    QCOMPARE(dialog->findChild<QComboBox*>("profileDriver")->currentData().toString(),
             QString("postgres"));
    QVERIFY(dialog->findChild<QLabel*>("profileStatus")->text().contains("application_name"));

    auto* host = dialog->findChild<QLineEdit*>("profileHost");
    host->selectAll();
    host->insert("mysql://root@other:3307/stock");
    QCOMPARE(text("profileHost"), QString("other"));
    QCOMPARE(text("profileDatabase"), QString("stock"));
    QCOMPARE(text("profilePassword"), QString());
}
