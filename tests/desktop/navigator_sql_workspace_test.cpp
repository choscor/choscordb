#include "navigator_sql_workspace_test.h"
#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/main_window_widgets.h"
#include "app/navigator_controller.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/button/button.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/history_row/history_row.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/menu/menu.h"
#include "design_system/spinner/spinner.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include "menu_actions.h"
#include "models/navigator_model.h"
#include "models/result_table_model.h"
#include "sharded_test_main.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QClipboard>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHeaderView>
#include <QHelpEvent>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QScrollBar>
#include <QSignalSpy>
#include <QSortFilterProxyModel>
#include <QSplitter>
#include <QStackedWidget>
#include <QStandardItemModel>
#include <QStandardPaths>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QToolBar>
#include <QTreeView>
#include <QTreeWidget>
#include <QtTest>

void NavigatorSqlWorkspaceTest::sqlRowActionsLiveInResultContextMenu() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* grid = window.findChild<QTableView*>("queryResults");
    QVERIFY(grid);
    auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
    QVERIFY(model);
    const QStringList names = {"queryResultAddRow", "queryResultDeleteRows",
                               "queryResultRestoreRows"};
    const auto invoke = [&](const QString& name, bool enabled) {
        QTimer::singleShot(0, grid, [&] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            QVERIFY(menu);
            menu->close();
            const auto find = [menu](const QString& objectName) -> QAction* {
                for (auto* action : menu->actions())
                    if (action->objectName() == objectName)
                        return action;
                return nullptr;
            };
            for (const auto& actionName : names)
                QVERIFY2(find(actionName), qPrintable(actionName));
            auto* action = find(name);
            QCOMPARE(action->isEnabled(), enabled);
            if (enabled)
                action->trigger();
        });
        grid->customContextMenuRequested(QPoint(10, 10));
    };
    invoke(names[0], false);
    QVERIFY(!window.findChild<QPushButton*>("queryResultAddRow")->isVisible());
    for (const auto& name : names) {
        auto* action = grid->findChild<QAction*>(name);
        QVERIFY2(action && !action->isEnabled(), qPrintable(name));
    }
    choscordb::ResultColumn column{};
    column.name = "value";
    QVERIFY(model->setPage({column}, {{QString("first")}, {QString("second")}}, 0));
    model->setEditableColumns({true}, true, true);
    QVERIFY(model->setData(model->index(0, 0), QString("edited")));
    invoke(names[0], true);
    QCOMPARE(model->rowCount(), 3);
    grid->selectionModel()->select(model->index(1, 0), QItemSelectionModel::Select);
    invoke(names[1], true);
    QVERIFY(!model->deleted()[0]);
    QVERIFY(model->deleted()[1]);
    invoke(names[2], true);
    QVERIFY(!model->deleted()[1]);
}

void NavigatorSqlWorkspaceTest::sqlRowJsonUsesClickedRowAndCopiesDisplayedDocument() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
    QVERIFY(model);
    choscordb::ResultColumn id{}, name{};
    id.name = "id";
    name.name = "name";
    QVERIFY(model->setPage({id, name},
                           {{qint64(1), QString("first")}, {qint64(2), QString("second")}}, 0));
    model->setEditableColumns({false, true}, false, false);
    QVERIFY(model->setData(model->index(1, 1), QString("staged")));
    QVERIFY(model->hasPendingEdits());
    grid->setCurrentIndex(model->index(0, 0));
    const auto selected = grid->currentIndex();
    const auto clicked = grid->visualRect(model->index(1, 0)).center();
    QVERIFY(grid->indexAt(clicked).isValid());
    QTimer::singleShot(0, grid, [&] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        if (!menu) {
            if (auto* popup = QApplication::activePopupWidget())
                popup->close();
            QFAIL("Row context menu did not open");
        }
        auto* action = menuAction(menu, "viewRowJson");
        if (!action) {
            menu->close();
            QFAIL("View as JSON row action is missing");
        }
        const auto label = action->text();
        const bool enabled = QTest::qWaitFor([action] { return action->isEnabled(); });
        menu->close();
        QCOMPARE(label, QString("Row"));
        QVERIFY(enabled);
        action->trigger();
    });
    grid->customContextMenuRequested(clicked);
    auto* sheet = window.findChild<QDialog*>("rowJsonSheet");
    QVERIFY(sheet);
    QTRY_VERIFY(sheet->isVisible());
    auto* document = sheet->findChild<QPlainTextEdit*>("rowJsonText");
    auto* copy = sheet->findChild<QPushButton*>("rowJsonCopy");
    QVERIFY(document);
    QVERIFY(copy);
    QVERIFY(document->isReadOnly());
    QTRY_VERIFY(copy->isEnabled());
    const auto json = document->toPlainText();
    const auto parsed = QJsonDocument::fromJson(json.toUtf8());
    QVERIFY(parsed.isObject());
    QCOMPARE(parsed.object().value("id").toInt(), 2);
    QCOMPARE(parsed.object().value("name").toString(), QString("staged"));
    QCOMPARE(grid->currentIndex(), selected);
    QVERIFY(model->hasPendingEdits());
    copy->click();
    QCOMPARE(QApplication::clipboard()->text(), json);
    QVERIFY(sheet->isVisible());
    sheet->reject();
    QTimer::singleShot(0, grid, [&] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        if (!menu) {
            if (auto* popup = QApplication::activePopupWidget())
                popup->close();
            QFAIL("Row context menu did not open");
        }
        auto* action = menuAction(menu, "viewRowJson");
        const bool disabled = action && !action->isEnabled();
        menu->close();
        QVERIFY(disabled);
    });
    grid->customContextMenuRequested(
        QPoint(grid->viewport()->width() - 2, grid->viewport()->height() - 2));
    auto* stale = new QStandardItemModel(1, 1, &window);
    grid->setModel(stale);
    QTimer::singleShot(0, grid, [&] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        if (!menu) {
            if (auto* popup = QApplication::activePopupWidget())
                popup->close();
            QFAIL("Row context menu did not open");
        }
        auto* action = menuAction(menu, "viewRowJson");
        const bool disabled = action && !action->isEnabled();
        menu->close();
        QVERIFY(disabled);
    });
    grid->customContextMenuRequested(grid->visualRect(stale->index(0, 0)).center());
}

void NavigatorSqlWorkspaceTest::sqlRowJsonLoadsFullDeferredBinaryAndRejectsOversizedValue() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* run = window.findChild<QAction*>("runStatement");
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* model = qobject_cast<choscordb::ResultTableModel*>(grid->model());
    const auto openJson = [&](bool closeImmediately = false) {
        const auto point = grid->visualRect(model->index(0, 0)).center();
        QTimer::singleShot(0, grid, [&, closeImmediately] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            if (!menu) {
                if (auto* popup = QApplication::activePopupWidget())
                    popup->close();
                QFAIL("Row context menu did not open");
            }
            auto* action = menuAction(menu, "viewRowJson");
            if (action)
                QTRY_VERIFY(action->isEnabled());
            const bool enabled = action && action->isEnabled();
            menu->close();
            QVERIFY(enabled);
            action->trigger();
            if (closeImmediately) {
                auto* sheet = window.findChild<QDialog*>("rowJsonSheet");
                QVERIFY(sheet);
                auto* copy = sheet->findChild<QPushButton*>("rowJsonCopy");
                QVERIFY(copy && !copy->isEnabled());
                const auto status = sheet->findChild<QLabel*>("rowJsonStatus")->text();
                QVERIFY(status.contains("Preparing") || status.contains("Loading"));
                sheet->reject();
            }
        });
        grid->customContextMenuRequested(point);
    };
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT zeroblob(70000) AS payload, 'done' AS label;");
    run->trigger();
    QTRY_COMPARE(model->rowCount(), 1);
    QVERIFY(model->deferredValue(model->index(0, 0)).has_value());
    QCOMPARE(model->deferredValue(model->index(0, 0))->bytes, quint64(70000));
    openJson();
    auto* sheet = window.findChild<QDialog*>("rowJsonSheet");
    QVERIFY(sheet);
    auto* text = sheet->findChild<QPlainTextEdit*>("rowJsonText");
    auto* copy = sheet->findChild<QPushButton*>("rowJsonCopy");
    QVERIFY(text && copy);
    QTRY_VERIFY(copy->isEnabled());
    const auto parsed = QJsonDocument::fromJson(text->toPlainText().toUtf8());
    QVERIFY(parsed.isObject());
    QCOMPARE(parsed.object().value("payload").toObject().value("$binary").toString(),
             QString::fromLatin1(QByteArray(70000, '\0').toBase64()));
    QCOMPARE(parsed.object().value("label").toString(), QString("done"));
    sheet->reject();
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT zeroblob(8388609) AS payload;");
    run->trigger();
    QTRY_VERIFY(model->rowCount() == 1 && model->deferredValue(model->index(0, 0)).has_value() &&
                model->deferredValue(model->index(0, 0))->bytes == 8388609);
    openJson();
    QVERIFY(!copy->isEnabled());
    QVERIFY(text->toPlainText().isEmpty());
    QTRY_VERIFY(sheet->findChild<QLabel*>("rowJsonStatus")->text().contains("8 MiB"));
    sheet->reject();
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT zeroblob(4194304) AS payload;");
    run->trigger();
    QTRY_VERIFY(model->rowCount() == 1 && model->deferredValue(model->index(0, 0)).has_value() &&
                model->deferredValue(model->index(0, 0))->bytes == 4194304);
    openJson(true);
    QVERIFY(!sheet->isVisible());
    QTest::qWait(100);
    QVERIFY(text->toPlainText().isEmpty());
    QVERIFY(!copy->isEnabled());
    choscordb::ResultColumn payload{};
    payload.name = "payload";
    QVERIFY(model->setPage(
        {payload}, {{choscordb::DeferredValue{UINT64_MAX, 70000, QStringLiteral("binary")}}}, 0));
    openJson();
    QTRY_VERIFY(sheet->findChild<QLabel*>("rowJsonStatus")
                    ->text()
                    .contains("Could not show the complete JSON"));
    QVERIFY(text->toPlainText().isEmpty());
    QVERIFY(!copy->isEnabled());
    sheet->reject();
    choscordb::ResultColumn invalidText{};
    invalidText.name = "invalid";
    QString unpairedSurrogate;
    unpairedSurrogate.append(QChar(0xd800));
    QVERIFY(
        model->setPage({invalidText, payload},
                       {{unpairedSurrogate,
                         choscordb::DeferredValue{UINT64_MAX, 70000, QStringLiteral("binary")}}},
                       0));
    QTimer::singleShot(0, grid, [&] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        if (!menu) {
            if (auto* popup = QApplication::activePopupWidget())
                popup->close();
            QFAIL("Row context menu did not open");
        }
        auto* action = menuAction(menu, "viewRowJson");
        if (action)
            QTRY_VERIFY(action->isEnabled());
        const bool enabled = action && action->isEnabled();
        menu->close();
        QVERIFY(enabled);
        action->trigger();
    });
    grid->customContextMenuRequested(grid->visualRect(model->index(0, 0)).center());
    QTRY_VERIFY(sheet->isVisible());
    QVERIFY(!copy->isEnabled());
    QVERIFY(text->toPlainText().isEmpty());
    QTRY_VERIFY(sheet->findChild<QLabel*>("rowJsonStatus")
                    ->text()
                    .contains("invalid", Qt::CaseInsensitive));
    sheet->reject();
}

void NavigatorSqlWorkspaceTest::sqlOpensWithEqualEditorAndResults() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* views = window.findChild<QStackedWidget*>("sqlResultViews");
    auto* splitter = qobject_cast<QSplitter*>(views->parentWidget()->parentWidget());
    QVERIFY(splitter);
    QTRY_VERIFY(views->isVisible());
    QCoreApplication::processEvents();
    const auto sizes = splitter->sizes();
    QVERIFY2(qAbs(sizes[0] - sizes[1]) <= 2,
             qPrintable(QString("Editor %1, results %2").arg(sizes[0]).arg(sizes[1])));
}

void NavigatorSqlWorkspaceTest::sqlToolbarInsetsControls() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    QCoreApplication::processEvents();
    auto* toolbar = window.findChild<QWidget*>("queryToolbarContainer");
    auto* selector = window.findChild<QPushButton*>("runStatementButton");
    const auto topLeft = selector->mapTo(toolbar, QPoint());
    QVERIFY(topLeft.x() >= 4);
    QVERIFY(topLeft.y() >= 4);
    QVERIFY(toolbar->height() - topLeft.y() - selector->height() >= 4);
    auto* controls = window.findChild<QToolBar*>("queryToolbar");
    QVERIFY(controls);
    const auto colors = choscordb::design::resolvedThemeForWidget(*controls).colors;
    const auto sample =
        controls->mapTo(&window, QPoint(controls->width() - 70, controls->height() / 2));
    const auto image = window.grab().toImage();
    QCOMPARE(image.pixelColor(sample * image.devicePixelRatio()), colors.base);
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QCOMPARE(toolbar->width(), tabs->width());
    const auto trailing =
        tabs->mapTo(&window, QPoint(tabs->width() - 2,
                                    toolbar->mapTo(tabs, QPoint()).y() + toolbar->height() / 2));
    QCOMPARE(image.pixelColor(trailing * image.devicePixelRatio()), colors.base);
    window.resize(window.width() + 120, window.height());
    QCoreApplication::processEvents();
    QCOMPARE(toolbar->width(), tabs->width());
}

void NavigatorSqlWorkspaceTest::tabContextMenuFollowsCursor() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.move(0, 150);
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    QCoreApplication::processEvents();
    auto* bar = window.findChild<QTabWidget*>("editorTabs")->tabBar();
    const auto point = bar->tabRect(0).center();
    const auto cursor = bar->mapToGlobal(point);
    QContextMenuEvent event(QContextMenuEvent::Mouse, point, cursor);
    QApplication::sendEvent(bar, &event);
    auto* menu = window.findChild<QMenu*>("editorTabContextMenu");
    QVERIFY(menu && menu->isVisible());
    const int margin = choscordb::design::detail::menuShadowMargin();
    const auto menuOrigin = menu->mapToGlobal(QPoint());
    QCOMPARE(menuOrigin.x() + margin, cursor.x());
    const int offsetY = menuOrigin.y() + margin - cursor.y();
    QVERIFY(offsetY >= 0 && offsetY <= menu->height());
}

void NavigatorSqlWorkspaceTest::tabContextMenuClosesRequestedDocuments_data() {
    QTest::addColumn<int>("action");
    QTest::addColumn<QStringList>("remaining");
    QTest::newRow("close") << 0 << QStringList{"first", "third", "fourth"};
    QTest::newRow("others") << 1 << QStringList{"second"};
    QTest::newRow("all") << 2 << QStringList{};
    QTest::newRow("right") << 3 << QStringList{"first", "second"};
}

void NavigatorSqlWorkspaceTest::documentTabsCloseOnMiddleClickAndShowTheFullTitle() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    for (const auto& name : {"first", "second"}) {
        window.findChild<QAction*>("newQuery")->trigger();
        tabs->currentWidget()->setObjectName(name);
    }
    QCoreApplication::processEvents();
    auto* bar = tabs->tabBar();
    const QString title = QStringLiteral("a_very_long_document_title_that_the_tab_bar_cuts.sql");
    tabs->setTabText(0, title);
    const int count = tabs->count();
    const auto tipPosition = bar->tabRect(0).center();
    QHelpEvent tip(QEvent::ToolTip, tipPosition, bar->mapToGlobal(tipPosition));
    QApplication::sendEvent(bar, &tip);
    QCOMPARE(bar->tabToolTip(0), title);
    auto* closing = tabs->widget(tabs->count() - 1);
    QTest::mouseClick(bar, Qt::MiddleButton, Qt::NoModifier, bar->tabRect(count - 1).center());
    QTRY_COMPARE(tabs->count(), count - 1);
    QCOMPARE(tabs->indexOf(closing), -1);
}

void NavigatorSqlWorkspaceTest::objectTabsMarkStagedEditsAndKeepTheMarkVisible() {
    using namespace choscordb;
    MainWindow window;
    window.show();
    auto* workspace = window.findChild<QueryWorkspace*>();
    QSignalSpy connected(workspace, &QueryWorkspace::connectionReady);
    int finished = 0;
    connect(
        workspace->adapter(), &EngineAdapter::eventReady, &window,
        [&](const BridgeEvent& event) {
            if (event.kind == "query_finished")
                ++finished;
        },
        Qt::DirectConnection);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(connected.count(), 1);
    const auto connection = connected.first().first().toULongLong();
    for (const char* sql : {"CREATE TABLE account(id INTEGER PRIMARY KEY, name TEXT)",
                            "INSERT INTO account VALUES (1, 'one')"}) {
        const auto query = workspace->adapter()->execute(connection, sql);
        QVERIFY(query);
        workspace->adapter()->fetchPage(*query);
    }
    QTRY_COMPARE(finished, 2);
    emit window.objectContextSelected(connection, R"(["main","account"])", "main.account", "table");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QCOMPARE(tabs->tabBar()->elideMode(), Qt::ElideMiddle);
    auto* explorer = qobject_cast<ObjectExplorer*>(tabs->currentWidget());
    QVERIFY(explorer);
    const int index = tabs->indexOf(explorer);
    QCOMPARE(tabs->tabText(index), QString("account"));
    auto* grid = explorer->findChild<QTableView*>("objectDataResults");
    auto* model = qobject_cast<ResultTableModel*>(grid->model());
    QTRY_VERIFY(model && model->rowCount() == 1);
    QTRY_VERIFY(explorer->findChild<QPushButton*>("objectDataAddRow")->isEnabled());
    QVERIFY(model->setData(model->index(0, 1), QString("staged")));
    QTRY_COMPARE(tabs->tabText(index), QString("account •"));
    model->discardEdits();
    QTRY_COMPARE(tabs->tabText(index), QString("account"));
}

void NavigatorSqlWorkspaceTest::tabContextMenuClosesRequestedDocuments() {
    QFETCH(int, action);
    QFETCH(QStringList, remaining);
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>();
    QVERIFY(recovery);
    QTRY_VERIFY(recovery->isReady());
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    for (const auto& name : {"first", "second", "third", "fourth"}) {
        window.findChild<QAction*>("newQuery")->trigger();
        tabs->currentWidget()->setObjectName(name);
    }
    QCoreApplication::processEvents();
    auto* active = tabs->currentWidget();
    auto* bar = tabs->tabBar();
    const auto position = bar->tabRect(1).center();
    QContextMenuEvent event(QContextMenuEvent::Mouse, position, bar->mapToGlobal(position));
    QApplication::sendEvent(bar, &event);
    auto* menu = window.findChild<QMenu*>("editorTabContextMenu");
    QVERIFY(menu);
    QVERIFY(menu->isVisible());
    QCOMPARE(tabs->currentWidget(), active);
    QStringList labels;
    for (auto* item : menu->actions())
        labels.append(item->text());
    QCOMPARE(labels, (QStringList{"Close", "Close others", "Close all", "Close tabs to the right",
                                  "", "Switch connection"}));
    menu->actions().at(action)->trigger();
    QStringList actual;
    for (int index = 0; index < tabs->count(); ++index)
        actual.append(tabs->widget(index)->objectName());
    QCOMPARE(actual, remaining);
}

void NavigatorSqlWorkspaceTest::tabContextMenuDisablesEmptyGroupsAndIgnoresEmptySpace() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QCoreApplication::processEvents();
    auto* bar = tabs->tabBar();
    const auto empty = QPoint(bar->width() + 1, bar->tabRect(0).center().y());
    QCOMPARE(bar->tabAt(empty), -1);
    QContextMenuEvent emptyEvent(QContextMenuEvent::Mouse, empty, bar->mapToGlobal(empty));
    QApplication::sendEvent(bar, &emptyEvent);
    QVERIFY(!window.findChild<QMenu*>("editorTabContextMenu"));
    const auto position = bar->tabRect(0).center();
    QContextMenuEvent event(QContextMenuEvent::Mouse, position, bar->mapToGlobal(position));
    QApplication::sendEvent(bar, &event);
    auto* menu = window.findChild<QMenu*>("editorTabContextMenu");
    QVERIFY(menu);
    QCOMPARE(menu->actions().size(), 6);
    QVERIFY(menu->actions().at(0)->isEnabled());
    QVERIFY(!menu->actions().at(1)->isEnabled());
    QVERIFY(menu->actions().at(2)->isEnabled());
    QVERIFY(!menu->actions().at(3)->isEnabled());
    QVERIFY(!menu->actions().at(5)->isEnabled());
}

void NavigatorSqlWorkspaceTest::tabContextMenuStopsBulkCloseWhenDiscardIsCancelled() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    window.findChild<QAction*>("newQuery")->trigger();
    auto* first = tabs->currentWidget();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* draft = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(draft);
    draft->setText("SELECT 'keep this draft';");
    draft->setModified(true);
    QCoreApplication::processEvents();
    auto* bar = tabs->tabBar();
    const auto position = bar->tabRect(0).center();
    QContextMenuEvent event(QContextMenuEvent::Mouse, position, bar->mapToGlobal(position));
    QApplication::sendEvent(bar, &event);
    auto* menu = window.findChild<QMenu*>("editorTabContextMenu");
    QVERIFY(menu);
    bool prompted = false;
    QTimer::singleShot(0, &window, [&] {
        auto* box =
            qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
        QVERIFY(box);
        prompted = true;
        box->button(QMessageBox::Cancel)->click();
    });
    menu->actions().at(2)->trigger();
    QVERIFY(prompted);
    QCOMPARE(tabs->count(), 2);
    QCOMPARE(tabs->widget(0), first);
    QCOMPARE(tabs->widget(1), draft);
    QCOMPARE(draft->text(), QString("SELECT 'keep this draft';"));
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    QApplication::sendEvent(bar, &event);
    menu = window.findChild<QMenu*>("editorTabContextMenu");
    QVERIFY(menu);
    QTimer::singleShot(0, &window, [&] {
        auto* box =
            qobject_cast<QMessageBox*>(choscordb::design::DialogPresentation::activeDialog());
        QVERIFY(box);
        confirmationAction(box)->click();
    });
    menu->actions().at(2)->trigger();
    QCOMPARE(tabs->count(), 0);
}

void NavigatorSqlWorkspaceTest::unusedObjectInspectorDoesNotCoverSidebar() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QCoreApplication::processEvents();
    auto* inspector = window.findChild<choscordb::ObjectExplorer*>();
    QVERIFY(inspector);
    QVERIFY2(!inspector->isVisible(), "Unused inspector covers the sidebar at (0, 0)");
    auto* connections = window.findChild<QPushButton*>("sidebarConnections");
    const auto center = connections->mapTo(&window, connections->rect().center());
    QCOMPARE(window.childAt(center), connections);
}

void NavigatorSqlWorkspaceTest::resultsAutomaticallyShowGridOrFailureMessage() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* views = window.findChild<QStackedWidget*>("sqlResultViews");
    auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
    auto* grid = window.findChild<QTableView*>("queryResults");
    QVERIFY(editor && views && messages && grid);
    QVERIFY(!window.findChild<QComboBox*>("resultViewSelector"));
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(window.findChild<QAction*>("runStatement")->isEnabled());
    editor->setText("SELECT 1 AS value;");
    window.findChild<QAction*>("runStatement")->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QVERIFY(views->currentWidget()->isAncestorOf(grid));
    QVERIFY(!grid->horizontalHeader()->stretchLastSection());
    editor->setText("SELECT * FROM missing_table;");
    window.findChild<QAction*>("runStatement")->trigger();
    QTRY_COMPARE(views->currentWidget(), messages);
    QTRY_VERIFY(messages->toPlainText().contains("missing_table"));
}

void NavigatorSqlWorkspaceTest::capturesSqlAndObjectTabsAtBothWorkspaceWidths() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QVERIFY(qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget()));
    for (const int width : {1280, 960}) {
        window.resize(width, width == 1280 ? 900 : 640);
        QCoreApplication::processEvents();
        QCOMPARE(window.width(), width);
        QVERIFY(window.grab().save(QString("unified-sql-%1.png").arg(width)));
    }
    emit window.objectContextSelected(17, R"(["main","preview"])", "main.preview", "table");
    QVERIFY(qobject_cast<choscordb::ObjectExplorer*>(tabs->currentWidget()));
    QVERIFY(!window.findChild<QToolBar*>()->isVisible());
    for (const int width : {1280, 960}) {
        window.resize(width, width == 1280 ? 900 : 640);
        QCoreApplication::processEvents();
        QCOMPARE(window.width(), width);
        QVERIFY(window.grab().save(QString("unified-object-%1.png").arg(width)));
    }
}

void NavigatorSqlWorkspaceTest::sqlHeaderSitsBetweenWorkspaceTabsAndEditor() {
    choscordb::MainWindow window;
    window.resize(960, 640);
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* toolbar = window.findChild<QToolBar*>();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(toolbar && editor);
    const int tabBottom =
        tabs->tabBar()->mapTo(&window, tabs->tabBar()->tabRect(0).bottomLeft()).y();
    const int headerTop = toolbar->mapTo(&window, QPoint()).y();
    const int editorTop = editor->mapTo(&window, QPoint()).y();
    QVERIFY(headerTop > tabBottom);
    QVERIFY(headerTop + toolbar->height() <= editorTop);
}

void NavigatorSqlWorkspaceTest::workspaceTabsUseContentWidth() {
    choscordb::main_window_detail::WorkspaceTabs standalone;
    auto* sharedAdd = standalone.findChild<choscordb::design::Button*>("addSqlTabButton");
    QVERIFY(sharedAdd);
    QCOMPARE(sharedAdd->parentWidget()->parentWidget(), &standalone);
    QCOMPARE(sharedAdd->variant(), choscordb::design::ButtonVariant::Ghost);
    QCOMPARE(sharedAdd->text(), QString());
    choscordb::MainWindow window;
    window.resize(1280, 800);
    window.show();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* addButton = window.findChild<QPushButton*>("addSqlTabButton");
    QVERIFY(tabs && addButton);
    QCOMPARE(addButton->parentWidget()->parentWidget(), tabs);
    auto* add = window.findChild<QAction*>("newQuery");
    add->trigger();
    QTRY_VERIFY(addButton->isVisible());
    QVERIFY(!tabs->tabBar()->expanding());
    QVERIFY(tabs->tabBar()->tabRect(0).width() < tabs->tabBar()->width() / 2);
    QCoreApplication::processEvents();
    const auto addPosition = [tabs, addButton] { return addButton->mapTo(tabs, QPoint(0, 0)); };
    const auto barRight = [tabs] {
        return tabs->tabBar()->mapTo(tabs, QPoint(tabs->tabBar()->width(), 0)).x();
    };
    QVERIFY(addPosition().x() < barRight());
    QVERIFY(addPosition().x() - tabs->tabBar()->tabRect(0).right() >=
            choscordb::design::spacing(choscordb::design::Spacing::One));
    QVERIFY(addPosition().x() - tabs->tabBar()->tabRect(0).right() <= 6);
    QVERIFY(addPosition().x() + addButton->width() <= tabs->width());
    window.resize(960, 640);
    QCoreApplication::processEvents();
    QVERIFY(addPosition().x() - tabs->tabBar()->tabRect(0).right() <= 6);
    window.resize(1280, 800);
    QCoreApplication::processEvents();
    const auto stripColor = choscordb::design::resolvedThemeForWidget(*tabs).colors.base;
    const auto cornerColor = [tabs, addButton] {
        const auto image = tabs->grab().toImage();
        const auto point = addButton->mapTo(tabs, QPoint(1, addButton->height() / 2));
        return image.pixelColor(point);
    };
    QCOMPARE(cornerColor(), stripColor);
    const auto stripImage = tabs->grab().toImage();
    const auto stripTop = tabs->tabBar()->mapTo(tabs, QPoint(0, 0)).y();
    QVERIFY(tabs->cornerWidget()->height() >= tabs->tabBar()->tabRect(0).height());
    QVERIFY(tabs->cornerWidget()->mapTo(tabs, QPoint()).y() <= stripTop + 1);
    QCOMPARE(stripImage.pixelColor(tabs->width() - 2, stripTop + 2), stripColor);
    QCOMPARE(stripImage.pixelColor(tabs->width() - 2,
                                   stripTop + tabs->tabBar()->tabRect(0).height() - 3),
             stripColor);
    const int headerY = stripTop + tabs->tabBar()->height() - 10;
    QCOMPARE(stripImage.pixelColor(tabs->width() - 2, headerY),
             stripImage.pixelColor(barRight() - 2, headerY));
    for (int index = 0; index < 20; ++index)
        add->trigger();
    QCoreApplication::processEvents();
    QVERIFY(addButton->isVisible());
    QVERIFY(addPosition().x() >=
            tabs->tabBar()->mapTo(tabs, QPoint(tabs->tabBar()->width(), 0)).x());
    QVERIFY(addPosition().x() -
                tabs->tabBar()->mapTo(tabs, QPoint(tabs->tabBar()->width(), 0)).x() >=
            choscordb::design::spacing(choscordb::design::Spacing::One));
    QVERIFY(tabs->width() - (addPosition().x() + addButton->width()) <= 2);
    QVERIFY(addPosition().x() + addButton->width() <= tabs->width());
    QCOMPARE(cornerColor(), stripColor);
    const int previousCount = tabs->count();
    QTest::mouseClick(addButton, Qt::LeftButton);
    QCOMPARE(tabs->count(), previousCount + 1);
    while (tabs->count() > 1)
        tabs->removeTab(tabs->count() - 1);
    QCoreApplication::processEvents();
    QVERIFY(addPosition().x() - tabs->tabBar()->tabRect(0).right() <= 14);
}

void NavigatorSqlWorkspaceTest::sidebarPanelsSwitchWithoutChangingTheSqlTarget() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    const auto target = editor->connectionTarget();
    auto* panels = window.findChild<QStackedWidget*>("sidebarPanels");
    auto* saved = window.findChild<QPushButton*>("sidebarSaved");
    auto* history = window.findChild<QPushButton*>("sidebarHistory");
    auto* connections = window.findChild<QPushButton*>("sidebarConnections");
    QVERIFY(panels && saved && history && connections);
    QCoreApplication::processEvents();
    QVERIFY(connections->width() > connections->height());
    QVERIFY(qAbs(connections->width() - saved->width()) <= 1);
    QVERIFY(qAbs(saved->width() - history->width()) <= 1);
    QCOMPARE(panels->currentIndex(), 0);
    saved->click();
    QCOMPARE(panels->currentIndex(), 1);
    history->click();
    QCOMPARE(panels->currentIndex(), 2);
    connections->click();
    QCOMPARE(panels->currentIndex(), 0);
    QCOMPARE(editor->connectionTarget(), target);
    QCOMPARE(tabs->currentWidget(), editor);
}

void NavigatorSqlWorkspaceTest::historySearchAppliesToRefreshedFullSql() {
    choscordb::MainWindow window;
    window.show();
    if (auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>())
        QTRY_VERIFY(recovery->isReady());
    auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
    QSignalSpy listed(adapter, &choscordb::EngineAdapter::historyListed);
    auto* loading = window.findChild<QWidget*>("sidebarHistorySection")
                        ->findChild<choscordb::design::Spinner*>("sidebarSectionBusy");
    QVERIFY(loading && loading->isHidden());
    window.findChild<QPushButton*>("sidebarHistory")->click();
    QVERIFY(!loading->isHidden());
    QCOMPARE(loading->accessibleName(), QString::fromUtf8("Loading query history…"));
    QVERIFY(window.findChild<QLabel*>("sidebarHistoryStatus")->isHidden());
    QTRY_VERIFY(!listed.isEmpty());
    QTRY_VERIFY(loading->isHidden());
    const auto token = listed.last().at(0).toULongLong();
    auto* search = window.findChild<QLineEdit*>("sidebarHistorySearch");
    auto* list = window.findChild<QListWidget*>("sidebarHistoryItems");
    QVERIFY(search && list);
    search->setText("needle");
    choscordb::SavedHistoryEntry matching, other;
    matching.id = "matching";
    matching.sql = QString(110, ' ') + "SELECT 'NEEDLE';";
    other.id = "other";
    other.sql = QString(110, ' ') + "SELECT 'other';";
    emit adapter->historyListed(token, {matching, other});
    QCOMPARE(list->count(), 2);
    QVERIFY(!list->item(0)->text().contains("NEEDLE"));
    QVERIFY(!list->item(0)->isHidden());
    QVERIFY(list->item(1)->isHidden());
    emit adapter->historyListed(token, {other});
    QCOMPARE(list->count(), 1);
    QVERIFY(list->item(0)->isHidden());
    search->clear();
    QVERIFY(!list->item(0)->isHidden());
    QList<choscordb::SavedHistoryEntry> entries;
    for (int row = 0; row < 80; ++row) {
        choscordb::SavedHistoryEntry entry;
        entry.id = QString("entry-%1").arg(row);
        entry.sql = QString("SELECT %1;").arg(row);
        entries.append(entry);
    }
    emit adapter->historyListed(token, entries);
    list->doItemsLayout();
    list->setCurrentRow(60);
    list->scrollToItem(list->item(60), QAbstractItemView::PositionAtTop);
    const int scrolled = list->verticalScrollBar()->value();
    QVERIFY(scrolled > 0);
    emit adapter->historyListed(token, entries);
    QCOMPARE(list->currentRow(), 60);
    QCOMPARE(list->verticalScrollBar()->value(), scrolled);
    window.findChild<QPushButton*>("sidebarConnections")->click();
    window.findChild<QPushButton*>("sidebarHistory")->click();
    QCOMPARE(list->count(), 80);
}

void NavigatorSqlWorkspaceTest::historySidebarFormatsSqlAndShowsEntryDetails() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
    QSignalSpy listed(adapter, &choscordb::EngineAdapter::historyListed);
    window.findChild<QPushButton*>("sidebarHistory")->click();
    QTRY_VERIFY(!listed.isEmpty());
    QTRY_VERIFY(window.findChild<QLabel*>("sidebarHistoryStatus")->text() !=
                QString::fromUtf8("Loading query history…"));
    const auto token = listed.last().at(0).toULongLong();
    auto* list = window.findChild<QListWidget*>("sidebarHistoryItems");
    QVERIFY(list);
    choscordb::SavedHistoryEntry entry;
    entry.id = "formatted-history";
    entry.sql = "select name, 'from here' from customers where id=6;";
    entry.timestamp = 1'700'000'000;
    entry.status = "failed";
    emit adapter->historyListed(token, {entry});
    QCOMPARE(list->count(), 1);
    QVERIFY(dynamic_cast<choscordb::design::RecentHistoryRowDelegate*>(list->itemDelegate()));
    QCOMPARE(list->item(0)->data(choscordb::design::RecentHistoryRowDelegate::SqlRole).toString(),
             QString("SELECT name, 'from here'\nFROM customers\nWHERE id=6;"));
    QCOMPARE(
        list->item(0)->data(choscordb::design::RecentHistoryRowDelegate::ConnectionRole).toString(),
        QString("Unsaved connection"));
    QCOMPARE(
        list->item(0)->data(choscordb::design::RecentHistoryRowDelegate::StatusRole).toString(),
        QString("failed"));
    QVERIFY(!list->item(0)
                 ->data(choscordb::design::RecentHistoryRowDelegate::WhenRole)
                 .toString()
                 .isEmpty());
    const auto displayed = list->item(0)->text();
    QVERIFY2(displayed.contains("SELECT name, 'from here'\nFROM customers\nWHERE id=6;"),
             qPrintable(displayed));
    QVERIFY(displayed.contains("Unsaved connection"));
    QVERIFY(displayed.contains("failed"));
    QVERIFY(list->item(0)->toolTip().contains("WHERE id=6;"));
    const QVariant historyData = list->item(0)->data(Qt::UserRole);
    QCOMPARE(historyData.value<choscordb::SavedHistoryEntry>().sql, entry.sql);
    entry.sql = "select '-- from' as note /* where */ from logs;";
    emit adapter->historyListed(token, {entry});
    QCOMPARE(list->count(), 1);
    const auto withComments = list->item(0)->text();
    QVERIFY2(withComments.contains("SELECT '-- from' AS note /* where */\nFROM logs;"),
             qPrintable(withComments));
    entry.sql = "select $tag$from -- where$tag$ as note from logs;";
    emit adapter->historyListed(token, {entry});
    QCOMPARE(list->count(), 1);
    const auto withDollarString = list->item(0)->text();
    QVERIFY2(withDollarString.contains("SELECT $tag$from -- where$tag$ AS note\nFROM logs;"),
             qPrintable(withDollarString));
    entry.sql = "select $$where from$$ as note from logs;";
    emit adapter->historyListed(token, {entry});
    QCOMPARE(list->count(), 1);
    QVERIFY(list->item(0)->text().contains("SELECT $$where from$$ AS note\nFROM logs;"));
    entry.sql = "select $tag$from " + QString(120, 'x') + "$tag$ from logs;";
    emit adapter->historyListed(token, {entry});
    QCOMPARE(list->count(), 1);
    const auto clippedDollarString =
        list->item(0)->data(choscordb::design::RecentHistoryRowDelegate::SqlRole).toString();
    QVERIFY2(clippedDollarString.startsWith("SELECT $tag$from "), qPrintable(clippedDollarString));
}

void NavigatorSqlWorkspaceTest::historySidebarReusesRecordIdAndKeepsDistinctIdenticalSql() {
    choscordb::MainWindow window;
    window.show();
    if (auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>())
        QTRY_VERIFY(recovery->isReady());
    window.findChild<QPushButton*>("sidebarHistory")->click();
    auto* list = window.findChild<QListWidget*>("sidebarHistoryItems");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QVERIFY(list && tabs);
    QTRY_VERIFY(window.findChild<QWidget*>("sidebarHistorySection")
                    ->findChild<choscordb::design::Spinner*>("sidebarSectionBusy")
                    ->isHidden());
    choscordb::SavedHistoryEntry first, second;
    first.id = "history-one";
    first.sql = "SELECT 17;";
    first.profileId = "missing-profile";
    second = first;
    second.id = "history-two";
    auto* firstItem = new QListWidgetItem("First", list);
    firstItem->setData(Qt::UserRole, QVariant::fromValue(first));
    auto* secondItem = new QListWidgetItem("Second", list);
    secondItem->setData(Qt::UserRole, QVariant::fromValue(second));
    auto* search = window.findChild<QLineEdit*>("sidebarHistorySearch");
    QVERIFY(search);
    search->setText("FIRST");
    QTRY_VERIFY(secondItem->isHidden());
    QVERIFY(!firstItem->isHidden());
    search->setText("select 17");
    QTRY_VERIFY(!secondItem->isHidden());
    QVERIFY(!firstItem->isHidden());
    search->setText("no such query");
    QTRY_VERIFY(firstItem->isHidden());
    QVERIFY(secondItem->isHidden());
    search->clear();
    QVERIFY(!secondItem->isHidden());
    QMetaObject::invokeMethod(list, "itemClicked", Q_ARG(QListWidgetItem*, firstItem));
    QCOMPARE(tabs->count(), 1);
    auto* firstEditor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(firstEditor);
    QCOMPARE(firstEditor->connectionTarget(), std::optional<quint64>{});
    firstEditor->setText("edited history");
    QMetaObject::invokeMethod(list, "itemClicked", Q_ARG(QListWidgetItem*, firstItem));
    QCOMPARE(tabs->count(), 1);
    QCOMPARE(firstEditor->text(), QString("edited history"));
    QMetaObject::invokeMethod(list, "itemClicked", Q_ARG(QListWidgetItem*, secondItem));
    QCOMPARE(tabs->count(), 2);
    auto* secondEditor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(secondEditor && secondEditor != firstEditor);
    QCOMPARE(secondEditor->text(), QString("SELECT 17;"));
    firstEditor->setModified(false);
    QMetaObject::invokeMethod(tabs, "tabCloseRequested", Q_ARG(int, 0));
    QCOMPARE(tabs->count(), 1);
    QMetaObject::invokeMethod(list, "itemClicked", Q_ARG(QListWidgetItem*, firstItem));
    QCOMPARE(tabs->count(), 2);
    auto* reopened = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(reopened && reopened != firstEditor);
    QCOMPARE(reopened->text(), QString("SELECT 17;"));
}

void NavigatorSqlWorkspaceTest::historyNavigationStaysInSidebar() {
    choscordb::MainWindow window;
    window.show();
    auto* panels = window.findChild<QStackedWidget*>("sidebarPanels");
    auto* screens = window.findChild<QStackedWidget*>("centralScreens");
    QVERIFY(panels && screens);
    auto* connections = window.findChild<QPushButton*>("sidebarConnections");
    auto* saved = window.findChild<QPushButton*>("sidebarSaved");
    auto* history = window.findChild<QPushButton*>("sidebarHistory");
    QVERIFY(connections && saved && history);
    QVERIFY(qAbs(connections->width() - saved->width()) <= 1);
    QVERIFY(qAbs(saved->width() - history->width()) <= 1);
    window.findChild<QAction*>("showHistory")->trigger();
    QCOMPARE(panels->currentIndex(), 2);
    QVERIFY(history->isChecked());
    QCOMPARE(screens->currentWidget()->objectName(), QString("startScreen"));
    QVERIFY(!window.findChild<QPushButton*>("sidebarFullHistory"));
    window.activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(&window));
    connections->click();
    connections->setFocus();
    QTest::keyClick(connections, Qt::Key_Right);
    QCOMPARE(panels->currentIndex(), 1);
    QVERIFY(saved->isChecked() && saved->hasFocus());
    QTest::keyClick(saved, Qt::Key_Right);
    QCOMPARE(panels->currentIndex(), 2);
    QTest::keyClick(history, Qt::Key_Right);
    QCOMPARE(panels->currentIndex(), 0);
    QVERIFY(connections->hasFocus());
    QTest::keyClick(connections, Qt::Key_Left);
    QCOMPARE(panels->currentIndex(), 2);
    QVERIFY(history->isChecked() && history->hasFocus());
}

int main(int argc, char** argv) {
    return runShardedTests<NavigatorSqlWorkspaceTest>(argc, argv);
}
