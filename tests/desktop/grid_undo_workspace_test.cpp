#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "grid_review_checks.h"
#include "models/result_table_model.h"
#include "toast_checks.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>
#include <QtTest>
class GridUndoWorkspaceTest : public QObject {
    Q_OBJECT
  private slots:
    void anUndoOfAppliedChangesWaitsForStagedChangesAndTransactions() {
        choscordb::MainWindow window;
        window.show();
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        createKeyedRows(window, editor);
        choscordb::ObjectExplorer explorer(sql->adapter());
        auto& data = *new choscordb::ObjectDataWorkspace(sql);
        openKeyedRows(explorer, data, *editor);
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = grid->model();
        const auto shows = [model](const QString& value) {
            return model->rowCount() == 1 && model->index(0, 1).data().toString() == value;
        };
        auto* undo = grid->findChild<QAction*>("objectDataUndoEdit");
        auto* apply = grid->findChild<QAction*>("objectDataApply");
        QVERIFY(!undo->isEnabled());
        QVERIFY(model->setData(model->index(0, 1), QString("after")));
        acceptReview("gridEdit", [apply] { apply->trigger(); });
        QTRY_VERIFY(!data.results()->hasPendingEdits() && shows("after"));
        QTRY_VERIFY(undo->isEnabled());
        auto* toastUndo = explorer.window()->findChild<QPushButton*>("toastAction");
        QVERIFY(toastUndo);
        QCOMPARE(toastUndo->text(), QString("Undo"));

        QCOMPARE(answerDialog([undo] { undo->trigger(); }), QString("gridUndoReview"));
        QVERIFY(shows("after"));
        QCOMPARE(undo->text(), QString("Undo applied changes…"));
        QVERIFY(undo->isEnabled());

        QTRY_VERIFY(model->flags(model->index(0, 1)) & Qt::ItemIsEditable);
        QVERIFY(model->setData(model->index(0, 1), QString("staged")));
        QVERIFY(undo->text() != QString("Undo applied changes…"));
        toastUndo->click();
        QCOMPARE(toastMessage(&data),
                 QString("Warning. Apply or discard the staged changes, then undo."));
        undo->trigger();
        QVERIFY(!data.results()->hasPendingEdits());
        QCOMPARE(undo->text(), QString("Undo applied changes…"));

        runStatement(window, editor, "BEGIN;");
        QCOMPARE(answerDialog([undo] { undo->trigger(); }), QString());
        QCOMPARE(
            toastMessage(&data),
            QString(
                "Warning. Commit or roll back the open transaction before applying grid changes."));
        runStatement(window, editor, "COMMIT;");
        QTRY_VERIFY(undo->isEnabled());
        acceptReview("gridUndo", [undo] { undo->trigger(); });
        QTRY_VERIFY(shows("before"));
        QCOMPARE(toastMessage(&data), QString("Changes undone. Undid 1 change (1 row affected)."));
        QTRY_VERIFY(undo->isEnabled());
        acceptReview("gridUndo", [undo] { undo->trigger(); });
        QTRY_VERIFY(shows("after"));
        QCOMPARE(toastMessage(&data),
                 QString("Changes applied. Applied 1 change (1 row affected)."));
    }
    void anAddedRowWithValuesFromTheDatabaseSaysWhyUndoIsMissing() {
        choscordb::MainWindow window;
        window.show();
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        createKeyedRows(window, editor);
        choscordb::ObjectExplorer explorer(sql->adapter());
        auto& data = *new choscordb::ObjectDataWorkspace(sql);
        openKeyedRows(explorer, data, *editor);
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = grid->model();
        auto* undo = grid->findChild<QAction*>("objectDataUndoEdit");
        auto* apply = grid->findChild<QAction*>("objectDataApply");
        auto* table = qobject_cast<choscordb::ResultTableModel*>(model);
        QVERIFY(table && table->addRow());
        QVERIFY(model->setData(model->index(1, 1), QString("added")));
        acceptReview("gridEdit", [apply] { apply->trigger(); });
        QTRY_VERIFY(!data.results()->hasPendingEdits() && model->rowCount() == 2);
        QCOMPARE(toastMessage(&data),
                 QString("Changes applied. Applied 1 change (1 row affected). Undo is not "
                         "available. The database filled in values of the new row. To remove "
                         "the row, delete it and apply."));
        QVERIFY(!undo->isEnabled());
    }
};
QTEST_MAIN(GridUndoWorkspaceTest)
#include "grid_undo_workspace_test.moc"
