#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "widgets/backup_dialog/backup_dialog.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/table_export_dialog/table_export_dialog.h"
#include <QComboBox>
#include <QFileDialog>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QTemporaryDir>
#include <QThreadPool>
#include <QtTest>
#include <memory>

using namespace choscordb;

class SaveDestinationTest : public QObject {
    Q_OBJECT
    std::unique_ptr<QTemporaryDir> folder_;
    std::unique_ptr<EngineAdapter> adapter_;
    quint64 connection_ = 0;

    QString write(const QString& name) {
        const auto path = folder_->filePath(name);
        QFile file(path);
        if (file.open(QIODevice::WriteOnly))
            file.write("KEEP");
        return path;
    }
    static QByteArray read(const QString& path) {
        QFile file(path);
        return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
    }
    static QString status(const QWidget& dialog) {
        return dialog.findChild<design::StatusLine*>()->findChild<QLabel*>("statusMessage")->text();
    }
    std::unique_ptr<TableExportDialog> exportToFile() {
        TableExportRequest request;
        request.driver = "sqlite";
        request.objects = {{R"(["main","items"])", "main.items", "table", {}}};
        auto dialog = std::make_unique<TableExportDialog>(adapter_.get(), connection_, request);
        auto* target = dialog->findChild<QComboBox*>("tableExportTarget");
        target->setCurrentIndex(target->findData(false));
        dialog->open();
        return dialog;
    }
    std::unique_ptr<BackupDialog> backUp(const QString& driver) {
        auto dialog = std::make_unique<BackupDialog>(
            adapter_.get(), BackupTarget{connection_, driver, {}, "shop", false, {}});
        dialog->open();
        return dialog;
    }
    static QString browse(QWidget& dialog, const char* button, const char* field,
                          const QString& name) {
        auto* path = dialog.findChild<QLineEdit*>(field);
        QTimer pick;
        connect(&pick, &QTimer::timeout, &dialog, [&pick, &name] {
            for (auto* widget : QApplication::topLevelWidgets()) {
                auto* chooser = qobject_cast<QFileDialog*>(widget);
                if (!chooser || !chooser->isVisible())
                    continue;
                auto* entry = chooser->findChild<QLineEdit*>("fileNameEdit");
                if (entry->text() != name) {
                    entry->setText(name);
                    return;
                }
                pick.stop();
                QMetaObject::invokeMethod(chooser, "accept", Qt::QueuedConnection);
                return;
            }
        });
        pick.start(10);
        dialog.findChild<QPushButton*>(button)->click();
        return path->text();
    }

  private slots:
    void init() {
        folder_ = std::make_unique<QTemporaryDir>();
        adapter_ = std::make_unique<EngineAdapter>();
        const auto path = folder_->filePath("shop.sqlite");
        QVERIFY(QFile(path).open(QIODevice::WriteOnly));
        bool connected = false, finished = false;
        connect(adapter_.get(), &EngineAdapter::eventReady, this,
                [&connected, &finished](const BridgeEvent& event) {
                    connected |= event.kind == "connected";
                    finished |= event.kind == "query_finished";
                });
        const auto connection = adapter_->connectSqlite(path);
        QVERIFY(connection);
        QTRY_VERIFY(connected);
        connection_ = *connection;
        const auto query = adapter_->execute(connection_, "CREATE TABLE items (id INTEGER)");
        QVERIFY(query);
        adapter_->fetchPage(*query);
        QTRY_VERIFY(finished);
        adapter_->releaseQuery(*query);
        disconnect(adapter_.get(), &EngineAdapter::eventReady, this, nullptr);
    }
    void cleanup() {
        adapter_.reset();
        folder_.reset();
    }

    void aTableExportAsksBeforeItReplacesAFile() {
        const auto taken = write("taken.csv");
        const auto dialog = exportToFile();
        dialog->findChild<QLineEdit*>("tableExportPath")->setText(taken);
        auto* start = dialog->findChild<QPushButton*>("tableExportStart");
        const auto declined = declineNextPrompt();
        start->click();
        QTRY_COMPARE(*declined, QString("Replace file"));
        QVERIFY2(declined.text().contains(taken), qPrintable(declined.text()));
        QTRY_VERIFY(!dialog->isRunning());
        QCOMPARE(status(*dialog), QString("Export cancelled."));
        QVERIFY(dialog->isVisible());
        QCOMPARE(read(taken), QByteArray("KEEP"));
        const auto accepted = confirmNextPrompt();
        start->click();
        QTRY_COMPARE(*accepted, QString("Replace file"));
        QTRY_COMPARE(read(taken), QByteArray("\"id\"\r\n"));
        QTRY_VERIFY(!dialog->isVisible());
    }
    void aTableExportToANewFileAsksNothing() {
        const auto dialog = exportToFile();
        const auto path = folder_->filePath("new.csv");
        dialog->findChild<QLineEdit*>("tableExportPath")->setText(path);
        const auto prompt = declineNextPrompt();
        dialog->findChild<QPushButton*>("tableExportStart")->click();
        QTRY_VERIFY(!dialog->isVisible());
        QCOMPARE(read(path), QByteArray("\"id\"\r\n"));
        QVERIFY((*prompt).isEmpty());
    }
    void cancelWhileTheDestinationIsCheckedStartsNothing() {
        const auto dialog = exportToFile();
        const auto path = folder_->filePath("cancelled.csv");
        dialog->findChild<QLineEdit*>("tableExportPath")->setText(path);
        dialog->findChild<QPushButton*>("tableExportStart")->click();
        QVERIFY(dialog->isRunning());
        dialog->findChild<QPushButton*>("tableExportCancel")->click();
        QVERIFY(!dialog->isRunning());
        QVERIFY(!dialog->isVisible());
        QThreadPool::globalInstance()->waitForDone();
        QCoreApplication::processEvents();
        QVERIFY(!dialog->isRunning());
        QVERIFY(!QFileInfo::exists(path));
    }
    void aBackupAsksBeforeItReplacesAFile() {
        const auto taken = write("taken.dump");
        const auto dialog = backUp("postgres");
        dialog->findChild<QLineEdit*>("backupPath")->setText(taken);
        const auto declined = declineNextPrompt();
        dialog->findChild<QPushButton*>("backupStart")->click();
        QTRY_COMPARE(*declined, QString("Replace file"));
        QTRY_VERIFY(!dialog->isRunning());
        QCOMPARE(status(*dialog), QString("The backup stopped. No backup file was written."));
        QCOMPARE(read(taken), QByteArray("KEEP"));
        dialog->findChild<QLineEdit*>("backupPath")->setText(folder_->filePath("other.dump"));
        QVERIFY(!dialog->findChild<design::StatusLine*>()->isVisible());
    }
    void aBackupThatNeedsANewFileMarksTheField() {
        const auto taken = write("taken.sqlite");
        const auto dialog = backUp("sqlite");
        auto* path = dialog->findChild<QLineEdit*>("backupPath");
        path->setText(taken);
        dialog->findChild<QPushButton*>("backupStart")->click();
        auto* validation = dynamic_cast<design::FieldValidation*>(path->parentWidget());
        QVERIFY(validation);
        QCOMPARE(validation->error(),
                 QString("Choose a new file. SQLite cannot back up into an existing file."));
        QVERIFY(!dialog->isRunning());
        QCOMPARE(read(taken), QByteArray("KEEP"));
    }
    void aBrowsedNameGetsTheExtensionAndAsksNothing() {
        const auto name = folder_->filePath("report");
        for (const auto* taken : {"report.csv", "report.sql", "report.dump"})
            write(taken);
        const auto prompt = declineNextPrompt();
        const auto tables = exportToFile();
        QCOMPARE(browse(*tables, "tableExportBrowse", "tableExportPath", name), name + ".csv");
        auto* format = tables->findChild<QComboBox*>("tableExportFormat");
        format->setCurrentIndex(format->findData("sql"));
        QCOMPARE(browse(*tables, "tableExportBrowse", "tableExportPath", name), name + ".sql");
        QCOMPARE(browse(*tables, "tableExportBrowse", "tableExportPath", name + ".txt"),
                 name + ".txt");
        ExportDialog results(adapter_.get());
        results.open();
        QCOMPARE(browse(results, "exportBrowse", "exportDestination", name), name + ".csv");
        const auto server = backUp("postgres");
        QCOMPARE(browse(*server, "backupBrowse", "backupPath", name), name + ".dump");
        const auto file = backUp("sqlite");
        QCOMPARE(browse(*file, "backupBrowse", "backupPath", name), name + ".sqlite");
        QVERIFY((*prompt).isEmpty());
    }
};

QTEST_MAIN(SaveDestinationTest)

#include "save_destination_test.moc"
