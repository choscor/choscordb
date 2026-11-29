#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/menu/embedded_popup.h"
#include "main_window_ready.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QClipboard>
#include <QDateTimeEdit>
#include <QDialog>
#include <QFile>
#include <QFileDialog>
#include <QGuiApplication>
#include <QLabel>
#include <QLocale>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPointer>
#include <QPushButton>
#include <QSignalSpy>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QtTest>

class GridSetValueTest : public QObject {
    Q_OBJECT
    static bool run(choscordb::MainWindow& window, choscordb::SqlEditor* editor,
                    const QString& sql) {
        auto* action = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        if (!QTest::qWaitFor([action] { return action->isEnabled(); }))
            return false;
        messages->clear();
        editor->setText(sql);
        action->trigger();
        return QTest::qWaitFor(
            [messages] { return messages->toPlainText().contains("Completed"); });
    }
    static QAction* setValueAction(QTableView* grid, const QModelIndex& cell, const QString& name) {
        QAction* found = nullptr;
        QTimer poll;
        connect(&poll, &QTimer::timeout, grid, [&found, &poll, name] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            if (!menu)
                return;
            poll.stop();
            for (auto* action : menu->actions())
                if (action->menu() && action->menu()->objectName() == "setValueMenu" &&
                    action->isEnabled())
                    found = action->menu()->findChild<QAction*>(name);
            menu->close();
        });
        poll.start(10);
        grid->customContextMenuRequested(grid->visualRect(cell).center());
        return found;
    }

  private slots:
    void setValueStagesDialectExpressionsAndReportsUnsupportedChoices() {
        choscordb::MainWindow window;
        window.show();
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        QVERIFY(run(window, editor,
                    "CREATE TABLE stamped (id INTEGER PRIMARY KEY, name TEXT, stamp TIMESTAMP);"));
        QVERIFY(run(window, editor, "INSERT INTO stamped VALUES (1, 'before', NULL);"));
        const auto connection = editor->connectionTarget().value_or(0);
        choscordb::ObjectExplorer explorer(sql->adapter());
        auto& data = *new choscordb::ObjectDataWorkspace(sql);
        explorer.installDataWidget(&data);
        connect(&explorer, &choscordb::ObjectExplorer::dataRequested, &data,
                &choscordb::ObjectDataWorkspace::openObject);
        explorer.restoreObject(connection, R"(["main","stamped"])", "stamped", "table");
        explorer.selectPane(5);
        explorer.show();
        explorer.activateRestoredObject();
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = grid->model();
        QTRY_COMPARE(model->rowCount(), 1);
        QTRY_VERIFY(model->flags(model->index(0, 2)) & Qt::ItemIsEditable);
        grid->setCurrentIndex(model->index(0, 2));
        grid->findChild<QAction*>("editCell")->trigger();
        auto* sheet = data.window()->findChild<QDialog*>("cellEditSheet");
        QVERIFY(sheet);
        QTRY_VERIFY(sheet->isVisible());
        auto* picker = sheet->findChild<QDateTimeEdit*>("cellEditDateTime");
        QVERIFY(picker && picker->isVisible());
        picker->setDateTime(QDateTime(QDate(2026, 2, 3), QTime(4, 5, 6)));
        QCOMPARE(sheet->findChild<QPlainTextEdit*>("cellEditText")->toPlainText(),
                 QString("2026-02-03 04:05:06"));
        sheet->reject();
        QTRY_VERIFY(!sheet->isVisible());
        grid->setCurrentIndex(model->index(0, 1));
        grid->findChild<QAction*>("editCell")->trigger();
        QTRY_VERIFY(sheet->isVisible());
        QVERIFY(!picker->isVisible());
        sheet->reject();
        QTRY_VERIFY(!sheet->isVisible());
        auto* now = setValueAction(grid, model->index(0, 2), "setValue_now");
        QVERIFY(now);
        now->trigger();
        QCOMPARE(model->index(0, 2).data().toString(), QString("CURRENT_TIMESTAMP"));
        auto* empty = setValueAction(grid, model->index(0, 1), "setValue_empty");
        QVERIFY(empty);
        empty->trigger();
        QCOMPARE(model->index(0, 1).data().toString(), QString());
        auto* fallback = setValueAction(grid, model->index(0, 1), "setValue_default");
        QVERIFY(fallback);
        fallback->trigger();
        QVERIFY(data.findChild<QPlainTextEdit*>("objectDataMessages")
                    ->toPlainText()
                    .contains("SQLite cannot set an existing row to the column default."));
        QString review;
        QTimer reviewPoll;
        connect(&reviewPoll, &QTimer::timeout, &data, [&] {
            auto* dialog =
                qobject_cast<QDialog*>(choscordb::design::DialogPresentation::activeDialog());
            auto* text = dialog ? dialog->findChild<QPlainTextEdit*>("gridEditReview") : nullptr;
            if (!text || !review.isEmpty())
                return;
            review = text->toPlainText();
            dialog->findChild<QPushButton*>("gridEditApply")->click();
        });
        reviewPoll.start(10);
        explorer.findChild<QPushButton*>("objectDataApply")->click();
        QTRY_VERIFY(!review.isEmpty());
        reviewPoll.stop();
        QVERIFY2(review.contains("\"stamp\" = CURRENT_TIMESTAMP"), qPrintable(review));
        QTRY_VERIFY(!explorer.findChild<QPushButton*>("objectDataApply")->isEnabled());
        QVERIFY(run(window, editor,
                    "SELECT name = '' AND stamp IS NOT NULL FROM stamped WHERE id = 1;"));
        auto* results = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(results->model()->rowCount(), 1);
        QCOMPARE(results->model()->index(0, 0).data().toString(), QString("1"));
        QSignalSpy listed(sql->adapter(), &choscordb::EngineAdapter::historyListed);
        QVERIFY(sql->adapter()->listHistory(20, 0, 7001));
        QTRY_VERIFY(!listed.isEmpty() && listed.last().first().toULongLong() == 7001);
        const auto entries =
            qvariant_cast<QList<choscordb::SavedHistoryEntry>>(listed.last().at(1));
        const auto applied = std::find_if(entries.begin(), entries.end(), [](const auto& entry) {
            return entry.sql.startsWith("-- Original rows before the change:\n");
        });
        QVERIFY(applied != entries.end());
        QVERIFY2(applied->sql.contains("-- id = 1, name = text \"before\", stamp = NULL\n\nUPDATE"),
                 qPrintable(applied->sql));
    }
    void pasteAndRowSheetStageValuesAcrossCells() {
        choscordb::MainWindow window;
        window.show();
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        QVERIFY(run(window, editor,
                    "CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT, age INTEGER);"));
        QVERIFY(run(window, editor,
                    "INSERT INTO people VALUES (1, 'a', 1), (2, 'b', 2), (3, 'c', 3);"));
        const auto connection = editor->connectionTarget().value_or(0);
        choscordb::ObjectExplorer explorer(sql->adapter());
        auto& data = *new choscordb::ObjectDataWorkspace(sql);
        explorer.installDataWidget(&data);
        connect(&explorer, &choscordb::ObjectExplorer::dataRequested, &data,
                &choscordb::ObjectDataWorkspace::openObject);
        explorer.restoreObject(connection, R"(["main","people"])", "people", "table");
        explorer.selectPane(5);
        explorer.show();
        explorer.activateRestoredObject();
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = grid->model();
        QTRY_COMPARE(model->rowCount(), 3);
        QTRY_VERIFY(model->flags(model->index(0, 2)) & Qt::ItemIsEditable);
        auto* messages = data.findChild<QPlainTextEdit*>("objectDataMessages");
        auto* paste = grid->findChild<QAction*>("pasteCells");
        QVERIFY(paste);
        const auto select = [&](int top, int left, int bottom, int right) {
            grid->selectionModel()->select(
                QItemSelection(model->index(top, left), model->index(bottom, right)),
                QItemSelectionModel::ClearAndSelect);
            grid->selectionModel()->setCurrentIndex(model->index(top, left),
                                                    QItemSelectionModel::NoUpdate);
            QTRY_VERIFY(paste->isEnabled());
        };
        select(0, 1, 0, 1);
        QGuiApplication::clipboard()->setText("x\t7\ny\t8\n");
        paste->trigger();
        QCOMPARE(model->index(0, 1).data().toString(), QString("x"));
        QCOMPARE(model->index(1, 2).data().toString(), QString("8"));
        QCOMPARE(model->index(2, 1).data().toString(), QString("c"));
        select(0, 1, 2, 1);
        QGuiApplication::clipboard()->setText("z");
        paste->trigger();
        for (int row = 0; row < 3; ++row)
            QCOMPARE(model->index(row, 1).data().toString(), QString("z"));
        select(2, 2, 2, 2);
        QGuiApplication::clipboard()->setText("4\n5");
        paste->trigger();
        QVERIFY2(messages->toPlainText().contains(
                     "The pasted block has 2 rows and 1 columns. It does not fit from row 3, "
                     "column 3."),
                 qPrintable(messages->toPlainText()));
        QGuiApplication::clipboard()->setText("old");
        paste->trigger();
        QVERIFY2(messages->toPlainText().contains("Row 3, column age:"),
                 qPrintable(messages->toPlainText()));
        QCOMPARE(model->index(2, 2).data().toString(), QString("3"));

        select(0, 2, 2, 2);
        grid->findChild<QAction*>("editCell")->trigger();
        auto* sheet = data.window()->findChild<QDialog*>("cellEditSheet");
        QTRY_VERIFY(sheet && sheet->isVisible());
        QCOMPARE(sheet->findChild<QLabel*>("cellEditStatus")->text(),
                 QString("Sets age in 3 selected row(s)."));
        auto* text = sheet->findChild<QPlainTextEdit*>("cellEditText");
        text->selectAll();
        QTest::keyClicks(text, "42");
        sheet->findChild<QPushButton*>("cellEditSave")->click();
        QTRY_VERIFY2(!sheet->isVisible(),
                     qPrintable(sheet->findChild<QLabel*>("cellEditStatus")->text()));
        for (int row = 0; row < 3; ++row)
            QCOMPARE(model->index(row, 2).data().toString(), QString("42"));
        QTimer reviewPoll;
        connect(&reviewPoll, &QTimer::timeout, &data, [&] {
            auto* dialog =
                qobject_cast<QDialog*>(choscordb::design::DialogPresentation::activeDialog());
            if (auto* apply = dialog ? dialog->findChild<QPushButton*>("gridEditApply") : nullptr)
                apply->click();
        });
        reviewPoll.start(10);
        explorer.findChild<QPushButton*>("objectDataApply")->click();
        QTRY_VERIFY(!explorer.findChild<QPushButton*>("objectDataApply")->isEnabled());
        reviewPoll.stop();
        QVERIFY(run(window, editor, "SELECT count(*) FROM people WHERE name = 'z' AND age = 42;"));
        auto* results = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(results->model()->rowCount(), 1);
        QCOMPARE(results->model()->index(0, 0).data().toString(), QString("3"));
    }
    void saveValueWritesTheWholeLargeBinaryToTheFile() {
        choscordb::MainWindow window;
        window.show();
        QTRY_VERIFY(mainWindowReady(window));
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        QVERIFY(
            run(window, editor,
                "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < "
                "59999) SELECT CAST(group_concat(printf('%05d', i), '') AS BLOB) AS b FROM n;"));
        auto* grid = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QTemporaryDir directory;
        const auto path = directory.filePath("value.bin");
        QTimer dialogs;
        connect(&dialogs, &QTimer::timeout, &window, [&path] {
            for (auto* widget : QApplication::topLevelWidgets())
                if (auto* dialog = qobject_cast<QFileDialog*>(widget);
                    dialog && dialog->isVisible()) {
                    dialog->selectFile(path);
                    QMetaObject::invokeMethod(dialog, "accept");
                }
        });
        dialogs.start(10);
        bool offered = false;
        QTimer poll;
        connect(&poll, &QTimer::timeout, grid, [&offered, &poll] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            if (!menu)
                return;
            poll.stop();
            QPointer<QAction> save = menu->findChild<QAction*>("saveCellFile");
            offered = save && save->isEnabled();
            menu->close();
            if (offered)
                save->trigger();
        });
        poll.start(10);
        const auto cell = grid->model()->index(0, 0);
        grid->setCurrentIndex(cell);
        grid->customContextMenuRequested(grid->visualRect(cell).center());
        QTRY_VERIFY(!poll.isActive());
        QVERIFY(offered);
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto saved = QStringLiteral("Saved %1 bytes").arg(QLocale().toString(300000));
        QTRY_VERIFY_WITH_TIMEOUT(messages->toPlainText().contains(saved), 10000);
        dialogs.stop();
        QFile written(path);
        QVERIFY(written.open(QIODevice::ReadOnly));
        QByteArray expected;
        for (int i = 0; i < 60000; ++i)
            expected += QByteArray::number(i).rightJustified(5, '0');
        QCOMPARE(written.readAll(), expected);
    }
};

QTEST_MAIN(GridSetValueTest)
#include "grid_set_value_test.moc"
