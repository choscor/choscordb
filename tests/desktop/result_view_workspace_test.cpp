#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/result_filter_bar.h"
#include "bridge/engine_adapter.h"
#include "confirmation_checks.h"
#include "design_system/button/button.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/fonts/fonts.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/table/table_style.h"
#include "design_system/theme.h"
#include "main_window_ready.h"
#include "models/result_table_model.h"
#include "screen_state_checks.h"
#include "toast_checks.h"
#include "widgets/export_dialog/export_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include "widgets/value_detail_dialog/value_detail_dialog.h"
#include <QAction>
#include <QApplication>
#include <QClipboard>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QDialog>
#include <QDialogButtonBox>
#include <QFile>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPointer>
#include <QPushButton>
#include <QStackedWidget>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QToolTip>
#include <QtTest>
namespace {
QWidget* sqlFilterBar(QTableView* grid) {
    for (auto* ancestor = grid->parentWidget(); ancestor; ancestor = ancestor->parentWidget())
        if (qobject_cast<QStackedWidget*>(ancestor))
            return ancestor->parentWidget()->findChild<QWidget*>("resultFilterBar",
                                                                 Qt::FindDirectChildrenOnly);
    return nullptr;
}
}

class ResultViewWorkspaceTest : public QObject {
    Q_OBJECT
    static void triggerTableAction(QTableView* grid, const QString& label) {
        QTimer::singleShot(0, grid, [label] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            QVERIFY(menu);
            const auto actions = menu->actions();
            menu->close();
            for (auto* action : actions) {
                if (action->text() == label) {
                    QVERIFY(action->isEnabled());
                    action->trigger();
                    return;
                }
            }
            QFAIL(qPrintable("Missing table action: " + label));
        });
        grid->customContextMenuRequested(QPoint(10, 10));
    }

  private slots:
    void resultGridRowNumbersAreSubtleAndCentered() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        data.resize(800, 400);
        data.show();
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        choscordb::ResultColumn column{};
        column.name = "id";
        QVERIFY(model->setPage({column}, {{QString("1")}, {QString("2")}}, 0));
        QCoreApplication::processEvents();
        auto* header = grid->verticalHeader();
        const auto capture = header->grab();
        const auto image = capture.toImage();
        const qreal scale = capture.devicePixelRatio();
        const int top = header->sectionViewportPosition(0);
        const int bottom = top + header->sectionSize(0);
        int left = header->width(), right = -1, upper = bottom, lower = top;
        int darkest = 255;
        for (int y = top; y < bottom; ++y)
            for (int x = 0; x < header->width(); ++x) {
                const int lightness = image.pixelColor(QPoint(x, y) * scale).lightness();
                if (lightness < 200) {
                    left = qMin(left, x);
                    right = qMax(right, x);
                    upper = qMin(upper, y);
                    lower = qMax(lower, y);
                    darkest = qMin(darkest, lightness);
                }
            }
        QVERIFY(right >= left);
        QVERIFY2(qAbs((left + right) / 2.0 - header->width() / 2.0) <= 1.5,
                 qPrintable(QString("%1..%2 in %3").arg(left).arg(right).arg(header->width())));
        QVERIFY(qAbs((upper + lower) / 2.0 - (top + bottom) / 2.0) <= 2.0);
        const auto colors = choscordb::design::resolvedThemeForWidget(*grid).colors;
        QVERIFY2(darkest >= colors.textSubtle.lightness() - 8,
                 qPrintable(QString::number(darkest)));
        const auto fill = image.pixelColor(QPoint(1, top + 1) * scale);
        const auto edge = image.pixelColor(QPoint(1, bottom - 1) * scale);
        QVERIFY2(
            edge == fill,
            qPrintable(QString("row number separator %1 on %2").arg(edge.name(), fill.name())));
    }
    void documentTabHoverShowsTheDesignTooltipOnTheFirstHover() {
        choscordb::MainWindow window;
        window.resize(1000, 700);
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QVERIFY(tabs);
        tabs->addTab(new QWidget, QStringLiteral("customers"));
        QApplication::processEvents();
        auto* bar = tabs->tabBar();
        bar->setTabToolTip(0, {});
        const auto point = bar->tabRect(0).center();
        QHelpEvent help(QEvent::ToolTip, point, bar->mapToGlobal(point));
        QApplication::sendEvent(bar, &help);
        QApplication::processEvents();
        auto* tooltip = window.findChild<QWidget*>("designTooltip");
        QVERIFY(tooltip && tooltip->isVisible());
        QCOMPARE(tooltip->accessibleName(), bar->tabText(0));
        QVERIFY(!QToolTip::isVisible());
    }
    void resultFilterButtonsMatchTheField() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        data.resize(800, 400);
        data.show();
        QCoreApplication::processEvents();
        auto* field = data.findChild<QLineEdit*>("resultFilterSql");
        QVERIFY(field);
        for (const auto* name : {"resultFilterApply", "resultFilterClear"}) {
            auto* button = data.findChild<QPushButton*>(name);
            QVERIFY(button);
            QCOMPARE(button->height(), field->height());
            QCOMPARE(button->mapToGlobal(button->rect().center()).y(),
                     field->mapToGlobal(field->rect().center()).y());
        }
        auto* panes = data.findChild<QTabBar*>("objectDataPaneTabs");
        QVERIFY(panes);
        panes->setCurrentIndex(1);
        QVERIFY(!field->isVisible());
        panes->setCurrentIndex(0);
        QVERIFY(field->isVisible());
    }
    void readOnlyMessagesAreAPlainLogWithoutAFieldFrame() {
        choscordb::MainWindow window;
        window.show();
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        data.resize(800, 400);
        data.show();
        for (auto* messages : {window.findChild<QPlainTextEdit*>("queryMessages"),
                               data.findChild<QPlainTextEdit*>("objectDataMessages")}) {
            QVERIFY(messages);
            messages->window()->activateWindow();
            messages->parentWidget()->show();
            messages->show();
            messages->resize(300, 120);
            messages->setFocus(Qt::MouseFocusReason);
            QCoreApplication::processEvents();
            const auto capture = messages->grab();
            const auto image = capture.toImage();
            const qreal scale = capture.devicePixelRatio();
            const int middle = messages->height() / 2;
            const auto colors = choscordb::design::resolvedThemeForWidget(*messages).colors;
            QCOMPARE(image.pixelColor(QPoint(0, middle) * scale), colors.base);
            QCOMPARE(image.pixelColor(QPoint(1, middle) * scale), colors.base);
            QVERIFY(messages->isReadOnly());
            QVERIFY(messages->textInteractionFlags().testFlag(Qt::TextSelectableByMouse));
            const auto code = choscordb::design::resolveTypography(
                choscordb::design::TextStyle::Body, choscordb::design::FontDesign::Monospaced);
            QCOMPARE(messages->font().family(), code.family());
            QCOMPARE(messages->font().pixelSize(), code.pixelSize());
        }
    }
    void resultHeaderStartsAtCombinedLabelWidthAndRemainsResizable() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        QVERIFY(model);
        choscordb::ResultColumn shortColumn{}, longColumn{};
        shortColumn.name = "id";
        shortColumn.databaseType = "bigint";
        longColumn.name = "created_at";
        longColumn.databaseType = "timestamp with time zone";
        QVERIFY(model->setPage({shortColumn, longColumn}, {{qint64(1), QString("x")}}, 0));
        auto* header = grid->horizontalHeader();
        const auto primary = QFontMetrics(header->font());
        const auto secondary = QFontMetrics(
            choscordb::design::resolveTypography(choscordb::design::TextStyle::Callout));
        const int shortText =
            primary.horizontalAdvance("id") + secondary.horizontalAdvance("· bigint");
        const int longText = primary.horizontalAdvance("created_at") +
                             secondary.horizontalAdvance("· timestamp with time zone");
        QVERIFY(grid->columnWidth(0) >= shortText + 24);
        QVERIFY(grid->columnWidth(0) <= shortText + 48);
        QVERIFY(grid->columnWidth(1) >= longText + 24);
        QVERIFY(grid->columnWidth(1) <= longText + 48);
        const int beforeKey = grid->columnWidth(0);
        model->setKeyColumns({true, false});
        QVERIFY(grid->columnWidth(0) >= beforeKey + 17);
        header->resizeSection(1, 100);
        QCOMPARE(grid->columnWidth(1), 100);
        QVERIFY(model->setPage({shortColumn, longColumn}, {{qint64(2), QString("y")}}, 0));
        model->setKeyColumns({true, false});
        QCOMPARE(grid->columnWidth(1), 100);
    }
    void queryResultHeaderKeepsTheFullLabelWhenDataIsShort() {
        choscordb::MainWindow window;
        auto* grid = window.findChild<QTableView*>("queryResults");
        QVERIFY(grid);
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        QVERIFY(model);
        choscordb::ResultColumn column{};
        column.name = "created_at";
        column.databaseType = QString(70, 'x');
        QVERIFY(model->setPage({column}, {{QString("x")}}, 0));
        const auto primary = QFontMetrics(grid->horizontalHeader()->font());
        const auto secondary = QFontMetrics(
            choscordb::design::resolveTypography(choscordb::design::TextStyle::Callout));
        const int label = primary.horizontalAdvance(column.name) +
                          secondary.horizontalAdvance("· " + column.databaseType);
        QVERIFY(grid->columnWidth(0) >= label + 24);
    }
    void aRerunKeepsTheColumnWidthsThatTheUserSet() {
        choscordb::MainWindow window;
        auto* grid = window.findChild<QTableView*>("queryResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        choscordb::ResultColumn id{}, name{}, other{};
        id.name = "id";
        name.name = "name";
        other.name = "other";
        QVERIFY(model->setPage({id, name}, {{qint64(1), QString("a")}}, 0));
        const int fittedName = grid->columnWidth(1);
        grid->horizontalHeader()->resizeSection(0, 333);
        QVERIFY(model->setPage({}, {}, 0));
        QVERIFY(model->setPage({id, other}, {{qint64(1), QString("b")}}, 0));
        QCOMPARE(grid->columnWidth(0), 333);
        QVERIFY(grid->columnWidth(1) != 333);
        QVERIFY(model->setPage({}, {}, 0));
        QVERIFY(model->setPage({other, name}, {{QString("c"), QString("d")}}, 0));
        QCOMPARE(grid->columnWidth(1), fittedName);
    }
    void choosingBooleanCommitsTheCellImmediately() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        data.resize(500, 300);
        data.show();
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        QVERIFY(model);
        choscordb::ResultColumn column{};
        column.name = "active";
        column.databaseType = "boolean";
        QVERIFY(model->setPage({column}, {{true}}, 0));
        choscordb::ResultCellMetadata metadata{};
        metadata.boolean = true;
        metadata.nullable = false;
        QVERIFY(model->setCellMetadata({metadata}));
        model->setEditableColumns({true}, false, false);
        const auto cell = model->index(0, 0);
        grid->edit(cell);
        auto* combo = grid->findChild<QComboBox*>("resultCellChoiceEditor");
        QVERIFY(combo);
        QPointer<QComboBox> firstEditor = combo;
        QCOMPARE(combo->currentText(), QString("true"));
        combo->showPopup();
        const auto second = combo->view()->model()->index(1, 0);
        QTest::mouseClick(combo->view()->viewport(), Qt::LeftButton, {},
                          combo->view()->visualRect(second).center());
        QCOMPARE(combo->currentText(), QString("false"));
        QTRY_COMPARE(model->data(cell, Qt::DisplayRole).toString(), QString("false"));
        QVERIFY(model->hasPendingEdits());
        QTRY_VERIFY(firstEditor.isNull() || !firstEditor->isVisible());
        grid->edit(cell);
        combo = nullptr;
        for (auto* candidate : grid->findChildren<QComboBox*>("resultCellChoiceEditor"))
            if (candidate->isVisible())
                combo = candidate;
        QVERIFY(combo);
        QCOMPARE(combo->currentText(), QString("false"));
        combo->showPopup();
        const auto first = combo->view()->model()->index(0, 0);
        QTest::mouseClick(combo->view()->viewport(), Qt::LeftButton, {},
                          combo->view()->visualRect(first).center());
        QTRY_COMPARE(model->data(cell, Qt::DisplayRole).toString(), QString("true"));
    }
    void duplicateRowUsesTheRowUnderThePointer() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        data.resize(800, 500);
        data.show();
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        choscordb::ResultColumn id{}, name{};
        id.name = "id";
        name.name = "name";
        QVERIFY(model->setPage(
            {id, name}, {{qint64(1), QString("clicked")}, {qint64(2), QString("selected")}}, 0));
        model->setEditableColumns({false, true}, true, true, {false, true});
        model->setData(model->index(0, 1), QString("x"));
        model->discardEdits();
        grid->setCurrentIndex(model->index(1, 1));
        QCoreApplication::processEvents();
        triggerTableAction(grid, "Duplicate row");
        QCOMPARE(model->rowCount(), 3);
        QVERIFY(model->inserted()[2]);
        QCOMPARE(model->index(2, 0).data().toString(), QString());
        QCOMPARE(model->index(2, 1).data().toString(), QString("clicked"));
    }
    void tableHeadersDoNotOpenParentMenus() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectExplorer explorer(sql->adapter());
        auto* data = new choscordb::ObjectDataWorkspace(sql);
        explorer.installDataWidget(data);
        explorer.selectPane(5);
        explorer.resize(800, 500);
        explorer.show();
        auto* grid = data->findChild<QTableView*>("objectDataResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        choscordb::ResultColumn column{};
        column.name = "value";
        QVERIFY(model->setPage({column}, {{QString("a")}}, 0));
        for (auto* header : {grid->horizontalHeader(), grid->verticalHeader()}) {
            const QString ownMenu =
                header == grid->horizontalHeader() ? QStringLiteral("resultHeaderMenu") : QString();
            bool menuSeen = false;
            QTimer closePopup;
            connect(&closePopup, &QTimer::timeout, &explorer, [&] {
                if (auto* menu =
                        qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup())) {
                    menuSeen |= ownMenu.isEmpty() || menu->objectName() != ownMenu;
                    menu->close();
                }
            });
            closePopup.start(10);
            auto* viewport = header->viewport();
            const QPoint point(5, 5);
            QContextMenuEvent event(QContextMenuEvent::Mouse, point, viewport->mapToGlobal(point));
            QApplication::sendEvent(viewport, &event);
            QCoreApplication::processEvents();
            QVERIFY(!menuSeen);
        }
    }
    void sqlResultsAndObjectDataExposeTheSameFilterAndSortControls() {
        choscordb::MainWindow window;
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        choscordb::ObjectDataWorkspace data(sql);
        window.show();
        data.show();
        auto* sqlGrid = window.findChild<QTableView*>("queryResults");
        QVERIFY(sqlGrid->horizontalHeader()->sectionsClickable());
        QVERIFY(data.findChild<QTableView*>("objectDataResults")
                    ->horizontalHeader()
                    ->sectionsClickable());
        for (auto* bar : {sqlFilterBar(sqlGrid), data.findChild<QWidget*>("resultFilterBar")}) {
            QVERIFY(bar);
            QVERIFY(bar->findChild<QLineEdit*>("resultFilterSql"));
            QVERIFY(!bar->findChild<QPushButton*>("resultFilterMode"));
            QVERIFY(!bar->findChild<QComboBox*>("resultFilterColumn"));
            QVERIFY(!bar->findChild<QComboBox*>("resultFilterOperator"));
            QVERIFY(!bar->findChild<QLineEdit*>("resultFilterValue"));
            QVERIFY(!bar->findChild<QPushButton*>("resultFilterAdd"));
            QVERIFY(!bar->findChild<QListWidget*>("resultFilterConditions"));
            QVERIFY(bar->findChild<QPushButton*>("resultFilterApply"));
            QVERIFY(bar->findChild<QPushButton*>("resultFilterClear"));
            const auto* toolbarButton =
                window.findChild<choscordb::design::Button*>("queryResultAddRow");
            for (const char* name : {"resultFilterApply", "resultFilterClear"}) {
                const auto* button = bar->findChild<choscordb::design::Button*>(name);
                QCOMPARE(button->variant(), toolbarButton->variant());
                QCOMPARE(button->sizeHint().height(),
                         bar->findChild<QLineEdit*>("resultFilterSql")->sizeHint().height());
            }
        }
    }
    void sqlResultHeaderSortsAndTheFilterBarFiltersTheResult() {
        choscordb::MainWindow window;
        window.show();
        QTRY_VERIFY(mainWindowReady(window));
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        QTRY_VERIFY(run->isEnabled());
        editor->setText("SELECT 3 AS value UNION ALL SELECT 1 UNION ALL SELECT 2");
        run->trigger();
        auto* grid = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(grid->model()->rowCount(), 3);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("3"));
        auto* header = grid->horizontalHeader();
        const int x = header->sectionViewportPosition(0) + 10;
        QTest::mouseClick(header->viewport(), Qt::LeftButton, {}, QPoint(x, 5));
        QTRY_VERIFY(header->isSortIndicatorShown());
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("1"));
        QCOMPARE(grid->model()->index(2, 0).data().toString(), QString("3"));
        QStringList headerLabels;
        QTimer::singleShot(0, header, [&headerLabels] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            if (!menu)
                return;
            QAction* descending = nullptr;
            for (auto* action : menu->actions()) {
                headerLabels.append(action->isSeparator() ? QString("|") : action->text());
                if (action->text() == "Sort descending")
                    descending = action;
            }
            menu->close();
            if (descending)
                descending->trigger();
        });
        const QPoint headerPoint(x, 5);
        QContextMenuEvent headerMenu(QContextMenuEvent::Mouse, headerPoint,
                                     header->viewport()->mapToGlobal(headerPoint));
        QApplication::sendEvent(header->viewport(), &headerMenu);
        QCOMPARE(headerLabels, (QStringList{"Sort ascending", "Sort descending", "Clear sort", "|",
                                            "Copy column name", "Hide column", "Columns"}));
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("3"));
        auto* bar = sqlFilterBar(grid);
        QVERIFY(bar && bar->isVisible());
        bar->findChild<QLineEdit*>("resultFilterSql")->setText("value > 1");
        QTRY_VERIFY(bar->findChild<QPushButton*>("resultFilterApply")->isEnabled());
        bar->findChild<QPushButton*>("resultFilterApply")->click();
        QTRY_COMPARE(grid->model()->rowCount(), 2);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("3"));
    }
    void sqlFilterValidatesAndRestoresAppliedDraft() {
        choscordb::ResultFilterBar bar;
        choscordb::ResultColumn column{};
        column.name = "name";
        column.databaseType = "TEXT";
        bar.setColumns({column});
        bar.show();
        auto* sql = bar.findChild<QLineEdit*>("resultFilterSql");
        auto* apply = bar.findChild<QPushButton*>("resultFilterApply");
        auto* clear = bar.findChild<QPushButton*>("resultFilterClear");
        auto* error = bar.findChild<QLabel*>("resultFilterError");
        QSignalSpy requested(&bar, &choscordb::ResultFilterBar::applyRequested);
        apply->click();
        QCOMPARE(requested.count(), 0);
        QVERIFY(error->isVisible());
        QVERIFY(sql->property("invalid").toBool());
        sql->setText("n");
        QVERIFY(!error->isVisible());
        QVERIFY(!sql->property("invalid").toBool());
        sql->setText("name LIKE 'B%' OR name = 'Alice'");
        apply->click();
        QCOMPARE(requested.count(), 1);
        QCOMPARE(bar.conditions().size(), 1);
        QCOMPARE(bar.conditions().first().operation, QString("sql"));
        QCOMPARE(bar.conditions().first().value, QString("name LIKE 'B%' OR name = 'Alice'"));
        QVERIFY(!error->isVisible());
        bar.markApplied(bar.conditions());
        QVERIFY(!bar.findChild<QListWidget*>("resultFilterConditions"));
        sql->setText("name = 'Bob'");
        apply->setFocus();
        bar.setBusy(true);
        QVERIFY(sql->isEnabled() && sql->isReadOnly());
        QCOMPARE(bar.focusWidget(), sql);
        QVERIFY(!apply->isEnabled());
        bar.setColumns({column});
        bar.setBusy(false);
        QVERIFY(!sql->isReadOnly());
        bar.restoreApplied();
        QCOMPARE(sql->text(), QString("name LIKE 'B%' OR name = 'Alice'"));
        QVERIFY(clear->isEnabled());
        for (auto* button : {apply, clear}) {
            QVERIFY(button->text().isEmpty());
            QVERIFY(!button->icon().isNull());
            QVERIFY(!button->accessibleName().isEmpty());
        }
        QSignalSpy cleared(&bar, &choscordb::ResultFilterBar::clearRequested);
        clear->click();
        QCOMPARE(cleared.count(), 1);
        QVERIFY(sql->text().isEmpty());
    }
    void objectDataFiltersAndSortsTheCompletePagedResult() {
        choscordb::MainWindow window;
        window.show();
        auto* sql = window.findChild<choscordb::QueryWorkspace*>();
        sql->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE paged_rows(x INTEGER, label TEXT)");
        execute("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<1005) "
                "INSERT INTO paged_rows SELECT x, CASE WHEN x % 2 = 0 THEN 'ALPHA' ELSE 'beta' END "
                "FROM n");
        const auto connection = editor->connectionTarget().value_or(0);
        choscordb::ObjectDataWorkspace data(sql);
        data.resize(900, 600);
        data.show();
        data.openObject(connection, R"(["main","paged_rows"])", "paged_rows");
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* summary = data.findChild<QLabel*>("objectDataSummary");
        auto* next = data.findChild<QPushButton*>("objectDataNext");
        auto* filterBar = sqlFilterBar(grid);
        auto* sqlFilter = filterBar->findChild<QLineEdit*>("resultFilterSql");
        auto* apply = filterBar->findChild<QPushButton*>("resultFilterApply");
        auto* clear = filterBar->findChild<QPushButton*>("resultFilterClear");
        QTRY_COMPARE(grid->model()->rowCount(), 1000);
        sqlFilter->setText("x > 3");
        apply->click();
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("4"));
        QTRY_COMPARE(grid->model()->rowCount(), 1000);
        QVERIFY(!filterBar->findChild<QListWidget*>("resultFilterConditions"));
        const int x = grid->horizontalHeader()->sectionViewportPosition(0) + 10;
        QTest::mouseClick(grid->horizontalHeader()->viewport(), Qt::LeftButton, {}, QPoint(x, 5));
        QTRY_VERIFY(grid->horizontalHeader()->isSortIndicatorShown());
        QTRY_COMPARE(grid->horizontalHeader()->sortIndicatorOrder(), Qt::AscendingOrder);
        QTRY_VERIFY(queryCompleted(summaryState(summary)));
        grid->selectionModel()->select(grid->model()->index(0, 0),
                                       QItemSelectionModel::ClearAndSelect);
        triggerTableAction(grid, "Copy selected rows");
        QTRY_COMPARE(QApplication::clipboard()->text(), QString("4\tALPHA"));
        QTRY_VERIFY(next->isEnabled());
        next->click();
        QTRY_COMPARE(grid->model()->rowCount(), 2);
        QCOMPARE(grid->model()->index(1, 0).data().toString(), QString("1005"));
        data.findChild<QPushButton*>("objectDataPrevious")->click();
        QTRY_COMPARE(grid->model()->rowCount(), 1000);
        QTest::mouseClick(grid->horizontalHeader()->viewport(), Qt::LeftButton, {}, QPoint(x, 5));
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("1005"));
        QTRY_VERIFY(queryCompleted(summaryState(summary)));
        clear->click();
        QTRY_COMPARE(grid->model()->rowCount(), 1000);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("1005"));
        QTRY_VERIFY(queryCompleted(summaryState(summary)));
        QTest::mouseClick(grid->horizontalHeader()->viewport(), Qt::LeftButton, {}, QPoint(x, 5));
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("1"));
        QVERIFY(!grid->horizontalHeader()->isSortIndicatorShown());
        execute("CREATE TABLE replacement(value INTEGER)");
        execute("INSERT INTO replacement VALUES (9)");
        data.openObject(connection, R"(["main","replacement"])", "replacement");
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("9"));
        QVERIFY(!clear->isEnabled());
    }
    void objectDataUsesSqlFilterAndKeepsAppliedResultsOnError() {
        choscordb::MainWindow window;
        window.show();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE typed_rows(id INTEGER PRIMARY KEY, amount NUMERIC)");
        execute("INSERT INTO typed_rows VALUES (1, 1.5), (2, 2)");
        const auto connection = editor->connectionTarget().value_or(0);
        choscordb::ObjectDataWorkspace data(workspace);
        data.resize(900, 600);
        data.show();
        data.openObject(connection, R"(["main","typed_rows"])", "typed_rows");
        auto* grid = data.findChild<QTableView*>("objectDataResults");
        auto* filterBar = data.findChild<QWidget*>("resultFilterBar");
        auto* sqlFilter = filterBar->findChild<QLineEdit*>("resultFilterSql");
        auto* apply = filterBar->findChild<QPushButton*>("resultFilterApply");
        auto* clear = filterBar->findChild<QPushButton*>("resultFilterClear");
        auto* error = filterBar->findChild<QLabel*>("resultFilterError");
        QTRY_COMPARE(grid->model()->rowCount(), 2);
        sqlFilter->setText("id = 2 AND amount IN (1.5, 2)");
        apply->click();
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("2"));
        QVERIFY(!filterBar->findChild<QListWidget*>("resultFilterConditions"));
        sqlFilter->setText("id = (");
        apply->click();
        QTRY_VERIFY(error->isVisible());
        QCOMPARE(sqlFilter->text(), QString("id = ("));
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("2"));
        sqlFilter->setText("missing_backend_column = 1");
        apply->click();
        auto* summary = data.findChild<QLabel*>("objectDataSummary");
        QTRY_VERIFY(
            error->isVisible() &&
            error->text().startsWith("No column has the name \"missing_backend_column\". Use "));
        QVERIFY(queryCompleted(summaryState(summary)));
        QVERIFY(!data.findChild<QPlainTextEdit*>("objectDataMessages")
                     ->toPlainText()
                     .contains("missing_backend_column"));
        QVERIFY(toastMessage(&data).isEmpty());
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("2"));
        sqlFilter->setText("id = 1");
        apply->click();
        QTRY_COMPARE(grid->model()->index(0, 0).data().toString(), QString("1"));
        QTRY_VERIFY(queryCompleted(summaryState(summary)));
        QCOMPARE(data.footerWidget()->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(
                     choscordb::design::resolvedThemeForWidget(data).colors)
                     .fill);
        clear->click();
        QTRY_COMPARE(grid->model()->rowCount(), 2);
        QVERIFY(sqlFilter->text().isEmpty());
    }
    void sqlForeignKeyActionOpensIndependentFilteredObjectTab() {
        choscordb::MainWindow window;
        window.show();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE parent(id INTEGER PRIMARY KEY, name TEXT)");
        execute("CREATE TABLE child(parent_id INTEGER REFERENCES parent(id))");
        execute("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<1005) "
                "INSERT INTO parent SELECT x, 'row ' || x FROM n");
        execute("INSERT INTO child VALUES (1004)");
        execute("SELECT parent_id FROM child");
        auto* source = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(source->model()->rowCount(), 1);
        const auto linked = source->model()->index(0, 0);
        QTRY_VERIFY(!linked.data(choscordb::design::ForeignKeyLinkLabelRole).toString().isEmpty());
        source->setCurrentIndex(linked);
        auto* open = source->findChild<QAction*>("resultCellOpenReference");
        QVERIFY(open);
        QTRY_VERIFY(open->isEnabled());
        const int before = tabs->count();
        open->trigger();
        QTRY_COMPARE(tabs->count(), before + 1);
        auto* target = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
        QVERIFY(target);
        QCOMPARE(target->paneIndex(), 5);
        auto* filter = target->findChild<QLineEdit*>("resultFilterSql");
        auto* targetGrid = target->findChild<QTableView*>("objectDataResults");
        QVERIFY(filter && targetGrid);
        QTRY_COMPARE(filter->text(), QString("\"id\" = 1004"));
        QTRY_COMPARE(targetGrid->model()->rowCount(), 1);
        QCOMPARE(targetGrid->model()->index(0, 0).data().toString(), QString("1004"));
        QCOMPARE(source->model()->index(0, 0).data().toString(), QString("1004"));
    }
    void stagedForeignKeyOpensEmptyFilteredTabWithoutChangingSource() {
        choscordb::MainWindow window;
        window.show();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE parent(id INTEGER PRIMARY KEY)");
        execute(
            "CREATE TABLE child(id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id))");
        execute("INSERT INTO parent VALUES (1)");
        execute("INSERT INTO child VALUES (7, 1)");
        const auto connection = editor->connectionTarget().value_or(0);
        window.objectContextSelected(connection, R"(["main","child"])", "child", "table");
        auto* child = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
        QVERIFY(child);
        auto* grid = child->findChild<QTableView*>("objectDataResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
        QTRY_COMPARE(model->rowCount(), 1);
        const auto linked = model->index(0, 1);
        QTRY_VERIFY(linked.flags() & Qt::ItemIsEditable);
        QTRY_VERIFY(!linked.data(choscordb::design::ForeignKeyLinkLabelRole).toString().isEmpty());
        QVERIFY(model->setData(linked, QString("9999")));
        QVERIFY(model->hasPendingEdits());
        grid->setCurrentIndex(linked);
        auto* open = grid->findChild<QAction*>("resultCellOpenReference");
        QVERIFY(open && open->isEnabled());
        const int before = tabs->count();
        open->trigger();
        QTRY_COMPARE(tabs->count(), before + 1);
        auto* parent = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
        QVERIFY(parent && parent != child);
        auto* filter = parent->findChild<QLineEdit*>("resultFilterSql");
        auto* parentGrid = parent->findChild<QTableView*>("objectDataResults");
        QVERIFY(filter && parentGrid);
        QTRY_COMPARE(filter->text(), QString("\"id\" = 9999"));
        QTRY_VERIFY(queryCompleted(summaryState(parent->findChild<QLabel*>("objectDataSummary"))));
        QCOMPARE(parentGrid->model()->rowCount(), 0);
        QCOMPARE(linked.data().toString(), QString("9999"));
        QVERIFY(model->hasPendingEdits());
    }
    void foreignKeyFilterQuotesIdentifierAndTextValueExactly() {
        choscordb::MainWindow window;
        window.show();
        QTimer confirm;
        connect(&confirm, &QTimer::timeout, &window, [] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            if (box && box->windowTitle() == "Run statement?")
                if (auto* yes = confirmationAction(box))
                    yes->click();
        });
        confirm.start(10);
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE parent(\"key\"\"name\" TEXT PRIMARY KEY)");
        execute("CREATE TABLE child(ref TEXT REFERENCES parent(\"key\"\"name\"))");
        execute("INSERT INTO parent VALUES ('O''Reilly')");
        execute("INSERT INTO child VALUES ('O''Reilly')");
        execute("SELECT ref FROM child");
        auto* source = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(source->model()->rowCount(), 1);
        const auto linked = source->model()->index(0, 0);
        QTRY_VERIFY(!linked.data(choscordb::design::ForeignKeyLinkLabelRole).toString().isEmpty());
        source->setCurrentIndex(linked);
        auto* open = source->findChild<QAction*>("resultCellOpenReference");
        QVERIFY(open && open->isEnabled());
        open->trigger();
        auto* target = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
        QVERIFY(target);
        auto* filter = target->findChild<QLineEdit*>("resultFilterSql");
        auto* grid = target->findChild<QTableView*>("objectDataResults");
        QVERIFY(filter && grid);
        QTRY_COMPARE(filter->text(), QString("\"key\"\"name\" = 'O''Reilly'"));
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("O'Reilly"));
    }
    void failedReferenceFilterKeepsTargetEmptyAndPagingDisabled() {
        choscordb::MainWindow window;
        window.show();
        QTimer confirm;
        connect(&confirm, &QTimer::timeout, &window, [] {
            auto* box =
                qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
            if (box && box->windowTitle() == "Run statement?")
                if (auto* yes = confirmationAction(box))
                    yes->click();
        });
        confirm.start(10);
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE parent(id TEXT PRIMARY KEY)");
        execute("CREATE TABLE child(ref TEXT REFERENCES parent(id))");
        execute("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<1005) "
                "INSERT INTO parent SELECT CAST(x AS TEXT) FROM n");
        execute("INSERT INTO parent VALUES (char(0) || 'x')");
        execute("INSERT INTO child VALUES (char(0) || 'x')");
        execute("SELECT ref FROM child");
        auto* source = window.findChild<QTableView*>("queryResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(source->model());
        QTRY_COMPARE(model->rowCount(), 1);
        QTRY_VERIFY(!model->index(0, 0)
                         .data(choscordb::design::ForeignKeyLinkLabelRole)
                         .toString()
                         .isEmpty());
        source->setCurrentIndex(model->index(0, 0));
        auto* open = source->findChild<QAction*>("resultCellOpenReference");
        QVERIFY(open && open->isEnabled());
        open->trigger();
        auto* target = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
        QVERIFY(target);
        auto* targetGrid = target->findChild<QTableView*>("objectDataResults");
        auto* next = target->findChild<QPushButton*>("objectDataNext");
        auto* filter = target->findChild<QLineEdit*>("resultFilterSql");
        auto* error = target->findChild<QLabel*>("resultFilterError");
        QVERIFY(targetGrid && next && filter && error);
        QTRY_COMPARE(summaryState(target->findChild<QLabel*>("objectDataSummary")),
                     choscordb::QueryState::Failed);
        QCOMPARE(targetGrid->model()->rowCount(), 0);
        QVERIFY(!next->isEnabled());
        QVERIFY(filter->text().startsWith("\"id\" = '"));
        QVERIFY(filter->text().contains(QChar(0)));
        QTRY_VERIFY(error->isVisible());
    }
    void decimalReferenceUsesNumericEqualityOnlyWhenExact() {
        choscordb::MainWindow window;
        window.show();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
        const auto execute = [&](const QString& statement) {
            QTRY_VERIFY(run->isEnabled());
            messages->clear();
            editor->setText(statement);
            run->trigger();
            QTRY_VERIFY(messages->toPlainText().contains("Completed"));
        };
        execute("CREATE TABLE parent(id NUMERIC PRIMARY KEY)");
        execute("CREATE TABLE child(ref NUMERIC REFERENCES parent(id))");
        execute("INSERT INTO parent VALUES (2.5)");
        execute("INSERT INTO child VALUES (2.5)");
        execute("SELECT ref FROM child");
        auto* source = window.findChild<QTableView*>("queryResults");
        auto* model = qobject_cast<choscordb::ResultTableModel*>(source->model());
        QTRY_COMPARE(model->rowCount(), 1);
        choscordb::ResultColumn column{};
        column.name = "ref";
        column.databaseType = "NUMERIC";
        choscordb::ResultCellMetadata metadata;
        metadata.sourceColumn = "ref";
        metadata.sourceObject = R"(["main","child"])";
        metadata.targetObject = R"(["main","parent"])";
        metadata.targetQualifiedName = "parent";
        metadata.targetColumn = "id";
        const auto showDecimal = [&](const QString& text) {
            const choscordb::Cell value = choscordb::DecimalValue{text};
            return model->setPage(choscordb::ResultTableModel::preparePage(
                {column}, {{value}}, {choscordb::EngineAdapter::foreignKeyValueFilterable(value)},
                0));
        };
        QVERIFY(showDecimal("2.50"));
        QVERIFY(model->setCellMetadata({metadata}));
        const auto linked = model->index(0, 0);
        QVERIFY(!linked.data(choscordb::design::ForeignKeyLinkLabelRole).toString().isEmpty());
        source->setCurrentIndex(linked);
        auto* open = source->findChild<QAction*>("resultCellOpenReference");
        QVERIFY(open && open->isEnabled());
        open->trigger();
        auto* target = qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget());
        QVERIFY(target);
        auto* filter = target->findChild<QLineEdit*>("resultFilterSql");
        auto* grid = target->findChild<QTableView*>("objectDataResults");
        QVERIFY(filter && grid);
        QTRY_COMPARE(filter->text(), QString("\"id\" = 2.50"));
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QCOMPARE(grid->model()->index(0, 0).data().toString(), QString("2.5"));
        QVERIFY(showDecimal("0.1"));
        QVERIFY(model->setCellMetadata({metadata}));
        QVERIFY(model->index(0, 0).data(choscordb::design::ForeignKeyLinkLabelRole).isValid());
        QVERIFY(showDecimal("0.10000000000000001"));
        QVERIFY(model->setCellMetadata({metadata}));
        QVERIFY(!model->index(0, 0).data(choscordb::design::ForeignKeyLinkLabelRole).isValid());
    }
    void actualResultGridsUseTypedChoiceEditors() {
        choscordb::MainWindow window;
        window.show();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* sqlGrid = window.findChild<QTableView*>("queryResults");
        auto* sqlModel = qobject_cast<choscordb::ResultTableModel*>(sqlGrid->model());
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        auto* run = window.findChild<QAction*>("runStatement");
        QTRY_VERIFY(run->isEnabled());
        editor->setText("SELECT 1");
        run->trigger();
        QTRY_COMPARE(sqlModel->rowCount(), 1);
        QTRY_VERIFY(sqlGrid->isVisible());
        choscordb::ResultColumn flag{};
        flag.name = "enabled";
        flag.databaseType = "boolean";
        QVERIFY(sqlModel->setPage({flag}, {{true}}, 0));
        sqlModel->setEditableColumns({true}, false, false);
        choscordb::ResultCellMetadata boolean;
        boolean.boolean = true;
        boolean.nullable = false;
        QVERIFY(sqlModel->setCellMetadata({boolean}));
        sqlGrid->setCurrentIndex(sqlModel->index(0, 0));
        sqlGrid->edit(sqlModel->index(0, 0));
        auto* boolEditor = sqlGrid->findChild<QComboBox*>("resultCellChoiceEditor");
        QTRY_VERIFY(boolEditor && boolEditor->isVisible());
        QVERIFY(!boolEditor->isEditable());
        QCOMPARE(boolEditor->count(), 2);
        QCOMPARE(boolEditor->itemText(0), QString("true"));
        QCOMPARE(boolEditor->itemText(1), QString("false"));
        QTest::keyClick(boolEditor, Qt::Key_Down);
        QCOMPARE(boolEditor->currentIndex(), 1);
        QTest::keyClick(boolEditor, Qt::Key_Return);
        QTRY_COMPARE(std::get<bool>(sqlModel->rows()[0][0]), false);
        QVERIFY(sqlModel->hasPendingEdits());
        sqlModel->discardEdits();
        QCOMPARE(std::get<bool>(sqlModel->rows()[0][0]), true);

        choscordb::ObjectDataWorkspace objectData(workspace);
        objectData.resize(700, 400);
        objectData.show();
        auto* objectGrid = objectData.findChild<QTableView*>("objectDataResults");
        auto* objectModel = qobject_cast<choscordb::ResultTableModel*>(objectGrid->model());
        choscordb::ResultColumn state{};
        state.name = "state";
        state.databaseType = "status_enum";
        QVERIFY(objectModel->setPage({state}, {{QString("NULL")}}, 0));
        objectModel->setEditableColumns({true}, false, false);
        choscordb::ResultCellMetadata enumeration;
        enumeration.enumChoices = {"ready", "NULL"};
        enumeration.nullable = true;
        QVERIFY(objectModel->setCellMetadata({enumeration}));
        const auto cell = objectModel->index(0, 0);
        objectGrid->setCurrentIndex(cell);
        objectGrid->edit(cell);
        auto* enumEditor = objectGrid->findChild<QComboBox*>("resultCellChoiceEditor");
        QTRY_VERIFY(enumEditor && enumEditor->isVisible());
        QCOMPARE(enumEditor->count(), 3);
        QCOMPARE(enumEditor->currentIndex(), 1);
        QPointer<QComboBox> previousEditor = enumEditor;
        QTest::keyClick(enumEditor, Qt::Key_Escape);
        QTRY_VERIFY(previousEditor.isNull());
        QCOMPARE(std::get<QString>(objectModel->rows()[0][0]), QString("NULL"));
        QVERIFY(!objectModel->hasPendingEdits());
        objectGrid->edit(cell);
        enumEditor = objectGrid->findChild<QComboBox*>("resultCellChoiceEditor");
        QTRY_VERIFY(enumEditor && enumEditor->isVisible());
        QTest::keyClick(enumEditor, Qt::Key_Down);
        QCOMPARE(enumEditor->currentIndex(), 2);
        QTest::keyClick(enumEditor, Qt::Key_Return);
        QTRY_VERIFY(std::holds_alternative<std::monostate>(objectModel->rows()[0][0]));
        QVERIFY(objectModel->hasPendingEdits());
    }
};
QTEST_MAIN(ResultViewWorkspaceTest)
#include "result_view_workspace_test.moc"
