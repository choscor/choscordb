#include "app/main_window.h"
#include "app/query_workspace.h"
#include "design_system/menu/embedded_popup.h"
#include "models/result_table_model.h"
#include "widgets/row_panel/related_rows_view.h"
#include "widgets/row_panel/row_panel.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QLabel>
#include <QMenu>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>
#include <QtTest>
#include <memory>

using choscordb::ResultTableModel;

class RelatedRowsWorkspaceTest : public QObject {
    Q_OBJECT
    std::unique_ptr<choscordb::MainWindow> window_;
    choscordb::QueryWorkspace* workspace_ = nullptr;
    choscordb::SqlEditor* editor_ = nullptr;
    QTableView* grid_ = nullptr;
    QTableView* tables_ = nullptr;
    QWidget* related_ = nullptr;
    QPushButton* toggle_ = nullptr;

    void run(const QString& sql, int rows) {
        editor_->setText(sql);
        window_->findChild<QAction*>("runStatement")->trigger();
        QTRY_COMPARE(grid_->model()->rowCount(), rows);
        QTRY_VERIFY(window_->findChild<QAction*>("runStatement")->isEnabled());
    }
    QString shown(int row) const { return tables_->model()->index(row, 0).data().toString(); }
    QString name(int row) const {
        return tables_->model()->headerData(row, Qt::Vertical).toString();
    }
    QString status() const {
        auto* label = window_->findChild<QLabel*>("queryResultRowPanelRelatedStatus");
        return label->isVisibleTo(related_) ? label->text() : QString();
    }

  private slots:
    void init() {
        window_ = std::make_unique<choscordb::MainWindow>();
        window_->show();
        window_->findChild<QAction*>("newQuery")->trigger();
        workspace_ = window_->findChild<choscordb::QueryWorkspace*>();
        editor_ = qobject_cast<choscordb::SqlEditor*>(
            window_->findChild<QTabWidget*>("editorTabs")->currentWidget());
        grid_ = window_->findChild<QTableView*>("queryResults");
        tables_ = window_->findChild<QTableView*>("queryResultRowPanelRelatedTables");
        related_ = window_->findChild<QWidget*>("queryResultRowPanelRelated");
        toggle_ = window_->findChild<QPushButton*>("queryResultRowPanelToggle");
        QVERIFY(editor_ && grid_ && tables_ && related_ && toggle_);
        workspace_->connectSqlite(":memory:");
        QTRY_VERIFY(window_->findChild<QAction*>("runStatement")->isEnabled());
        editor_->setText(
            "CREATE TABLE customers(id INTEGER PRIMARY KEY, region TEXT, code TEXT, "
            "parent INTEGER REFERENCES customers(id), UNIQUE(region, code));"
            "CREATE TABLE orders(id INTEGER PRIMARY KEY, customer_id INTEGER REFERENCES "
            "customers(id));"
            "CREATE TABLE visits(area TEXT, code TEXT, FOREIGN KEY(area, code) REFERENCES "
            "customers(region, code));"
            "INSERT INTO customers VALUES(1,'north','a',NULL),(2,NULL,'b',1);"
            "INSERT INTO orders VALUES(10,1),(11,2),(12,1);");
        window_->findChild<QAction*>("runAll")->trigger();
        QTRY_VERIFY(window_->findChild<QAction*>("runStatement")->isEnabled());
    }
    void cleanup() { window_.reset(); }
    void theListFollowsTheCurrentRow() {
        run("SELECT * FROM customers ORDER BY id;", 2);
        QVERIFY(!related_->isVisible());
        toggle_->click();
        QTRY_COMPARE(tables_->model()->rowCount(), 3);
        QCOMPARE(QStringList({name(0), name(1), name(2)}),
                 QStringList({"customers", "orders", "visits"}));
        QTRY_COMPARE(shown(1), QString("customer_id = 1"));
        QCOMPARE(shown(2), QString("area = 'north', code = 'a'"));
        QCOMPARE(status(), QString());
        grid_->setCurrentIndex(grid_->model()->index(1, 0));
        QTRY_COMPARE(shown(1), QString("customer_id = 2"));
        QCOMPARE(shown(2), QString("region is NULL"));
        QVERIFY(!(tables_->model()->flags(tables_->model()->index(2, 0)) & Qt::ItemIsSelectable));
        toggle_->click();
        QTRY_VERIFY(!related_->isVisible());
    }
    void aRelatedTableOpensWithOnlyItsMatchingRows() {
        run("SELECT * FROM customers ORDER BY id;", 2);
        toggle_->click();
        QTRY_COMPARE(shown(1), QString("customer_id = 1"));
        auto* tabs = window_->findChild<QTabWidget*>("editorTabs");
        const int before = tabs->count();
        emit tables_->activated(tables_->model()->index(1, 0));
        QCOMPARE(tabs->count(), before + 1);
        auto* opened = tabs->currentWidget()->findChild<QTableView*>("objectDataResults");
        QVERIFY(opened);
        QTRY_COMPARE(opened->model()->rowCount(), 2);
        QCOMPARE(opened->model()->index(0, 1).data().toString(), QString("1"));
        QCOMPARE(opened->model()->index(1, 1).data().toString(), QString("1"));
    }
    void anEditThatIsNotAppliedDoesNotChangeTheKey() {
        run("SELECT * FROM customers ORDER BY id;", 2);
        auto* model = qobject_cast<ResultTableModel*>(grid_->model());
        QTRY_VERIFY(model->flags(model->index(0, 1)) & Qt::ItemIsEditable);
        toggle_->click();
        QTRY_COMPARE(shown(2), QString("area = 'north', code = 'a'"));
        QVERIFY(model->setData(model->index(0, 1), QString("south")));
        grid_->setCurrentIndex(grid_->model()->index(1, 1));
        QTRY_COMPARE(shown(1), QString("customer_id = 2"));
        grid_->setCurrentIndex(grid_->model()->index(0, 1));
        QTRY_COMPARE(shown(1), QString("customer_id = 1"));
        QCOMPARE(shown(2), QString("area = 'north', code = 'a'"));
    }
    void aTableWithoutIncomingKeysSaysSo() {
        run("SELECT * FROM orders ORDER BY id;", 3);
        toggle_->click();
        QTRY_COMPARE(status(), QString("No table points to this row."));
        QCOMPARE(tables_->model()->rowCount(), 0);
        QVERIFY(!tables_->isVisible());
    }
    void aResultWithoutASourceTableHasNoList() {
        run("SELECT 1 AS value UNION ALL SELECT 2;", 2);
        toggle_->click();
        QTRY_VERIFY(toggle_->isChecked());
        QTest::qWait(50);
        QVERIFY(!related_->isVisible());
    }
    void aMissingKeyColumnGivesTheReason() {
        run("SELECT region, code FROM customers ORDER BY id;", 2);
        toggle_->click();
        QTRY_COMPARE(shown(1), QString("id is not in the result"));
        QCOMPARE(shown(2), QString("area = 'north', code = 'a'"));
    }
    void theCellMenuOpensTheListAndGivesItTheFocus() {
        run("SELECT * FROM customers ORDER BY id;", 2);
        grid_->setCurrentIndex(grid_->model()->index(1, 0));
        window_->activateWindow();
        QVERIFY(QTest::qWaitForWindowActive(window_.get()));
        QTimer::singleShot(0, grid_, [] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            QVERIFY(menu);
            auto* related = menu->findChild<QAction*>("relatedRows");
            QVERIFY(related && related->isEnabled());
            menu->close();
            related->trigger();
        });
        grid_->customContextMenuRequested(grid_->visualRect(grid_->model()->index(1, 0)).center());
        QTRY_COMPARE(shown(1), QString("customer_id = 2"));
        QTRY_VERIFY(tables_->hasFocus());
    }
};
QTEST_MAIN(RelatedRowsWorkspaceTest)
#include "related_rows_workspace_test.moc"
