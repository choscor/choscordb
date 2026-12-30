#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/query_workspace.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/table/table_style.h"
#include "models/result_table_model.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/row_panel/row_panel.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QRandomGenerator>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>
#include <QtTest>
#include <functional>
#include <memory>

using choscordb::ResultTableModel;
using choscordb::RowPanel;

namespace {
struct Pane {
    QTableView* grid;
    RowPanel* panel;
    QTableView* fields;
    QPushButton* toggle;
    ResultTableModel* model;
};
Pane paneOf(QWidget& window, const QString& grid, const QString& panel) {
    auto* view = window.findChild<QTableView*>(grid);
    auto* side = window.findChild<RowPanel*>(panel);
    return {view, side, side->fields(), window.findChild<QPushButton*>(panel + "Toggle"),
            qobject_cast<ResultTableModel*>(view->model())};
}
bool loadPage(const Pane& pane, int first = 1) {
    choscordb::ResultColumn id{}, name{}, city{};
    id.name = "id";
    name.name = "name";
    city.name = "city";
    std::vector<ResultTableModel::Row> rows;
    for (int row = first; row < first + 4; ++row)
        rows.push_back({qint64(row), QString("name %1").arg(row), QString("city %1").arg(row)});
    if (!pane.model->setPage({id, name, city}, std::move(rows), quint64(first - 1)))
        return false;
    pane.model->setKeyColumns({true, false, false});
    pane.model->setEditableColumns({false, true, true}, true, true, {true, true, true});
    return true;
}
QString mismatch(const Pane& pane) {
    if (pane.toggle->isChecked() != pane.panel->isOpen())
        return "toggle";
    if (!pane.panel->isOpen())
        return {};
    const auto current = pane.grid->currentIndex();
    if (!current.isValid())
        return pane.fields->model()->rowCount() ? "rows without a current row" : QString();
    for (int field = 0; field < pane.fields->model()->rowCount(); ++field) {
        const auto shown = pane.fields->model()->index(field, 0);
        const auto source = pane.panel->sourceIndex(shown);
        if (source.row() != current.row())
            return QString("row %1 is not %2").arg(source.row()).arg(current.row());
        for (const int role : {int(Qt::DisplayRole), int(Qt::EditRole),
                               choscordb::design::CellChangeRole, choscordb::design::CellNullRole})
            if (shown.data(role) != source.data(role))
                return QString("field %1 role %2").arg(field).arg(role);
    }
    const auto field = pane.panel->sourceIndex(pane.fields->currentIndex());
    if (field.isValid() && field != current)
        return "current field";
    return {};
}
void focus(QWidget* widget) {
    widget->window()->show();
    widget->window()->activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(widget->window()));
    widget->setFocus();
    QTRY_VERIFY(widget->hasFocus());
}
QLineEdit* openEditor(const Pane& pane, int field) {
    const auto index = pane.fields->model()->index(field, 0);
    pane.fields->setCurrentIndex(index);
    pane.fields->edit(index);
    auto* editor = qobject_cast<QLineEdit*>(pane.fields->indexWidget(index));
    if (editor)
        editor->setFocus();
    return editor;
}
}

class RowPanelWorkspaceTest : public QObject {
    Q_OBJECT
    std::unique_ptr<choscordb::MainWindow> window_;
    std::unique_ptr<choscordb::ObjectDataWorkspace> data_;
    void eachPane(const std::function<void(const Pane&)>& check) {
        check(paneOf(*window_, "queryResults", "queryResultRowPanel"));
        if (!QTest::currentTestFailed())
            check(paneOf(*data_, "objectDataResults", "objectDataRowPanel"));
    }

  private slots:
    void init() {
        window_ = std::make_unique<choscordb::MainWindow>();
        window_->findChild<QAction*>("newQuery")->trigger();
        data_ = std::make_unique<choscordb::ObjectDataWorkspace>(
            window_->findChild<choscordb::QueryWorkspace*>());
        data_->resize(900, 500);
    }
    void cleanup() {
        data_.reset();
        window_.reset();
    }
    void spaceOpensThePanelOfTheCurrentRowAndClosesIt() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            QVERIFY(!pane.panel->isVisible());
            QTest::keyClick(pane.grid, Qt::Key_Space);
            QVERIFY(pane.panel->isVisible());
            QCOMPARE(pane.grid->currentIndex(), pane.model->index(0, 0));
            QVERIFY(pane.grid->hasFocus());
            pane.grid->setCurrentIndex(pane.model->index(2, 1));
            QCOMPARE(pane.fields->model()->index(1, 0).data().toString(), QString("name 3"));
            QCOMPARE(pane.fields->currentIndex().row(), 1);
            QCOMPARE(pane.panel->findChild<QLabel*>(pane.panel->objectName() + "Title")->text(),
                     QString("Row 3"));
            QCOMPARE(pane.fields->model()
                         ->headerData(0, Qt::Vertical, ResultTableModel::HeaderNameRole)
                         .toString(),
                     QString("id"));
            QCOMPARE(mismatch(pane), QString());
            focus(pane.fields);
            QTest::keyClick(pane.fields, Qt::Key_Space);
            QVERIFY(!pane.panel->isVisible());
            QTRY_VERIFY(pane.grid->hasFocus());
        });
    }
    void anEditInThePanelIsAGridEditWithOneUndoStep() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            pane.grid->setCurrentIndex(pane.model->index(1, 0));
            pane.toggle->click();
            QVERIFY(!(pane.fields->model()->index(0, 0).flags() & Qt::ItemIsEditable));
            auto* editor = openEditor(pane, 2);
            QVERIFY(editor);
            editor->setText("moved");
            QTest::keyClick(editor, Qt::Key_Return);
            QTRY_COMPARE(pane.model->index(1, 2).data().toString(), QString("moved"));
            QCOMPARE(pane.model->pendingChanges().edited, quint64(1));
            QCOMPARE(mismatch(pane), QString());
            focus(pane.fields);
            QTest::keyClick(pane.fields, Qt::Key_Z, Qt::ControlModifier);
            QCOMPARE(pane.model->index(1, 2).data().toString(), QString("city 2"));
            QVERIFY(!pane.model->hasPendingEdits());
            QCOMPARE(mismatch(pane), QString());
        });
    }
    void aDraftStaysOnItsRowWhenAnotherRowIsChosenOrThePanelCloses() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            pane.grid->setCurrentIndex(pane.model->index(0, 0));
            pane.toggle->click();
            auto* editor = openEditor(pane, 1);
            QVERIFY(editor);
            editor->setText("first");
            pane.grid->setCurrentIndex(pane.model->index(3, 1));
            QCOMPARE(pane.model->index(0, 1).data().toString(), QString("first"));
            QCOMPARE(pane.model->index(3, 1).data().toString(), QString("name 4"));
            QCOMPARE(mismatch(pane), QString());
            editor = openEditor(pane, 1);
            QVERIFY(editor);
            editor->setText("fourth");
            pane.panel->hideRow();
            QCOMPARE(pane.model->index(3, 1).data().toString(), QString("fourth"));
            QCOMPARE(pane.model->pendingChanges().edited, quint64(2));
        });
    }
    void aNewPageNeverReceivesADraftAndKeepsTheRowWithTheSameKey() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            pane.grid->setCurrentIndex(pane.model->index(2, 1));
            pane.toggle->click();
            auto* editor = openEditor(pane, 1);
            QVERIFY(editor);
            editor->setText("lost");
            QVERIFY(loadPage(pane, 2));
            QVERIFY(!pane.model->hasPendingEdits());
            QCOMPARE(pane.grid->currentIndex(), pane.model->index(1, 1));
            QCOMPARE(pane.fields->model()->index(1, 0).data().toString(), QString("name 3"));
            QCOMPARE(mismatch(pane), QString());
            QVERIFY(loadPage(pane, 20));
            QVERIFY(!pane.grid->currentIndex().isValid());
            QCOMPARE(pane.fields->model()->rowCount(), 0);
            QVERIFY(pane.panel->findChild<QLabel*>(pane.panel->objectName() + "Placeholder")
                        ->isVisible());
        });
    }
    void aPanelCommandChangesOnlyTheShownRow() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            pane.grid->setCurrentIndex(pane.model->index(1, 1));
            pane.toggle->click();
            pane.grid->selectAll();
            focus(pane.fields);
            QTest::keyClick(pane.fields, Qt::Key_Delete);
            for (int row = 0; row < 4; ++row)
                for (int column = 0; column < 3; ++column)
                    QCOMPARE(pane.model->index(row, column)
                                 .data(choscordb::design::CellNullRole)
                                 .toBool(),
                             row == 1 && column == 1);
        });
    }
    void theFieldFilterHidesFieldsAndSaysWhenNoneMatch() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            pane.grid->setCurrentIndex(pane.model->index(1, 2));
            pane.toggle->click();
            auto* filter = pane.panel->findChild<choscordb::FilterField*>();
            filter->setText("CIT");
            QTRY_COMPARE(pane.fields->model()->rowCount(), 1);
            QCOMPARE(pane.fields->model()->index(0, 0).data().toString(), QString("city 2"));
            QCOMPARE(mismatch(pane), QString());
            filter->setText("zzz");
            auto* placeholder =
                pane.panel->findChild<QLabel*>(pane.panel->objectName() + "Placeholder");
            QTRY_VERIFY(placeholder->isVisible());
            QCOMPARE(placeholder->text(), QString("No fields match the filter."));
            filter->clear();
            QTRY_COMPARE(pane.fields->model()->rowCount(), 3);
            QCOMPARE(pane.panel->sourceIndex(pane.fields->currentIndex()),
                     pane.grid->currentIndex());
        });
    }
    void theRowsMenuShowsThePanelState() {
        const auto pane = paneOf(*window_, "queryResults", "queryResultRowPanel");
        QVERIFY(loadPage(pane));
        focus(pane.grid);
        auto* menu = window_->findChild<QMenu*>("rowsMenu");
        const auto action = [menu] {
            emit menu->aboutToShow();
            for (auto* entry : menu->actions())
                if (entry->objectName() == "rows_grid_row_panel")
                    return entry;
            return static_cast<QAction*>(nullptr);
        };
        QVERIFY(action());
        QVERIFY(!action()->isChecked());
        action()->trigger();
        QVERIFY(pane.panel->isVisible());
        QVERIFY(action()->isChecked());
    }
    void thePanelAndTheGridAgreeAfterEachStepOfARandomWalk() {
        eachPane([](const Pane& pane) {
            QVERIFY(loadPage(pane));
            focus(pane.grid);
            QRandomGenerator random(7);
            QStringList trail;
            for (int turn = 0; turn < 600; ++turn) {
                const int rows = pane.model->rowCount();
                const int row = random.bounded(qMax(1, rows)), column = random.bounded(3);
                const auto pick = random.bounded(12);
                trail.append(QString::number(pick));
                switch (pick) {
                case 0:
                    pane.toggle->click();
                    break;
                case 1:
                case 2:
                    pane.grid->setCurrentIndex(pane.model->index(row, column));
                    break;
                case 3:
                case 4:
                case 5:
                    if (pane.panel->isOpen() && pane.fields->model()->rowCount())
                        if (auto* editor = openEditor(pane, 1 + random.bounded(2))) {
                            editor->setText(QString("draft %1").arg(turn));
                            if (random.bounded(2))
                                QTest::keyClick(editor, Qt::Key_Return);
                        }
                    break;
                case 6:
                    pane.model->undoEdit();
                    break;
                case 7:
                    pane.model->redoEdit();
                    break;
                case 8:
                    pane.model->addRow();
                    break;
                case 9:
                    pane.model->markRowsDeleted({row}, random.bounded(2));
                    break;
                case 10:
                    pane.model->discardEdits();
                    break;
                default:
                    QVERIFY(loadPage(pane, 1 + random.bounded(3)));
                    break;
                }
                const auto problem = mismatch(pane);
                QVERIFY2(problem.isEmpty(), qPrintable(problem + " after " + trail.join(' ')));
            }
        });
    }
    void anAppliedPanelEditIsReviewedStoredAndKeepsItsRow() {
        data_.reset();
        window_ = std::make_unique<choscordb::MainWindow>();
        window_->show();
        auto* sql = window_->findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        auto* run = window_->findChild<QAction*>("runStatement");
        QTRY_VERIFY(window_->findChild<QAction*>("newQuery")->isEnabled());
        window_->findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window_->findChild<QTabWidget*>("editorTabs")->currentWidget());
        const auto pane = paneOf(*window_, "queryResults", "queryResultRowPanel");
        auto* messages = window_->findChild<QPlainTextEdit*>("queryMessages");
        for (const char* statement :
             {"CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT);",
              "INSERT INTO people VALUES (1, 'one'), (2, 'two'), (3, 'three');"}) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        }
        QTRY_VERIFY(run->isEnabled());
        editor->setText("SELECT id, name FROM people ORDER BY id DESC;");
        run->trigger();
        QTRY_COMPARE(pane.model->rowCount(), 3);
        QTRY_VERIFY(pane.model->index(0, 1).flags() & Qt::ItemIsEditable);
        pane.grid->setCurrentIndex(pane.model->index(1, 1));
        QTRY_VERIFY(pane.toggle->isEnabled());
        pane.toggle->click();
        focus(pane.fields);
        auto* draft = openEditor(pane, 1);
        QVERIFY(draft);
        draft->setText("second");
        QString review;
        QTimer poll;
        connect(&poll, &QTimer::timeout, this, [&] {
            auto* dialog =
                qobject_cast<QDialog*>(choscordb::design::DialogPresentation::activeDialog());
            auto* text = dialog ? dialog->findChild<QPlainTextEdit*>("gridEditReview") : nullptr;
            if (!text || !review.isEmpty())
                return;
            review = text->toPlainText();
            dialog->findChild<QPushButton*>("gridEditApply")->click();
        });
        poll.start(10);
        QTest::keyClick(draft, Qt::Key_S, Qt::ControlModifier | Qt::ShiftModifier);
        QTRY_VERIFY(review.contains("UPDATE"));
        poll.stop();
        QTRY_VERIFY(!pane.model->hasPendingEdits());
        QTRY_COMPARE(pane.model->rowCount(), 3);
        QTRY_COMPARE(pane.fields->model()->rowCount(), 2);
        QVERIFY(pane.fields->hasFocus());
        QCOMPARE(pane.fields->model()->index(0, 0).data().toString(), QString("2"));
        QCOMPARE(pane.fields->model()->index(1, 0).data().toString(), QString("second"));
        QCOMPARE(mismatch(pane), QString());
        QTRY_VERIFY(run->isEnabled());
    }
};
QTEST_MAIN(RowPanelWorkspaceTest)
#include "row_panel_workspace_test.moc"
