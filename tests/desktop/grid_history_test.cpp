#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/query_workspace.h"
#include "design_system/table/table_style.h"
#include "models/result_table_model.h"
#include "toast_checks.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemModelTester>
#include <QAction>
#include <QApplication>
#include <QClipboard>
#include <QDialog>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QRandomGenerator>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>
#include <QtTest>
using namespace choscordb;

class GridHistoryTest : public QObject {
    Q_OBJECT
    static bool load(ResultTableModel& model) {
        ResultColumn id{}, name{};
        id.name = "id";
        name.name = "name";
        if (!model.setPage({id, name}, {{qint64(1), QString("a")}, {qint64(2), QString("b")}}, 0))
            return false;
        model.setEditableColumns({false, true}, true, true, {false, true});
        return true;
    }
    static QStringList snapshot(const ResultTableModel& model) {
        QStringList rows;
        for (int row = 0; row < model.rowCount(); ++row) {
            QStringList cells;
            for (int column = 0; column < model.columnCount(); ++column) {
                const auto cell = model.index(row, column);
                cells << cell.data().toString() + ":" +
                             cell.data(design::CellChangeRole).toString();
            }
            rows << cells.join("|");
        }
        return rows;
    }
    static QStringList content(const ResultTableModel& model) {
        return snapshot(model) << QString::number(model.hasPendingEdits())
                               << QString::number(model.hasInsertedRows())
                               << QString::number(model.hasDeletedRows());
    }
    static void stageRandomly(ResultTableModel& model, int action, QRandomGenerator& random) {
        const int row = random.bounded(model.rowCount());
        const int other = random.bounded(model.rowCount());
        const auto value = QString(QChar(u'a' + random.bounded(4)));
        switch (action) {
        case 5:
            model.setNull(model.index(row, 1));
            break;
        case 6:
            model.addRow();
            break;
        case 7:
            model.duplicateRow(row);
            break;
        case 8:
            model.markRowsDeleted({row, other}, true);
            break;
        case 9:
            model.markRowsDeleted({row, other}, false);
            break;
        case 10:
            model.stageCells({{row, 1, value}, {other, 1, QString("pasted")}},
                             GridHistoryAction::Paste);
            break;
        case 11:
            if (random.bounded(3) == 0)
                model.discardEdits();
            break;
        default:
            model.setData(model.index(row, 1), value);
        }
    }
    static void focus(QTableView* grid) {
        grid->window()->show();
        grid->window()->activateWindow();
        QVERIFY(QTest::qWaitForWindowActive(grid->window()));
        grid->setFocus();
        QTRY_VERIFY(grid->hasFocus());
    }
    static void checkGrid(QTableView* grid, QPushButton* undo, QPushButton* redo) {
        auto* model = qobject_cast<ResultTableModel*>(grid->model());
        QVERIFY(model && undo && redo && load(*model));
        focus(grid);
        QVERIFY(!undo->isEnabled() && !redo->isEnabled());
        const auto cell = model->index(0, 1);
        QVERIFY(model->setData(cell, QString("changed")));
        QTRY_VERIFY(undo->isEnabled() && !redo->isEnabled());
        QVERIFY2(undo->toolTip().startsWith("Undo cell edit"), qPrintable(undo->toolTip()));
        grid->setCurrentIndex(model->index(1, 0));
        QTest::keyClick(grid, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(cell.data().toString(), QString("a"));
        QCOMPARE(grid->currentIndex(), cell);
        QVERIFY(!model->hasPendingEdits());
        QTRY_VERIFY(!undo->isEnabled() && redo->isEnabled());
        QTest::keyClick(grid, Qt::Key_Z, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(cell.data().toString(), QString("changed"));
        QTRY_VERIFY(undo->isEnabled() && !redo->isEnabled());
        undo->click();
        QCOMPARE(cell.data().toString(), QString("a"));
        QTRY_VERIFY(redo->isEnabled());
        redo->click();
        QCOMPARE(cell.data().toString(), QString("changed"));
        QVERIFY(load(*model));
        QTRY_VERIFY(!undo->isEnabled() && !redo->isEnabled());
    }

  private slots:
    void everyStagedActionCanBeUndoneAndRedone() {
        ResultTableModel model;
        QAbstractItemModelTester tester(&model,
                                        QAbstractItemModelTester::FailureReportingMode::QtTest);
        QVERIFY(load(model));
        const auto apply = [&model](int step) {
            switch (step) {
            case 0:
                return model.setData(model.index(0, 1), QString("first"));
            case 1:
                return model.setData(model.index(0, 1), QString("second"));
            case 2:
                return model.setNull(model.index(1, 1));
            case 3:
                return model.addRow();
            case 4:
                return model.setData(model.index(2, 1), QString("new row"));
            case 5:
                return model.duplicateRow(0);
            case 6:
                model.markRowsDeleted({1}, true);
                return true;
            case 7:
                model.markRowsDeleted({1}, false);
                return true;
            case 8:
                return model
                    .stageCells({{0, 1, QString("p1")}, {1, 1, QString("p2")}},
                                GridHistoryAction::Paste)
                    .isEmpty();
            case 9:
                model.markRowsDeleted({0, 2}, true);
                return true;
            default:
                model.discardEdits();
                return true;
            }
        };
        const QStringList labels = {"cell edit", "cell edit",     "set NULL",    "add row",
                                    "cell edit", "duplicate row", "delete rows", "restore rows",
                                    "paste",     "delete rows",   "discard"};
        QList<QStringList> states{snapshot(model)};
        QList<bool> pending{model.hasPendingEdits()};
        for (int step = 0; step < labels.size(); ++step) {
            QVERIFY2(apply(step), qPrintable(labels.at(step)));
            states << snapshot(model);
            pending << model.hasPendingEdits();
            QCOMPARE(model.undoLabel().toLower(), "undo " + labels.at(step).toLower());
            QVERIFY(model.redoLabel().isEmpty());
        }
        QVERIFY(!pending.last());
        for (int round = 0; round < 2; ++round) {
            for (int step = int(labels.size()); step > 0; --step) {
                QCOMPARE(snapshot(model), states.at(step));
                model.undoEdit();
                QCOMPARE(snapshot(model), states.at(step - 1));
                QCOMPARE(model.hasPendingEdits(), pending.at(step - 1));
            }
            QVERIFY(model.undoLabel().isEmpty());
            for (int step = 0; step < labels.size(); ++step) {
                model.redoEdit();
                QCOMPARE(snapshot(model), states.at(step + 1));
                QCOMPARE(model.hasPendingEdits(), pending.at(step + 1));
            }
            QVERIFY(model.redoLabel().isEmpty());
        }
    }
    void randomEditSequencesUndoAndRedoToTheSameContent_data() {
        QTest::addColumn<int>("seed");
        for (int seed = 1; seed <= 40; ++seed)
            QTest::addRow("seed %d", seed) << seed;
    }
    void randomEditSequencesUndoAndRedoToTheSameContent() {
        QFETCH(const int, seed);
        QRandomGenerator random{quint32(seed)};
        ResultTableModel model;
        QVERIFY(load(model));
        QList<QStringList> before, after;
        const auto replay = [&model](QList<QStringList>& from, QList<QStringList>& to, bool undo) {
            const auto current = content(model);
            undo ? model.undoEdit() : model.redoEdit();
            const auto replayed = content(model);
            if (replayed == current)
                return true;
            to << current;
            return !from.isEmpty() && from.takeLast() == replayed;
        };
        for (int step = 0; step < 150; ++step) {
            const auto action = random.bounded(14);
            if (action < 5) {
                const bool undo = action < 3;
                QVERIFY2(replay(undo ? before : after, undo ? after : before, undo),
                         qPrintable(QString::number(step)));
                continue;
            }
            const auto current = content(model);
            stageRandomly(model, action, random);
            if (content(model) != current) {
                before << current;
                after.clear();
                QVERIFY(model.redoLabel().isEmpty() && !model.undoLabel().isEmpty());
            }
        }
        while (!model.undoLabel().isEmpty())
            QVERIFY(replay(before, after, true));
        QVERIFY(before.isEmpty() && !model.hasPendingEdits());
        while (!model.redoLabel().isEmpty())
            QVERIFY(replay(after, before, false));
        QVERIFY(after.isEmpty());
    }
    void newEditAfterUndoRemovesRedo() {
        ResultTableModel model;
        QVERIFY(load(model));
        QVERIFY(model.setData(model.index(0, 1), QString("first")));
        model.undoEdit();
        QVERIFY(!model.redoLabel().isEmpty());
        QVERIFY(model.setData(model.index(1, 1), QString("other")));
        QVERIFY(model.redoLabel().isEmpty());
        model.redoEdit();
        QCOMPARE(model.index(0, 1).data().toString(), QString("a"));
    }
    void appliedEditsAndNewPagesEndTheHistory() {
        ResultTableModel model;
        QVERIFY(load(model));
        QVERIFY(model.setData(model.index(0, 1), QString("first")));
        model.clearAppliedEdits();
        QVERIFY(!model.hasPendingEdits());
        QVERIFY(model.undoLabel().isEmpty() && model.redoLabel().isEmpty());
        QVERIFY(model.setData(model.index(0, 1), QString("first")));
        QVERIFY(load(model));
        QVERIFY(model.undoLabel().isEmpty());
        QVERIFY(!model.undoEdit().isValid());
        QCOMPARE(model.index(0, 1).data().toString(), QString("a"));
    }
    void rejectedStepLeavesDataAndHistoryUnchanged() {
        ResultTableModel model;
        QVERIFY(load(model));
        const auto before = snapshot(model);
        QVERIFY(!model.stageCells({{0, 1, QString("ok")}, {0, 0, QString("read only")}}).isEmpty());
        QCOMPARE(snapshot(model), before);
        QVERIFY(model.undoLabel().isEmpty());
        QVERIFY(!model.hasPendingEdits());
    }
    void bothGridsUndoAndRedoWithButtonsAndKeys() {
        MainWindow window;
        window.show();
        window.findChild<QAction*>("newQuery")->trigger();
        checkGrid(window.findChild<QTableView*>("queryResults"),
                  window.findChild<QPushButton*>("queryResultUndoEdit"),
                  window.findChild<QPushButton*>("queryResultRedoEdit"));
        ObjectDataWorkspace data(window.findChild<QueryWorkspace*>());
        data.resize(900, 500);
        checkGrid(data.findChild<QTableView*>("objectDataResults"),
                  data.findChild<QPushButton*>("objectDataUndoEdit"),
                  data.findChild<QPushButton*>("objectDataRedoEdit"));
    }
    void deletedRowHasOneContinuousLine() {
        MainWindow window;
        window.resize(1200, 800);
        window.show();
        window.findChild<QAction*>("newQuery")->trigger();
        auto* grid = window.findChild<QTableView*>("queryResults");
        auto* model = qobject_cast<ResultTableModel*>(grid->model());
        QVERIFY(model && load(*model));
        focus(grid);
        const auto line = design::resolvedThemeForWidget(*grid).colors.textDanger;
        const auto lineLength = [&](int row) {
            const auto first = grid->visualRect(model->index(row, 0));
            const auto image = grid->viewport()->grab().toImage();
            int length = 0;
            for (int x = first.left(); x < image.width(); ++x)
                length += image.pixelColor(x, first.center().y()) == line;
            return length;
        };
        int rowWidth = 0;
        for (int column = 0; column < model->columnCount(); ++column)
            rowWidth += grid->columnWidth(column);
        model->markRowsDeleted({0}, true);
        QCOMPARE(lineLength(0), rowWidth);
        QCOMPARE(lineLength(1), 0);
        QVERIFY(!model->index(0, 1).data(Qt::FontRole).value<QFont>().strikeOut());
        model->undoEdit();
        QCOMPARE(lineLength(0), 0);
    }
    void selectedAndHoveredCellsKeepTheChangeColor() {
        MainWindow window;
        window.resize(1200, 800);
        window.show();
        window.findChild<QAction*>("newQuery")->trigger();
        auto* grid = window.findChild<QTableView*>("queryResults");
        auto* model = qobject_cast<ResultTableModel*>(grid->model());
        QVERIFY(model && load(*model));
        focus(grid);
        const auto colors = design::resolvedThemeForWidget(*grid).colors;
        const auto fill = [&](int column) {
            const auto cell = grid->visualRect(model->index(0, column));
            return grid->viewport()->grab().toImage().pixelColor(cell.left() + 2, cell.top() + 2);
        };
        model->markRowsDeleted({0}, true);
        grid->clearSelection();
        const auto plain = fill(1);
        QVERIFY(plain.red() > plain.green());
        grid->setCurrentIndex(model->index(0, 1));
        QVERIFY(grid->selectionModel()->isSelected(model->index(0, 1)));
        const auto selected = fill(1);
        QCOMPARE(selected, design::composite(design::withOpacity(colors.textDanger, 0.12), plain));
        QVERIFY(selected != plain);
        QCOMPARE(fill(0), plain);
        model->undoEdit();
        QVERIFY(model->setData(model->index(0, 1), QString("changed")));
        grid->clearSelection();
        QCOMPARE(fill(1), design::composite(colors.warningTint, colors.base));
        const auto edge = grid->visualRect(model->index(0, 1)).topLeft() + QPoint(0, 2);
        QCOMPARE(grid->viewport()->grab().toImage().pixelColor(edge), fill(1));
    }
    void editMenuUndoFollowsTheFocus() {
        MainWindow window;
        window.show();
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor =
            qobject_cast<SqlEditor*>(window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* grid = window.findChild<QTableView*>("queryResults");
        auto* undo = window.findChild<QAction*>("command_undo");
        auto* redo = window.findChild<QAction*>("command_redo");
        QVERIFY(editor && grid && undo && redo);
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        QTest::keyClicks(editor, "x");
        QCOMPARE(editor->text(), QString("x"));
        auto* model = qobject_cast<ResultTableModel*>(grid->model());
        QVERIFY(load(*model));
        QVERIFY(model->setData(model->index(0, 1), QString("changed")));
        focus(grid);
        undo->trigger();
        QCOMPARE(model->index(0, 1).data().toString(), QString("a"));
        QCOMPARE(editor->text(), QString("x"));
        redo->trigger();
        QCOMPARE(model->index(0, 1).data().toString(), QString("changed"));
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        undo->trigger();
        QCOMPARE(editor->text(), QString());
        QCOMPARE(model->index(0, 1).data().toString(), QString("changed"));
    }
};
QTEST_MAIN(GridHistoryTest)
#include "grid_history_test.moc"
