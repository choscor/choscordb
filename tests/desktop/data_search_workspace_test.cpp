#include "bridge/engine_adapter.h"
#include "screens/screen_stage.h"
#include "widgets/data_search_dialog/data_search_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QCheckBox>
#include <QComboBox>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>
#include <QtTest>

using choscordb::DataSearchDialog;
using choscordb::test::ScreenStage;

class DataSearchWorkspaceTest final : public QObject {
    Q_OBJECT
  private slots:
    void init();
    void cleanup() { stage_.reset(); }
    void everyTableIsSearchedAndTheResultStaysAfterARowOpens();
    void aTextIsNecessary();
    void anotherScopeStartsWithoutOldResults();
    void closingTheDialogCancelsTheSearch();

  private:
    void open();
    void search(const QString& text);
    [[nodiscard]] QString cell(const QString& table, int row, int column);
    [[nodiscard]] QString status();
    std::unique_ptr<ScreenStage> stage_;
};

void DataSearchWorkspaceTest::init() {
    stage_ = std::make_unique<ScreenStage>("light");
    QCOMPARE(stage_->prepare(), QString());
}
void DataSearchWorkspaceTest::open() {
    QCOMPARE(stage_->trigger("searchData"), QString());
    QCOMPARE(stage_->adoptDialog(), QString());
    QVERIFY(qobject_cast<DataSearchDialog*>(stage_->dialog()));
}
void DataSearchWorkspaceTest::search(const QString& text) {
    auto* field = stage_->find<QLineEdit>("dataSearchText");
    field->setText(text);
    QTest::keyClick(field, Qt::Key_Return);
    QVERIFY(!field->isEnabled());
    QTRY_VERIFY(field->isEnabled());
}
QString DataSearchWorkspaceTest::cell(const QString& table, int row, int column) {
    return stage_->find<QTableView>(table)->model()->index(row, column).data().toString();
}
QString DataSearchWorkspaceTest::status() {
    const auto labels = stage_->find<QWidget>("dataSearchStatus")->findChildren<QLabel*>();
    QStringList texts;
    for (const auto* label : labels)
        if (!label->text().isEmpty())
            texts << label->text();
    return texts.join('\n');
}
void DataSearchWorkspaceTest::everyTableIsSearchedAndTheResultStaysAfterARowOpens() {
    open();
    search("LANA");
    auto* matches = stage_->find<QTableView>("dataSearchMatches");
    QCOMPARE(matches->model()->rowCount(), 2);
    QCOMPARE(cell("dataSearchMatches", 0, 0), QString("main.customers"));
    QCOMPARE(cell("dataSearchMatches", 0, 2), QString("Lana Steiner"));
    QCOMPARE(cell("dataSearchMatches", 0, 3), QString("id = 3"));
    QCOMPARE(status(), QString("Searched all 2 tables · 2 matches · 1 view not included"));
    matches->selectRow(0);
    QCOMPARE(stage_->press("dataSearchOpen"), QString());
    QVERIFY(!stage_->dialog()->isVisible());
    QCOMPARE(stage_->editor()->text(),
             QString("SELECT *\nFROM \"main\".\"customers\"\nWHERE \"id\" = '3'"));
    auto* grid = stage_->window().findChild<QTableView*>("queryResults");
    QVERIFY(grid);
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QCOMPARE(stage_->trigger("searchData"), QString());
    QTRY_VERIFY(stage_->dialog()->isVisible());
    QCOMPARE(matches->model()->rowCount(), 2);
}
void DataSearchWorkspaceTest::aTextIsNecessary() {
    open();
    QCOMPARE(stage_->press("dataSearchStart"), QString());
    QVERIFY(stage_->find<QLineEdit>("dataSearchText")->isEnabled());
    QVERIFY(!stage_->find<QWidget>("dataSearchStatus")->isVisible());
    const auto labels = stage_->surface().findChildren<QLabel*>();
    QVERIFY(std::ranges::any_of(labels, [](const auto* label) {
        return label->isVisible() && label->text() == "Enter the text to find.";
    }));
}
void DataSearchWorkspaceTest::anotherScopeStartsWithoutOldResults() {
    open();
    search("Lana");
    auto* dialog = qobject_cast<DataSearchDialog*>(stage_->dialog());
    dialog->hide();
    dialog->showScopes(
        choscordb::EngineAdapter::dataSearchScopes({{"schema", "main"}, {"table", "orders"}}));
    auto* scope = stage_->find<QComboBox>("dataSearchScope");
    QVERIFY(scope->count() > 1);
    QCOMPARE(stage_->find<QTableView>("dataSearchMatches")->model()->rowCount(), 0);
    QVERIFY(!stage_->find<QWidget>("dataSearchStatus")->isVisible());
    search("paid");
    QCOMPARE(status(), QString("Searched 1 table · 1 match"));
}
void DataSearchWorkspaceTest::closingTheDialogCancelsTheSearch() {
    QCOMPARE(stage_->runSql("CREATE VIEW endless AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL "
                            "SELECT i + 1 FROM n) SELECT i FROM n"),
             QString());
    open();
    auto* field = stage_->find<QLineEdit>("dataSearchText");
    field->setText("not in the view");
    stage_->find<QCheckBox>("dataSearchIncludeViews")->setChecked(true);
    auto* limit = stage_->find<QComboBox>("dataSearchTimeLimit");
    limit->setCurrentIndex(limit->findText("No limit"));
    QCOMPARE(stage_->press("dataSearchStart"), QString());
    QCOMPARE(stage_->find<QPushButton>("dataSearchCancel")->text(), QString("Cancel"));
    QTRY_VERIFY(status().startsWith("Searching main.endless"));
    QTest::keyClick(QApplication::focusWidget(), Qt::Key_Escape);
    QVERIFY(!stage_->dialog()->isVisible());
    QTRY_VERIFY(field->isEnabled());
    QVERIFY(status().startsWith("Cancelled"));
    QVERIFY(stage_->find<QTableView>("dataSearchGaps")->model()->rowCount() > 0);
}

QTEST_MAIN(DataSearchWorkspaceTest)
#include "data_search_workspace_test.moc"
