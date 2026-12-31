#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/status_line/status_line.h"
#include "widgets/migration_dialog/migration_dialog.h"
#include "widgets/table_export_dialog/table_export_dialog.h"
#include <QComboBox>
#include <QLabel>
#include <QListWidget>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QScrollBar>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QtTest>
#include <algorithm>
#include <memory>
#include <optional>

using choscordb::BridgeEvent;
using choscordb::EngineAdapter;
using choscordb::MigrationDialog;
using choscordb::TableExportObject;

class MigrationDialogTest : public QObject {
    Q_OBJECT
    std::unique_ptr<QTemporaryDir> folder_;
    std::unique_ptr<EngineAdapter> adapter_;
    quint64 source_ = 0;
    quint64 target_ = 0;

    std::optional<quint64> connectFile(const QString& name) {
        bool connected = false;
        const auto watch = connect(
            adapter_.get(), &EngineAdapter::eventReady, this,
            [&connected](const BridgeEvent& event) { connected |= event.kind == "connected"; });
        const auto path = folder_->filePath(name);
        QFile file(path);
        if (!file.open(QIODevice::WriteOnly))
            return std::nullopt;
        file.close();
        const auto connection = adapter_->connectSqlite(path);
        const bool ready = connection && QTest::qWaitFor([&connected] { return connected; });
        disconnect(watch);
        return ready ? connection : std::nullopt;
    }
    bool execute(quint64 connection, const QString& sql) {
        bool finished = false;
        const auto watch = connect(
            adapter_.get(), &EngineAdapter::eventReady, this,
            [&finished](const BridgeEvent& event) { finished |= event.kind == "query_finished"; });
        const auto query = adapter_->execute(connection, sql);
        if (query)
            adapter_->fetchPage(*query);
        const bool done = query && QTest::qWaitFor([&finished] { return finished; });
        disconnect(watch);
        if (query)
            adapter_->releaseQuery(*query);
        return done;
    }
    static TableExportObject table(const QString& name) {
        return {QStringLiteral("[\"main\",\"%1\"]").arg(name),
                QStringLiteral("\"main\".\"%1\"").arg(name),
                "table",
                {}};
    }
    std::unique_ptr<MigrationDialog> dialog(const QStringList& names, bool withTarget = true,
                                            const QString& targetDriver = "sqlite",
                                            const QString& sourceDriver = "sqlite") {
        QList<TableExportObject> tables;
        for (const auto& name : names)
            tables.append(table(name));
        QList<choscordb::MigrationTarget> targets;
        if (withTarget)
            targets.append({target_, "Copy", targetDriver, {}});
        auto shown = std::make_unique<MigrationDialog>(
            adapter_.get(), choscordb::MigrationSource{source_, "Shop", sourceDriver, tables},
            targets);
        shown->show();
        shown->activateWindow();
        return QTest::qWaitForWindowActive(shown.get()) ? std::move(shown) : nullptr;
    }
    static QString status(QWidget& dialog) {
        return dialog.findChild<choscordb::design::StatusLine*>("migrationStatusLine")
            ->findChild<QLabel*>()
            ->text();
    }
    static QPushButton* button(QWidget& dialog, const char* name) {
        return dialog.findChild<QPushButton*>(name);
    }

  private slots:
    void init() {
        QTest::failOnWarning(QRegularExpression("QObject::connect"));
        folder_ = std::make_unique<QTemporaryDir>();
        adapter_ = std::make_unique<EngineAdapter>();
        const auto source = connectFile("source.sqlite");
        const auto target = connectFile("target.sqlite");
        QVERIFY(source && target);
        source_ = *source;
        target_ = *target;
        QVERIFY(
            execute(source_, "CREATE TABLE orders (id INTEGER PRIMARY KEY, total DECIMAL(9,2))"));
        QVERIFY(execute(source_, "INSERT INTO orders VALUES (1, 2.5), (2, 3.5)"));
        QVERIFY(execute(source_, "CREATE TABLE child (id INTEGER PRIMARY KEY, "
                                 "parent INTEGER REFERENCES orders (id))"));
    }
    void cleanup() {
        adapter_.reset();
        folder_.reset();
    }
    void aCopyWithoutDifferencesClosesAndNamesTheTarget() {
        auto copy = dialog({"orders", "child"});
        QVERIFY(!copy->findChild<QPlainTextEdit*>("migrationNotes")->isVisible());
        QSignalSpy copied(copy.get(), &MigrationDialog::tablesCopied);
        button(*copy, "migrationStart")->click();
        QTRY_COMPARE(copied.count(), 1);
        QCOMPARE(copied.first().first().toULongLong(), target_);
        QTRY_VERIFY(!copy->isVisible());
        QVERIFY(execute(target_, "INSERT INTO child VALUES (1, 2)"));
    }
    void aCopyWithDifferencesStaysOpenAndListsThem() {
        auto copy = dialog({"child"});
        button(*copy, "migrationStart")->click();
        auto* notes = copy->findChild<QPlainTextEdit*>("migrationNotes");
        QTRY_VERIFY(notes->isVisible());
        QVERIFY2(notes->toPlainText().contains("the foreign key on parent was not copied"),
                 qPrintable(notes->toPlainText()));
        QTRY_COMPARE(button(*copy, "migrationCancel")->text(), QString("Close"));
        QVERIFY(copy->isVisible());
        QVERIFY(!button(*copy, "migrationStart")->isEnabled());
        button(*copy, "migrationCancel")->click();
        QTRY_VERIFY(!copy->isVisible());
    }
    void aTableThatExistsIsKeptAndTheErrorIsShownOnce() {
        QVERIFY(execute(target_, "CREATE TABLE orders (kept TEXT)"));
        auto copy = dialog({"orders"});
        button(*copy, "migrationStart")->click();
        QTRY_VERIFY2(status(*copy).contains("The target database did not change."),
                     qPrintable(status(*copy)));
        QCOMPARE(button(*copy, "migrationStart")->text(), QString("Retry"));
        QVERIFY(execute(target_, "INSERT INTO orders (kept) VALUES ('yes')"));
        button(*copy, "migrationCancel")->click();
    }
    void theErrorDoesNotCutTheLimits() {
        const auto taken = QString(70, QLatin1Char('n'));
        for (const auto connection : {source_, target_})
            QVERIFY(execute(connection, QStringLiteral("CREATE TABLE %1 (id INTEGER)").arg(taken)));
        QStringList names{taken};
        for (int index = 0; index < 4; ++index) {
            names.append(QStringLiteral("part_%1").arg(index));
            QVERIFY(
                execute(source_, QStringLiteral("CREATE TABLE %1 (id INTEGER)").arg(names.last())));
        }
        auto copy = dialog(names, true, "redis", "redis");
        button(*copy, "migrationStart")->click();
        QTRY_VERIFY(status(*copy).contains("The target database did not change."));
        const auto* limits = copy->findChild<QLabel*>("migrationLimits");
        QTRY_VERIFY2(limits->height() >= limits->heightForWidth(limits->width()),
                     qPrintable(QStringLiteral("%1 of %2")
                                    .arg(limits->height())
                                    .arg(limits->heightForWidth(limits->width()))));
        button(*copy, "migrationCancel")->click();
    }
    void escapeStopsACopyThatRuns() {
        QVERIFY(execute(source_, "CREATE TABLE large AS WITH RECURSIVE n (id) AS (SELECT 1 UNION "
                                 "ALL SELECT id + 1 FROM n WHERE id < 200000) SELECT id FROM n"));
        auto copy = dialog({"large"});
        button(*copy, "migrationStart")->setFocus();
        button(*copy, "migrationStart")->click();
        QCOMPARE(copy->window()->focusWidget(), copy.get());
        QTest::keyClick(copy.get(), Qt::Key_Escape);
        QTRY_VERIFY(!copy->isVisible());
        QVERIFY(execute(target_, "CREATE TABLE large (id INTEGER)"));
    }
    void aSecondSpaceDoesNotCancelTheCopyThatTheFirstStarted() {
        QVERIFY(execute(source_, "CREATE TABLE large AS WITH RECURSIVE n (id) AS (SELECT 1 UNION "
                                 "ALL SELECT id + 1 FROM n WHERE id < 200000) SELECT id FROM n"));
        auto copy = dialog({"large"});
        QSignalSpy copied(copy.get(), &MigrationDialog::tablesCopied);
        button(*copy, "migrationStart")->setFocus();
        QTest::keyClick(copy->focusWidget(), Qt::Key_Space);
        QVERIFY(!button(*copy, "migrationStart")->isEnabled());
        QTest::keyClick(copy->window()->focusWidget(), Qt::Key_Space);
        QVERIFY(button(*copy, "migrationCancel")->isEnabled());
        QTRY_COMPARE_WITH_TIMEOUT(copied.count(), 1, 30000);
    }
    void anExportFormThatDoesNotFitScrollsAndKeepsItsRows() {
        choscordb::TableExportRequest request;
        request.objects = {table("customers"), table("orders"), table("payments")};
        for (const int height : {520, 1000}) {
            QWidget owner;
            owner.resize(900, height);
            owner.show();
            choscordb::TableExportDialog dialog(adapter_.get(), source_, request, &owner);
            dialog.show();
            auto* tables = dialog.findChild<QListWidget*>("tableExportTables");
            auto* scroll = dialog.findChild<QScrollArea*>("tableExportScroll");
            QVERIFY(tables && scroll);
            QTRY_COMPARE(scroll->verticalScrollBar()->maximum() == 0, height == 1000);
            QVERIFY(dialog.height() <= height);
            QVERIFY(tables->viewport()->rect().contains(tables->visualItemRect(tables->item(2))));
        }
    }
    void aTargetThatStoresAnotherFormIsRefusedWithTheReason() {
        auto copy = dialog({"orders"}, true, "mongodb");
        QVERIFY(!button(*copy, "migrationStart")->isEnabled());
        const auto labels = copy->findChildren<QLabel*>();
        QVERIFY(std::ranges::any_of(labels, [](const QLabel* label) {
            return label->isVisible() &&
                   label->text().contains("Rows of a SQL database cannot go to MongoDB.");
        }));
        QVERIFY(!copy->findChild<QLabel*>("migrationLimits")->isVisible());
    }
    void theDialogNamesWhatTheSourceStores() {
        const TableExportObject orders{"orders", "orders", "table", {}};
        const QList<choscordb::MigrationTarget> targets{{target_, "Files", "sqlite", {}},
                                                        {target_, "Copy", "mongodb", {}}};
        MigrationDialog copy(adapter_.get(),
                             choscordb::MigrationSource{source_, "Shop", "mongodb", {orders}},
                             targets);
        copy.show();
        QCOMPARE(copy.windowTitle(), QString("Copy collections"));
        QCOMPARE(copy.findChild<QComboBox*>("migrationTarget")->currentText(), QString("Copy"));
        QVERIFY(button(copy, "migrationStart")->isEnabled());
        QVERIFY(copy.findChild<QLabel*>("migrationLimits")->text().contains("documents"));
    }
    void aCopyNeedsATableAndAnotherConnection() {
        auto alone = dialog({"orders"}, false);
        QVERIFY(!button(*alone, "migrationStart")->isEnabled());
        auto copy = dialog({"orders"});
        auto* tables = copy->findChild<QListWidget*>("migrationTables");
        tables->item(0)->setCheckState(Qt::Unchecked);
        QSignalSpy copied(copy.get(), &MigrationDialog::tablesCopied);
        button(*copy, "migrationStart")->click();
        const auto labels = copy->findChildren<QLabel*>();
        QCOMPARE(std::ranges::count_if(labels,
                                       [](const QLabel* label) {
                                           return label->isVisible() &&
                                                  label->text().contains("Choose what to copy.");
                                       }),
                 1);
        QCOMPARE(copied.count(), 0);
        QVERIFY(copy->isVisible());
    }
};

QTEST_MAIN(MigrationDialogTest)
#include "migration_dialog_test.moc"
