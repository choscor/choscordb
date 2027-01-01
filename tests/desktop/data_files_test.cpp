#include "app/main_window.h"
#include "app/object_explorer.h"
#include "bridge/engine_adapter.h"
#include "main_window_ready.h"
#include "models/history_label.h"
#include "toast_checks.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QDialog>
#include <QDir>
#include <QDropEvent>
#include <QFile>
#include <QLabel>
#include <QMimeData>
#include <QPushButton>
#include <QTabWidget>
#include <QTemporaryDir>
#include <QTreeView>
#include <QUrl>
#include <QtTest>

namespace {
constexpr auto kLibraryVariable = "CHOSCORDB_TEST_DUCKDB_LIBRARY";

bool drop(QWidget& target, const QStringList& paths) {
    QMimeData mime;
    QList<QUrl> urls;
    for (const auto& path : paths)
        urls.append(QUrl::fromLocalFile(path));
    mime.setUrls(urls);
    QDragEnterEvent enter(QPointF(10, 10), Qt::CopyAction, &mime, Qt::LeftButton, Qt::NoModifier);
    enter.ignore();
    QApplication::sendEvent(&target, &enter);
    if (!enter.isAccepted())
        return false;
    QDropEvent event(QPointF(10, 10), Qt::CopyAction, &mime, Qt::LeftButton, Qt::NoModifier);
    QApplication::sendEvent(target.window(), &event);
    return event.isAccepted();
}

QString write(const QTemporaryDir& folder, const QString& name, const QByteArray& text) {
    QFile file(folder.filePath(name));
    if (!file.open(QIODevice::WriteOnly) || file.write(text) != text.size() || !file.flush())
        return {};
    return file.fileName();
}
}

class DataFilesTest final : public QObject {
    Q_OBJECT
  private slots:
    void aDroppedDataFileAsksForTheEngineAndCancelOpensNothing() {
        QTemporaryDir folder;
        const auto csv = write(folder, "sales.csv", "id,city\n1,Hanoi\n");
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        window.show();
        QTRY_VERIFY(mainWindowReady(window));
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* adapter = window.findChild<choscordb::EngineAdapter*>();
        if (adapter->driverEngine("duckdb").action.isEmpty())
            QSKIP("DuckDB has no engine for this platform");
        QVERIFY(!drop(window, {write(folder, "notes.txt", "hello")}));
        QVERIFY(drop(window, {csv}));
        auto* dialog = window.findChild<QDialog*>("driverEngineDialog");
        QVERIFY(dialog && dialog->isVisible());
        QCOMPARE(dialog->findChild<QPushButton*>("driverEngineDownload")->text(),
                 QString("Download engine"));
        QVERIFY(!dialog->findChild<QLabel*>("driverEngineText")->text().isEmpty());
        QVERIFY(!dialog->findChild<QWidget*>("driverEngineProgress")->isVisibleTo(dialog));
        dialog->findChild<QPushButton*>("driverEngineCancel")->click();
        QTRY_VERIFY(!window.findChild<QDialog*>("driverEngineDialog"));
        QCOMPARE(tabs->count(), 0);
        QCOMPARE(window.findChild<QTreeView*>("databaseNavigator")->model()->rowCount(), 0);
    }

    void anEmptyDataFileIsRefusedUntilTheNextFileOpens() {
        QTemporaryDir folder;
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        window.show();
        QTRY_VERIFY(mainWindowReady(window));
        QVERIFY(drop(window, {write(folder, "empty.csv", "")}));
        QTRY_VERIFY(toastMessage(&window).contains("The file is empty."));
        QCOMPARE(window.findChild<QTabWidget*>("editorTabs")->count(), 0);
        QVERIFY(!window.findChild<QDialog*>("driverEngineDialog"));
        QVERIFY(drop(window, {write(folder, "sales.csv", "id\n1\n")}));
        QTRY_VERIFY(!toastMessage(&window).contains("The file is empty."));
    }

    void theSqlEditorLeavesADroppedDataFileToTheWindow() {
        QTemporaryDir folder;
        choscordb::SqlEditor editor;
        QMimeData mime;
        mime.setUrls({QUrl::fromLocalFile(folder.filePath("sales.csv"))});
        QDragEnterEvent data(QPointF(10, 10), Qt::CopyAction, &mime, Qt::LeftButton,
                             Qt::NoModifier);
        QApplication::sendEvent(editor.viewport(), &data);
        QVERIFY(!data.isAccepted());
        mime.clear();
        mime.setText("SELECT 1");
        QDragEnterEvent text(QPointF(10, 10), Qt::CopyAction, &mime, Qt::LeftButton,
                             Qt::NoModifier);
        QApplication::sendEvent(editor.viewport(), &text);
        QVERIFY(text.isAccepted());
    }

    void historyNamesADataFile() {
        QTemporaryDir folder;
        const auto file = choscordb::EngineAdapter::dataFile(write(folder, "sales.csv", "id\n1\n"));
        QCOMPARE(file.error, QString());
        choscordb::SavedHistoryEntry entry;
        entry.profileId = file.profile.id;
        entry.profileName = choscordb::EngineAdapter::unsavedProfileName(file.profile.id);
        QCOMPARE(choscordb::historyConnectionLabel(entry, {}), QString("sales.csv"));
        entry.profileId = "saved";
        QCOMPARE(choscordb::historyConnectionLabel(entry, {{"saved", "Shop"}}), QString("Shop"));
    }

    void droppedFilesOpenInOrderAndADamagedFileOpensNothing() {
        const auto library = qEnvironmentVariable(kLibraryVariable);
        if (library.isEmpty())
            QSKIP("CHOSCORDB_TEST_DUCKDB_LIBRARY does not name the DuckDB engine");
        QTemporaryDir folder;
        const QFileInfo engine(library);
        const auto installed = QStringLiteral("engines/%1").arg(engine.dir().dirName());
        QVERIFY(QDir(folder.path()).mkpath(installed));
        QVERIFY(QFile::copy(library, folder.filePath(installed + "/" + engine.fileName())));
        choscordb::MainWindow window(nullptr, folder.filePath("settings.store"));
        window.show();
        QTRY_VERIFY(mainWindowReady(window));
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* tree = window.findChild<QTreeView*>("databaseNavigator");
        const QStringList files{write(folder, "damaged.parquet", "nothing"),
                                write(folder, "sales.csv", "id,city\n1,Hanoi\n2,Osaka\n"),
                                write(folder, "users.tsv", "id\tname\n1\tAn\n")};
        QVERIFY(drop(window, files));
        QTRY_COMPARE_WITH_TIMEOUT(tabs->count(), 2, 20000);
        QCOMPARE(tabs->tabText(0), QString("sales"));
        QCOMPARE(tabs->tabText(1), QString("users"));
        QTRY_COMPARE(tree->model()->rowCount(), 2);
        QCOMPARE(tree->model()->index(0, 0).data().toString(), QString("sales.csv"));
        auto* users = qobject_cast<choscordb::ObjectExplorer*>(tabs->widget(1));
        QVERIFY(users && !users->needsConnection());
        QVERIFY(drop(window, {files[1]}));
        QTRY_COMPARE(tabs->currentIndex(), 0);
        QCOMPARE(tabs->count(), 2);
    }
};

QTEST_MAIN(DataFilesTest)
#include "data_files_test.moc"
