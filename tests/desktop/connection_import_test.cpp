#include "app/main_window.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "toast_checks.h"
#include "widgets/connection_import_dialog/connection_import_dialog.h"
#include "widgets/connection_tree/connection_tree.h"
#include <QCheckBox>
#include <QComboBox>
#include <QDir>
#include <QFile>
#include <QLineEdit>
#include <QPushButton>
#include <QSignalSpy>
#include <QStandardItemModel>
#include <QTableView>
#include <QTemporaryDir>
#include <QTest>

using namespace choscordb;

namespace {
constexpr auto Sample = R"({"connections": {
  "a": {"provider": "sqlite", "driver": "sqlite_jdbc", "name": "Notes", "folder": "Work",
    "configuration": {"database": "/data/notes.db"}},
  "b": {"provider": "sqlite", "driver": "sqlite_jdbc", "name": "Orders",
    "configuration": {"database": "/data/orders.db"}},
  "c": {"provider": "snowflake", "driver": "snowflake_jdbc", "name": "Warehouse", "configuration": {}}
}})";

struct Desk {
    explicit Desk(const QString& path) : window(nullptr, path) {
        window.show();
        adapter = window.findChild<QueryWorkspace*>()->adapter();
        tree = window.findChild<ConnectionTree*>("savedConnections");
    }
    ConnectionImportDialog* open() const {
        window.findChild<QAction*>("importConnections")->trigger();
        return window.findChild<ConnectionImportDialog*>();
    }
    MainWindow window;
    EngineAdapter* adapter = nullptr;
    ConnectionTree* tree = nullptr;
};

template <typename T> T* part(const QWidget* dialog, const char* name) {
    return dialog->findChild<T*>(QString("connectionImport") + name);
}

QStandardItem* cell(const QWidget* dialog, int row, int column) {
    return qobject_cast<QStandardItemModel*>(part<QTableView>(dialog, "Rows")->model())
        ->item(row, column);
}
}

class ConnectionImportTest final : public QObject {
    Q_OBJECT
    std::unique_ptr<QTemporaryDir> home_;
    QByteArray previousHome_;

    [[nodiscard]] QString path() const { return home_->filePath("choscordb.sqlite"); }
    [[nodiscard]] QString sample(const QString& name, const QByteArray& contents = Sample) const {
        const QFileInfo target(home_->filePath(name));
        QDir().mkpath(target.absolutePath());
        QFile file(target.absoluteFilePath());
        if (!file.open(QIODevice::WriteOnly) || file.write(contents) != contents.size())
            return {};
        return target.absoluteFilePath();
    }

  private slots:
    void init() {
        home_ = std::make_unique<QTemporaryDir>();
        previousHome_ = qgetenv("HOME");
        qputenv("HOME", home_->path().toUtf8());
        qunsetenv("XDG_DATA_HOME");
    }
    void cleanup() { qputenv("HOME", previousHome_); }

    void theInstalledAppIsReadAndUndoRemovesTheImport() {
        const auto file =
            sample(".local/share/DBeaverData/workspace6/General/.dbeaver/data-sources.json");
        Desk desk(path());
        QPointer<ConnectionImportDialog> dialog = desk.open();
        QVERIFY(dialog);
        auto* rows = part<QTableView>(dialog, "Rows");
        QTRY_COMPARE(rows->model()->rowCount(), 3);
        QCOMPARE(part<QComboBox>(dialog, "Source")->currentText(), QString("DBeaver (General)"));
        QCOMPARE(part<QLineEdit>(dialog, "Path")->text(), QDir::toNativeSeparators(file));
        QCOMPARE(cell(dialog, 0, 3)->text(), QString("Work"));
        QVERIFY(!cell(dialog, 2, 0)->isCheckable());
        QCOMPARE(cell(dialog, 2, 4)->text(),
                 QString("Skipped. ChoscorDB cannot open snowflake connections."));
        const QFontMetrics metrics(rows->font());
        const QRect column(0, 0, rows->columnWidth(4), QWIDGETSIZE_MAX);
        QVERIFY(
            rows->rowHeight(2) >=
            metrics.boundingRect(column, Qt::TextWordWrap, cell(dialog, 2, 4)->text()).height());
        QVERIFY(part<QCheckBox>(dialog, "Passwords")->isHidden());
        auto* note = part<QLabel>(dialog, "PasswordNote");
        QVERIFY(note->isVisible() && note->text().startsWith("Passwords are not imported."));
        auto* start = part<QPushButton>(dialog, "Start");
        QCOMPARE(start->text(), QString("Import 2 connections"));
        start->click();
        QTRY_COMPARE(desk.tree->count(), 2);
        QTRY_VERIFY(!dialog);
        QVERIFY(toastMessage(&desk.window).contains("Imported 2 connections."));
        QCOMPARE(desk.tree->folders().size(), 1);
        auto* undo = desk.window.findChild<QPushButton*>("toastAction");
        QVERIFY(undo && undo->isVisible());
        undo->click();
        QTRY_COMPARE(desk.tree->count(), 0);
        QTRY_VERIFY(desk.tree->folders().isEmpty());
        QTRY_VERIFY(toastMessage(&desk.window).isEmpty());
    }

    void returnInThePathShowsTheConnectionsBeforeTheImport() {
        Desk desk(path());
        const QPointer<ConnectionImportDialog> dialog = desk.open();
        auto* field = part<QLineEdit>(dialog, "Path");
        QSignalSpy listed(desk.adapter, &EngineAdapter::profilesReady);
        QTRY_VERIFY(!listed.isEmpty());
        field->setFocus();
        field->setText(sample("copy.json"));
        QTest::keyClick(field, Qt::Key_Return);
        auto* rows = part<QTableView>(dialog, "Rows");
        QTRY_COMPARE(rows->model()->rowCount(), 3);
        QTRY_VERIFY(rows->hasFocus());
        QVERIFY(dialog && dialog->isVisible());
        QCOMPARE(desk.tree->count(), 0);
        dialog->reject();
    }

    void savedConnectionsAreNotChosenAgain() {
        QVERIFY(!sample(".local/share/DBeaverData/workspace6/General/.dbeaver/data-sources.json")
                     .isEmpty());
        Desk desk(path());
        SavedProfile saved;
        saved.id = "notes";
        saved.name = "My notes";
        saved.path = "/data/notes.db";
        desk.adapter->saveProfile(saved, 7000);
        QTRY_COMPARE(desk.tree->count(), 1);
        auto* dialog = desk.open();
        QTRY_COMPARE(part<QTableView>(dialog, "Rows")->model()->rowCount(), 3);
        QCOMPARE(cell(dialog, 0, 4)->text(), QString("Already saved."));
        QCOMPARE(cell(dialog, 0, 0)->checkState(), Qt::Unchecked);
        auto* start = part<QPushButton>(dialog, "Start");
        QCOMPARE(start->text(), QString("Import 1 connection"));
        auto* all = part<QPushButton>(dialog, "SelectAll");
        all->click();
        QVERIFY(!start->isEnabled());
        all->click();
        QCOMPARE(start->text(), QString("Import 2 connections"));
        dialog->reject();
    }

    void aWrongFileShowsTheReasonAndAnotherFileCanBeRead() {
        Desk desk(path());
        auto* dialog = desk.open();
        auto* source = part<QComboBox>(dialog, "Source");
        QVERIFY(source->isHidden());
        QVERIFY(part<QLabel>(dialog, "Description")->text().contains("did not find"));
        auto* field = part<QLineEdit>(dialog, "Path");
        QSignalSpy listed(desk.adapter, &EngineAdapter::profilesReady);
        QTRY_VERIFY(!listed.isEmpty());
        field->setText(sample("notes.txt", "hello"));
        QTRY_VERIFY(field->accessibleDescription().contains("not a connection file"));
        QVERIFY(!part<QPushButton>(dialog, "Start")->isEnabled());
        auto* password = part<QLineEdit>(dialog, "FilePassword");
        QVERIFY(!password->isVisible());
        field->setText(
            sample("a.tableplusconnection", QByteArray("\x03\x01", 2) + QByteArray(80, 'x')));
        QTRY_VERIFY(password->isVisible());
        QVERIFY(password->accessibleDescription().contains("Enter the password"));
        QVERIFY(field->accessibleDescription().isEmpty());
        password->setText("wrong");
        QTRY_VERIFY(password->accessibleDescription().contains("does not open this file"));
        QCOMPARE(password->text(), QString("wrong"));
        field->setText(sample("copy.json"));
        QTRY_COMPARE(part<QTableView>(dialog, "Rows")->model()->rowCount(), 3);
        QVERIFY(field->accessibleDescription().isEmpty());
        QVERIFY(!password->isVisible() && password->text().isEmpty());
        dialog->reject();
    }
};

QTEST_MAIN(ConnectionImportTest)
#include "connection_import_test.moc"
