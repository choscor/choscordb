#include "bridge/engine_adapter.h"
#include "design_system/field/field.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "workspace_test.h"
#include "workspace_test_fixture.h"
#include <QCheckBox>
#include <QComboBox>
#include <QDir>
#include <QLabel>
#include <QLineEdit>
#include <QMap>
#include <QPushButton>
#include <QScrollArea>
#include <QScrollBar>
#include <QTemporaryDir>
#include <QtTest>

void WorkspaceTest::sslTabShowsOnlyTheFieldsThatTheModeUses() {
    choscordb::EngineAdapter adapter;
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    QTRY_VERIFY(dialog.findChild<QPushButton*>("profileTabGeneral")->isEnabled());
    dialog.findChild<QPushButton*>("profileDriverPostgres")->click();
    QCoreApplication::processEvents();
    const auto shown = [&dialog](const char* name) {
        return dialog.findChild<QWidget*>(name)->isVisibleTo(&dialog);
    };
    QVERIFY(!shown("profileTlsEnabled"));
    dialog.findChild<QPushButton*>("profileTabSsl")->click();
    QVERIFY(shown("profileTlsEnabled"));
    QVERIFY(shown("profileTlsOffHelp"));
    QVERIFY(!shown("profileHost"));
    for (const auto* name : {"profileTlsMode", "profileRootCertificate", "profileTlsClientIdentity",
                             "profileTlsClientKey", "profileTlsSecret"})
        QVERIFY2(!shown(name), name);
    dialog.findChild<QCheckBox*>("profileTlsEnabled")->click();
    auto* mode = dialog.findChild<QComboBox*>("profileTlsMode");
    auto* badge = dialog.findChild<QLabel*>("profileTlsModeBadge");
    QVERIFY(!shown("profileTlsOffHelp"));
    QVERIFY(shown("profileTlsMode"));
    QStringList modes;
    for (int index = 0; index < mode->count(); ++index)
        modes.append(mode->itemData(index).toString());
    QCOMPARE(modes, QStringList({"require", "verify_ca", "verify_full"}));
    QCOMPARE(mode->currentData().toString(), QString("require"));
    QCOMPARE(badge->text(), QString("Server not checked"));
    QCOMPARE(badge->property("variant").toString(), QString("warning"));
    QVERIFY(!shown("profileRootCertificate"));
    QVERIFY(shown("profileTlsClientIdentity"));
    QVERIFY(shown("profileTlsClientKey"));
    QVERIFY(!shown("profileTlsSecret"));
    dialog.findChild<QLineEdit*>("profileTlsClientIdentity")->setText("/tmp/client.pem");
    QVERIFY(shown("profileTlsSecret"));
    mode->setCurrentIndex(mode->findData("verify_full"));
    QCOMPARE(badge->text(), QString("Strongest protection"));
    QCOMPARE(badge->property("variant").toString(), QString("success"));
    QVERIFY(shown("profileRootCertificate"));
    dialog.findChild<QPushButton*>("profileDriverOracle")->click();
    QCOMPARE(mode->count(), 2);
    QCOMPARE(mode->currentData().toString(), QString("verify_full"));
    QVERIFY(shown("profileTlsNote"));
    QVERIFY(!shown("profileRootCertificate"));
    QVERIFY(!shown("profileTlsClientIdentity"));
    dialog.findChild<QPushButton*>("profileDriverSqlServer")->click();
    modes.clear();
    for (int index = 0; index < mode->count(); ++index)
        modes.append(mode->itemData(index).toString());
    QCOMPARE(modes, QStringList({"require", "verify_full"}));
    QVERIFY(shown("profileTlsNote"));
    QVERIFY(!shown("profileRootCertificate"));
    QVERIFY(!shown("profileTlsClientIdentity"));
    dialog.findChild<QPushButton*>("profileDriverClickHouse")->click();
    modes.clear();
    for (int index = 0; index < mode->count(); ++index)
        modes.append(mode->itemData(index).toString());
    QCOMPARE(modes, QStringList({"require", "verify_ca", "verify_full"}));
    QVERIFY(shown("profileTlsClientIdentity"));
    mode->setCurrentIndex(mode->findData("verify_ca"));
    QVERIFY(shown("profileRootCertificate"));
    dialog.findChild<QPushButton*>("profileDriverSqlite")->click();
    QVERIFY(!shown("profileTabSsl"));
    QVERIFY(!shown("profileTabSsh"));
    QVERIFY(dialog.findChild<QPushButton*>("profileTabGeneral")->isChecked());
    QVERIFY(shown("profilePath"));
    QCOMPARE(dialog.findChild<QScrollArea*>("profileFormScroll")->horizontalScrollBar()->maximum(),
             0);
}

void WorkspaceTest::duckDbOffersItsEngineAndReportsAFailedDownloadInItsRow() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::EngineAdapter adapter(nullptr, directory.filePath("metadata.sqlite"));
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    auto* save = dialog.findChild<QPushButton*>("profileSave");
    QTRY_VERIFY(save->isEnabled());
    auto* text = dialog.findChild<QLabel*>("profileEngineText");
    auto* action = dialog.findChild<QPushButton*>("profileEngineAction");
    dialog.findChild<QPushButton*>("profileDriverSqlite")->click();
    QVERIFY(!text->isVisibleTo(&dialog));
    QVERIFY(!action->isVisibleTo(&dialog));
    dialog.findChild<QPushButton*>("profileDriverDuckdb")->click();
    QVERIFY(text->isVisibleTo(&dialog));
    QVERIFY(dialog.findChild<QLineEdit*>("profilePath")->isVisibleTo(&dialog));
    if (adapter.driverEngine("duckdb").action.isEmpty())
        QSKIP("DuckDB has no engine for this platform");
    QCOMPARE(action->text(), QString("Download engine"));
    QVERIFY(action->isVisibleTo(&dialog));
    QMap<const char*, QByteArray> network;
    for (const auto* name : {"HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy"}) {
        network.insert(name, qgetenv(name));
        qputenv(name, QByteArray(name).toLower() == "no_proxy" ? "" : "http://127.0.0.1:1");
    }
    action->click();
    QTRY_COMPARE(action->text(), QString("Try again"));
    for (const auto& [name, value] : network.asKeyValueRange())
        qputenv(name, value);
    QVERIFY(text->text().startsWith("Could not install the DuckDB engine"));
    QCOMPARE(text->property("designRole").toString(), QString("fieldError"));
    QVERIFY(!dialog.findChild<QWidget*>("profileEngineProgress")->isVisibleTo(&dialog));
    QVERIFY(save->isEnabled());
}

void WorkspaceTest::sslSettingsAreSavedAndTurningSslOffForgetsThem() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::EngineAdapter adapter(nullptr, directory.filePath("metadata.sqlite"));
    choscordb::ProfileDialog dialog(&adapter);
    auto* save = dialog.findChild<QPushButton*>("profileSave");
    QTRY_VERIFY(save->isEnabled());
    dialog.findChild<QPushButton*>("profileDriverMysql")->click();
    dialog.findChild<QLineEdit*>("profileName")->setText("Verified");
    dialog.findChild<QLineEdit*>("profileHost")->setText("db.example");
    auto* enabled = dialog.findChild<QCheckBox*>("profileTlsEnabled");
    enabled->setChecked(true);
    auto* mode = dialog.findChild<QComboBox*>("profileTlsMode");
    mode->setCurrentIndex(mode->findData("verify_ca"));
    dialog.findChild<QLineEdit*>("profileRootCertificate")->setText("/tmp/ca.pem");
    dialog.findChild<QLineEdit*>("profileTlsClientIdentity")->setText("/tmp/client.pem");
    dialog.findChild<QLineEdit*>("profileTlsClientKey")->setText("/tmp/client.key");
    QSignalSpy saved(&adapter, &choscordb::EngineAdapter::profileSaved);
    save->click();
    QTRY_COMPARE(saved.count(), 1);
    const auto on = qvariant_cast<choscordb::SavedProfile>(saved.at(0).at(1));
    QCOMPARE(on.tls, QString("verify_ca"));
    QCOMPARE(on.rootCertificate, QString("/tmp/ca.pem"));
    QCOMPARE(on.tlsClientIdentity, QString("/tmp/client.pem"));
    QCOMPARE(on.tlsClientKey, QString("/tmp/client.key"));
    QTRY_VERIFY(save->isEnabled());
    QVERIFY(enabled->isChecked());
    QCOMPARE(mode->currentData().toString(), QString("verify_ca"));
    enabled->setChecked(false);
    save->click();
    QTRY_COMPARE(saved.count(), 2);
    const auto off = qvariant_cast<choscordb::SavedProfile>(saved.at(1).at(1));
    QCOMPARE(off.tls, QString("prefer"));
    QVERIFY(off.rootCertificate.isEmpty());
    QVERIFY(off.tlsClientIdentity.isEmpty());
    QVERIFY(off.tlsClientKey.isEmpty());
}

void WorkspaceTest::fieldErrorsOpenTheTabThatHasTheField() {
    choscordb::EngineAdapter adapter;
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    auto* test = dialog.findChild<QPushButton*>("profileTest");
    QTRY_VERIFY(test->isEnabled());
    dialog.findChild<QPushButton*>("profileDriverPostgres")->click();
    dialog.findChild<QLineEdit*>("profileName")->setText("Tabs");
    dialog.findChild<QLineEdit*>("profileHost")->setText("db.example");
    dialog.findChild<QLineEdit*>("profileUser")->setText("operator");
    dialog.findChild<QCheckBox*>("profileTlsEnabled")->setChecked(true);
    dialog.findChild<QLineEdit*>("profileTlsClientKey")->setText("/tmp/client.key");
    test->click();
    auto* identity = dialog.findChild<QLineEdit*>("profileTlsClientIdentity");
    QVERIFY(identity->isVisible());
    QTRY_VERIFY(identity->hasFocus());
    QVERIFY(dynamic_cast<choscordb::design::FieldValidation*>(identity->parentWidget())
                ->error()
                .contains("client certificate"));
    QVERIFY(dialog.findChild<QPushButton*>("profileTabSsl")->isChecked());
    QVERIFY(!dialog.findChild<QWidget*>("profileStatusLine")->isVisible());
    dialog.findChild<QLineEdit*>("profileHost")->clear();
    test->click();
    QVERIFY(dialog.findChild<QPushButton*>("profileTabGeneral")->isChecked());
    QTRY_VERIFY(dialog.findChild<QLineEdit*>("profileHost")->hasFocus());
}

void WorkspaceTest::arrowKeysMoveBetweenTheConnectionTabs() {
    choscordb::EngineAdapter adapter;
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    auto* general = dialog.findChild<QPushButton*>("profileTabGeneral");
    QTRY_VERIFY(general->isEnabled());
    general->setFocus();
    QTest::keyClick(general, Qt::Key_Right);
    QVERIFY(dialog.findChild<QPushButton*>("profileTabLabels")->isChecked());
    QVERIFY(dialog.findChild<QComboBox*>("profileSafety")->isVisible());
    QTest::keyClick(dialog.findChild<QPushButton*>("profileTabLabels"), Qt::Key_Left);
    QVERIFY(general->isChecked());
    dialog.findChild<QPushButton*>("profileDriverPostgres")->click();
    QTest::keyClick(general, Qt::Key_Right);
    QVERIFY(dialog.findChild<QPushButton*>("profileTabSsl")->isChecked());
}

void WorkspaceTest::tabFollowsTheConnectionFormFromTopToBottom() {
    choscordb::EngineAdapter adapter;
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    QVERIFY(QTest::qWaitForWindowActive(&dialog));
    auto* name = dialog.findChild<QLineEdit*>("profileName");
    QTRY_VERIFY(name->isEnabled());
    auto* form = dialog.findChild<QScrollArea*>()->widget();
    auto* driver = dialog.findChild<QComboBox*>("profileDriver");
    auto* choices = dialog.findChild<QWidget*>("profileDriverChoices");
    dialog.findChild<QAbstractButton*>("profileDriverPostgres")->click();
    dialog.findChild<QAbstractButton*>("profileTlsEnabled")->click();
    dialog.findChild<QComboBox*>("profileTlsMode")->setCurrentIndex(2);
    dialog.findChild<QAbstractButton*>("profileSshEnabled")->click();
    for (int index = 0; index < driver->count(); ++index) {
        driver->setCurrentIndex(index);
        for (const char* tab :
             {"profileTabGeneral", "profileTabSsl", "profileTabSsh", "profileTabLabels"}) {
            auto* segment = dialog.findChild<QAbstractButton*>(tab);
            if (!segment->isVisible())
                continue;
            segment->click();
            QTRY_COMPARE(choices->height(), choices->sizeHint().height());
            name->setFocus();
            QList<QWidget*> stops{name};
            for (;;) {
                QTest::keyClick(dialog.focusWidget(), Qt::Key_Tab);
                auto* focused = dialog.focusWidget();
                if (!form->isAncestorOf(focused))
                    break;
                const auto last = stops.last()->mapTo(form, stops.last()->rect().center());
                const auto place = focused->mapTo(form, focused->rect().center());
                const bool sameRow = qAbs(place.y() - last.y()) <= 4;
                QVERIFY2(
                    sameRow ? place.x() > last.x() : place.y() > last.y(),
                    qPrintable(driver->itemText(index) + " " + tab + " " + focused->objectName()));
                stops.append(focused);
            }
            for (auto* control : form->findChildren<QWidget*>()) {
                const bool below =
                    control->mapTo(form, QPoint()).y() > name->mapTo(form, QPoint()).y();
                if (below && control->isVisible() && control->isEnabled() &&
                    (control->focusPolicy() & Qt::TabFocus) && !control->focusProxy())
                    QVERIFY2(stops.contains(control), qPrintable(control->objectName()));
            }
            for (qsizetype stop = stops.size() - 1; stop >= 0; --stop) {
                QTest::keyClick(dialog.focusWidget(), Qt::Key_Backtab);
                QCOMPARE(dialog.focusWidget(), stops[stop]);
            }
            QVERIFY(stops.size() >= 3);
        }
    }
}

void WorkspaceTest::connectionTabsKeepOneLabelColumn() {
    choscordb::EngineAdapter adapter;
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    QTRY_VERIFY(dialog.findChild<QPushButton*>("profileTabGeneral")->isEnabled());
    dialog.findChild<QPushButton*>("profileDriverPostgres")->click();
    QCoreApplication::processEvents();
    auto* name = dialog.findChild<QLineEdit*>("profileName");
    const auto left = name->mapTo(&dialog, QPoint()).x();
    for (const auto* tab : {"profileTabSsl", "profileTabSsh", "profileTabLabels"}) {
        dialog.findChild<QPushButton*>(tab)->click();
        QCoreApplication::processEvents();
        QCOMPARE(name->mapTo(&dialog, QPoint()).x(), left);
    }
}

void WorkspaceTest::aNewConnectionKeepsItsTitleAndShowsItsDefaults() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::EngineAdapter adapter(nullptr, directory.filePath("metadata.sqlite"));
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    auto* save = dialog.findChild<QPushButton*>("profileSave");
    QTRY_VERIFY(save->isEnabled());
    QCOMPARE(dialog.windowTitle(), QString("New connection"));
    for (const auto* name : {"profileEnvironment", "profileColor", "profileSafety"})
        QVERIFY2(!dialog.findChild<QComboBox*>(name)->currentText().isEmpty(), name);
    dialog.findChild<QLineEdit*>("profileName")->setText("Local");
    dialog.findChild<QLineEdit*>("profilePath")->setText(":memory:");
    save->click();
    QTRY_COMPARE(dialog.windowTitle(), QString("Edit connection"));
    QTRY_VERIFY(save->isEnabled());
    QCOMPARE(dialog.windowTitle(), QString("Edit connection"));
}

void WorkspaceTest::focusReturnsAfterAConnectionTest() {
    choscordb::EngineAdapter adapter;
    choscordb::ProfileDialog dialog(&adapter);
    dialog.show();
    auto* test = dialog.findChild<QPushButton*>("profileTest");
    QTRY_VERIFY(test->isEnabled());
    dialog.findChild<QLineEdit*>("profileName")->setText("Local");
    auto* path = dialog.findChild<QLineEdit*>("profilePath");
    path->setText(":memory:");
    QSignalSpy tested(&adapter, &choscordb::EngineAdapter::profileTested);
    test->setFocus();
    test->click();
    QTRY_COMPARE(tested.count(), 1);
    QTRY_VERIFY(test->hasFocus());
}

void WorkspaceTest::aFailedSaveAndConnectShowsOnlyTheFailure() {
    WorkspaceFixture f;
    f.newConnection.trigger();
    auto* dialog = f.parent.findChild<choscordb::ProfileDialog*>("profileDialog");
    auto* saveConnect = dialog->findChild<QPushButton*>("profileSaveConnect");
    QTRY_VERIFY(saveConnect->isEnabled());
    dialog->findChild<QLineEdit*>("profileName")->setText("Missing");
    dialog->findChild<QLineEdit*>("profilePath")
        ->setText(QDir::temp().filePath("choscordb-missing-dir/missing/db.sqlite"));
    saveConnect->click();
    auto* status = dialog->findChild<QWidget*>("profileStatusLine");
    QTRY_VERIFY(status->isVisible() && saveConnect->isEnabled());
    auto* feedback =
        f.parent.findChild<choscordb::ToastRegion*>("toastRegion", Qt::FindDirectChildrenOnly);
    QVERIFY(!feedback || !feedback->isVisible());
    QCOMPARE(status->accessibleDescription(), dialog->findChild<QLabel*>("profileStatus")->text());
}
