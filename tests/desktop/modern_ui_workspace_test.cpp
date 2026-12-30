#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/button/button.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/menu/menu.h"
#include "design_system/status_line/status_line.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "main_window_ready.h"
#include "models/navigator_model.h"
#include "modern_ui_test.h"
#include "screen_state_checks.h"
#include "tools/preview/preview_window.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractButton>
#include <QAction>
#include <QClipboard>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QCursor>
#include <QDialog>
#include <QDir>
#include <QDockWidget>
#include <QFile>
#include <QGuiApplication>
#include <QHeaderView>
#include <QIcon>
#include <QItemSelectionModel>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLayout>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollBar>
#include <QSignalSpy>
#include <QSortFilterProxyModel>
#include <QSplitter>
#include <QStackedWidget>
#include <QStyle>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTest>
#include <QTimer>
#include <QToolBar>
#include <QToolButton>
#include <QTreeView>
#include <QTreeWidget>
#include <QVBoxLayout>
#include <QWidgetAction>
#include <Qsci/qscilexersql.h>
#include <Qsci/qsciscintilla.h>

void ModernUiTest::newLayoutUsesReferenceProportionsAndPreservesSavedPlacement() {
    QTemporaryDir directory;
    const auto path = directory.filePath("layout.sqlite");
    {
        choscordb::MainWindow window(nullptr, path);
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        QTRY_VERIFY(appearance->isReady());
        QCOMPARE(appearance->persisted().navigatorWidth, quint32(260));
        QCOMPARE(appearance->persisted().editorResultsSplit, quint16(500));
    }
    {
        choscordb::EngineAdapter adapter(nullptr, path);
        QSignalSpy loaded(&adapter, &choscordb::EngineAdapter::appearanceLayoutReady);
        choscordb::AppearanceLayout saved;
        saved.navigatorWidth = 312;
        saved.editorResultsSplit = 610;
        saved.width = 1180;
        saved.height = 780;
        QVERIFY(adapter.setAppearanceLayout(saved, 41));
        QTRY_COMPARE(loaded.count(), 1);
    }
    choscordb::MainWindow restored(nullptr, path);
    restored.show();
    auto* appearance = restored.findChild<choscordb::AppearanceController*>();
    QTRY_VERIFY(appearance->isReady());
    QCOMPARE(appearance->persisted().navigatorWidth, quint32(312));
    QCOMPARE(appearance->persisted().editorResultsSplit, quint16(610));
    QCOMPARE(restored.size(), QSize(1180, 780));
    restored.resize(960, 640);
    QTRY_COMPARE(restored.findChild<QDockWidget*>("navigator")->width(), 312);
    appearance->resetLayout();
    QTRY_COMPARE(appearance->persisted().navigatorWidth, quint32(260));
    QTRY_COMPARE(appearance->persisted().editorResultsSplit, quint16(500));
    QSignalSpy saved(appearance, &choscordb::AppearanceController::saveFinished);
    appearance->stageReset();
    appearance->applyPreview();
    QTRY_COMPARE(saved.count(), 1);
    QVERIFY(saved.first().first().toBool());
    QCOMPARE(appearance->persisted().navigatorWidth, quint32(260));
    QCOMPARE(appearance->persisted().editorResultsSplit, quint16(500));
}

void ModernUiTest::centralScreensPreserveDraftsAndLastCloseReturnsToStart() {
    choscordb::MainWindow window;
    window.resize(960, 640);
    window.show();
    auto* screens = window.findChild<QStackedWidget*>("centralScreens");
    QVERIFY(screens);
    QCOMPARE(screens->currentWidget()->objectName(), QString("startScreen"));
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QCOMPARE(tabs->count(), 0);
    window.findChild<QAction*>("showSql")->trigger();
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    editor->setText("-- retained draft");
    window.findChild<QAction*>("showHistory")->trigger();
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    QCOMPARE(window.findChild<QStackedWidget*>("sidebarPanels")->currentIndex(), 2);
    window.findChild<QAction*>("showStart")->trigger();
    QCOMPARE(screens->currentWidget()->objectName(), QString("startScreen"));
    QCOMPARE(tabs->count(), 1);
    QCOMPARE(editor->text(), QString("-- retained draft"));
    window.findChild<QAction*>("showSql")->trigger();
    QCOMPARE(tabs->currentWidget(), editor);
    QCOMPARE(editor->text(), QString("-- retained draft"));
    editor->setModified(false);
    while (tabs->count())
        tabs->tabCloseRequested(0);
    QCOMPARE(screens->currentWidget()->objectName(), QString("startScreen"));
    QCOMPARE(tabs->count(), 0);
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    QCOMPARE(tabs->count(), 1);
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    auto* sidebar = window.findChild<QDockWidget*>("navigator");
    QVERIFY(sidebar->isVisible());
    QCOMPARE(sidebar->features(), QDockWidget::NoDockWidgetFeatures);
}

void ModernUiTest::startListsRealSavedProfilesAndConnectsWithoutExecuting() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    QVERIFY(profiles);
    choscordb::SavedProfile profile;
    profile.id = "start-sqlite";
    profile.name = "Start SQLite";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 991);
    QTRY_COMPARE(profiles->count(), 1);
    QCOMPARE(profiles->connectionItem(0)->text(0), QString("Start SQLite"));
    const auto rowHeight = profiles->visualItemRect(profiles->connectionItem(0)).height();
    QCOMPARE(rowHeight, choscordb::design::dimension(choscordb::design::Dimension::Row));
    QVERIFY(profiles->height() < 100);
    QCOMPARE(profiles->profile(*profiles->connectionItem(0)).driver, QString("sqlite"));
    int queued = 0;
    connect(
        workspace->adapter(), &choscordb::EngineAdapter::eventReady, &window,
        [&](const choscordb::BridgeEvent& event) {
            if (QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size())) ==
                    "query_state" &&
                event.query_state == choscordb::QueryStateDto::Queued)
                ++queued;
        },
        Qt::DirectConnection);
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                      profiles->visualItemRect(profiles->connectionItem(0)).center());
    QTRY_COMPARE(connected.count(), 1);
    auto* screens = window.findChild<QStackedWidget*>("centralScreens");
    QCOMPARE(screens->currentWidget()->objectName(), QString("startScreen"));
    QCOMPARE(queued, 0);
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    editor->setText("SELECT 73");
    auto* run = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(run->isEnabled());
    run->trigger();
    QTRY_COMPARE(queued, 1);
}

void ModernUiTest::appearanceSaveDuringLayoutWriteReturnsRetryAndKeepsPreview() {
    choscordb::MainWindow window;
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    QTRY_VERIFY(appearance->isReady());
    QSignalSpy layoutSaved(window.findChild<choscordb::QueryWorkspace*>()->adapter(),
                           &choscordb::EngineAdapter::appearanceLayoutReady);
    appearance->resetLayout();
    QVERIFY(appearance->preview("dark"));
    QSignalSpy saved(appearance, &choscordb::AppearanceController::saveFinished);
    appearance->applyPreview();
    QCOMPARE(saved.count(), 1);
    QVERIFY(!saved.first().first().toBool());
    QVERIFY(saved.first().at(1).toString().contains("retry", Qt::CaseInsensitive));
    QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
    QTRY_COMPARE(layoutSaved.count(), 1);
    QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
    appearance->applyPreview();
    QTRY_COMPARE(saved.count(), 2);
    QVERIFY(saved.last().first().toBool());
}

void ModernUiTest::activeWorkKeepsSqlVisibleAndRejectsPreferences() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* run = window.findChild<QAction*>("runStatement");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(run->isEnabled());
    editor->setText("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE "
                    "x<100000000) SELECT sum(x) FROM n");
    run->trigger();
    auto* screens = window.findChild<QStackedWidget*>("centralScreens");
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    window.findChild<QAction*>("preferences")->trigger();
    QVERIFY(!window.findChild<QDialog*>("preferencesDialog"));
    for (const auto* route : {"showStart", "showHistory", "showObjects"}) {
        window.findChild<QAction*>(route)->trigger();
        QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    }
    auto* cancel = window.findChild<QPushButton*>("cancelQueryButton");
    QVERIFY(cancel);
    QVERIFY(cancel->isHidden());
    auto* overflow = window.findChild<QToolButton*>("queryToolbarOverflow");
    QVERIFY(!overflow);
    auto* cancelAction = window.findChild<QAction*>("command_cancel_query");
    QVERIFY(cancelAction);
    QCOMPARE(cancelAction->text(), QString("Stop"));
    QVERIFY(cancelAction->isEnabled());
    cancelAction->trigger();
    QTRY_VERIFY(run->isEnabled());
    window.findChild<QAction*>("showHistory")->trigger();
    QCOMPARE(screens->currentWidget()->objectName(), QString("sqlScreen"));
    QCOMPARE(window.findChild<QStackedWidget*>("sidebarPanels")->currentIndex(), 2);
}

void ModernUiTest::sqlCompositionKeepsTabsFirstAndPinsResultActions() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.resize(960, 640);
    QCOMPARE(window.size(), QSize(960, 640));
    window.findChild<QAction*>("showSql")->trigger();
    QCoreApplication::processEvents();
    auto* sql = window.findChild<QWidget*>("sqlScreen");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* toolbar = window.findChild<QToolBar*>();
    auto* grid = window.findChild<QTableView*>("queryResults");
    auto* exportButton = window.findChild<QPushButton*>("exportResult");
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    auto* run = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    editor->setText("SELECT 1");
    run->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QTRY_VERIFY(grid->isVisible());
    QVERIFY(tabs->mapTo(sql, QPoint()).y() < toolbar->mapTo(sql, QPoint()).y());
    QVERIFY(toolbar->mapTo(sql, toolbar->rect().bottomLeft()).y() <=
            grid->mapTo(sql, QPoint()).y());
    QCOMPARE(grid->mapTo(sql, QPoint()).x(), 0);
    QCOMPARE(tabs->tabBar()->tabRect(0).height(),
             choscordb::design::dimension(choscordb::design::Dimension::DocumentTab));
    QVERIFY(tabs->tabBar()->height() > tabs->tabBar()->tabRect(0).height());
    QVERIFY(!tabs->tabIcon(0).isNull());
    QCOMPARE(grid->verticalHeader()->defaultSectionSize(), 32);
    QCOMPARE(grid->horizontalHeader()->height(), 36);
    QVERIFY(grid->showGrid() == false);
    QVERIFY(!grid->wordWrap());
    QVERIFY(!grid->horizontalHeader()->stretchLastSection());
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    QVERIFY(footer);
    QVERIFY(footer->mapTo(sql, QPoint()).y() > grid->mapTo(sql, grid->rect().bottomLeft()).y());
    QVERIFY(exportButton->isVisible());
    QVERIFY(sql->rect().contains(QRect(exportButton->mapTo(sql, QPoint()), exportButton->size())));
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT * FROM missing_table;");
    run->trigger();
    auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
    QTRY_VERIFY(messages->isVisible());
    QTRY_VERIFY(messages->toPlainText().contains("missing_table"));
    QVERIFY(footer->isVisible());
    QVERIFY(!exportButton->isVisible());
    QTRY_VERIFY(run->isEnabled());
    editor->setText("SELECT 1;");
    run->trigger();
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QTRY_VERIFY(grid->isVisible());
    QVERIFY(!messages->isVisible());
    QVERIFY(footer->isVisible());
}

void ModernUiTest::viewMenuHidesAndShowsTheSidebar() {
    choscordb::MainWindow window;
    window.resize(960, 640);
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* navigator = window.findChild<QDockWidget*>("navigator");
    auto* toggle = window.findChild<QAction*>("toggleSidebar");
    QVERIFY(navigator && toggle);
    QCOMPARE(toggle->text(), QString("Show sidebar"));
    QVERIFY(toggle->isCheckable());
    QCOMPARE(toggle->shortcut(), QKeySequence("Ctrl+B"));
    QVERIFY(toggle->isChecked());
    QVERIFY(navigator->isVisible());
    auto* screens = window.findChild<QStackedWidget*>("centralScreens");
    const int widthWithSidebar = screens->width();
    toggle->trigger();
    QVERIFY(!navigator->isVisible());
    QVERIFY(!toggle->isChecked());
    QTRY_VERIFY(screens->width() > widthWithSidebar);
    toggle->trigger();
    QVERIFY(navigator->isVisible());
    QVERIFY(toggle->isChecked());
}

void ModernUiTest::sqlEditorContextMenuShowsQueryEditAndSearchCommands() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    QVERIFY(editor);
    QStringList labels;
    QTimer::singleShot(0, editor, [&labels] {
        auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
        if (!menu)
            return;
        for (auto* action : menu->actions())
            labels.append(action->isSeparator() ? QString("|") : action->text());
        menu->close();
    });
    const QPoint position(20, 20);
    QContextMenuEvent event(QContextMenuEvent::Mouse, position,
                            editor->viewport()->mapToGlobal(position));
    QApplication::sendEvent(editor->viewport(), &event);
    QCOMPARE(labels, (QStringList{"Run", "Run all", "|", "Undo", "Redo", "|", "Cut", "Copy",
                                  "Paste", "|", "Find…", "Replace…", "Complete SQL"}));
}

void ModernUiTest::sidebarListsHaveContextMenus() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("settings.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* history = window.findChild<QListWidget*>("sidebarHistoryItems");
    auto* saved = window.findChild<QTreeWidget*>("sidebarSavedFiles");
    QVERIFY(history && saved);
    const auto menuLabels = [](QAbstractItemView* view, const QPoint& point, const QString& copy) {
        QStringList labels;
        QTimer::singleShot(0, view, [&labels, copy] {
            auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
            if (!menu)
                return;
            QAction* copyAction = nullptr;
            for (auto* action : menu->actions()) {
                labels.append(action->text());
                if (action->text() == copy)
                    copyAction = action;
            }
            menu->close();
            if (copyAction)
                copyAction->trigger();
        });
        QContextMenuEvent event(QContextMenuEvent::Mouse, point,
                                view->viewport()->mapToGlobal(point));
        QApplication::sendEvent(view->viewport(), &event);
        return labels;
    };
    window.findChild<QPushButton*>("sidebarHistory")->click();
    QTRY_VERIFY(window.findChild<QLabel*>("sidebarHistoryStatus")->isVisible());
    choscordb::SavedHistoryEntry entry;
    entry.id = "menu-entry";
    entry.sql = "SELECT 42";
    auto* historyItem = new QListWidgetItem("SELECT 42", history);
    historyItem->setData(Qt::UserRole, QVariant::fromValue(entry));
    QCOMPARE(menuLabels(history, history->visualItemRect(historyItem).center(), "Copy SQL"),
             (QStringList{"Open in a new query", "Copy SQL"}));
    QCOMPARE(QGuiApplication::clipboard()->text(), QString("SELECT 42"));
    window.findChild<QPushButton*>("sidebarSaved")->click();
    QTRY_VERIFY(window.findChild<QLabel*>("sidebarSavedStatus")->isVisible() ||
                saved->topLevelItemCount() > 0);
    auto* savedItem = new QTreeWidgetItem(saved, {"report.sql"});
    savedItem->setData(0, Qt::UserRole, QStringLiteral("reports/report.sql"));
    QCOMPARE(menuLabels(saved, saved->visualItemRect(savedItem).center(), "Copy path"),
             (QStringList{"Open", "Copy path", QString::fromUtf8("Set keyword\u2026"), QString(),
                          "Sort by name", "Sort by date modified"}));
    QCOMPARE(QGuiApplication::clipboard()->text(), QString("reports/report.sql"));
}

void ModernUiTest::workspaceHasNoOnboardingActionStrip() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("showSql")->trigger();
    QVERIFY(!window.findChild<QWidget*>("emptyWorkspaceActions"));
}

void ModernUiTest::liveAppearanceReachesAlreadyOpenConnectionPanelAndMenu() {
    choscordb::MainWindow window;
    window.show();
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    QTRY_VERIFY(appearance->isReady());
    QSignalSpy saved(appearance, &choscordb::AppearanceController::saveFinished);
    QVERIFY(appearance->preview("light"));
    appearance->applyPreview();
    QTRY_COMPARE(saved.count(), 1);
    QVERIFY(saved.at(0).at(0).toBool());
    const auto ownerSize = window.size();
    window.findChild<QPushButton*>("navigatorAddConnection")->click();
    auto* profile = window.findChild<choscordb::ProfileDialog*>();
    QVERIFY(profile);
    QTRY_VERIFY(profile->findChild<QPushButton*>("profileSave")->isEnabled());
    QVERIFY(profile->isVisible());
    QVERIFY(!profile->isWindow());
    QCOMPARE(profile->window(), &window);
    QCOMPARE(window.size(), ownerSize);
    QVERIFY(window.rect().contains(QRect(profile->mapTo(&window, QPoint()), profile->size())));
    const auto capture = [&](const QString& name) {
        const auto directory = qEnvironmentVariable("CHOSCORDB_TEST_CAPTURE_DIR");
        if (!directory.isEmpty()) {
            QVERIFY(QDir().mkpath(directory));
            QVERIFY(window.grab().save(QDir(directory).filePath(name)));
        }
    };
    capture("connection-overlay-light.png");
    QCOMPARE(choscordb::design::DialogPresentation::activeDialog(), profile);
    QMenu menu(profile);
    menu.addAction("Synthetic action");
    QTRY_VERIFY(profile->isActiveWindow());
    menu.popup(profile->mapToGlobal(QPoint(100, 100)));
    QTRY_VERIFY(menu.isVisible());
    QCoreApplication::processEvents();
    auto surface = [profile] {
        return profile->grab().toImage().pixelColor(profile->width() - 8, profile->height() / 2);
    };
    QCOMPARE(surface(), QColor("#ffffff"));
    QVERIFY(appearance->preview("dark"));
    QCoreApplication::processEvents();
    QCOMPARE(surface(), QColor("#0f0f0f"));
    QCOMPARE(menu.palette().color(QPalette::Window), QColor("#0f0f0f"));
    QVERIFY(profile->isVisible());
    QVERIFY(menu.isVisible());
    appearance->cancelPreview();
    QCoreApplication::processEvents();
    QCOMPARE(surface(), QColor("#ffffff"));
    QCOMPARE(menu.palette().color(QPalette::Window), QColor("#ffffff"));
    QVERIFY(appearance->preview("dark"));
    appearance->applyPreview();
    QTRY_COMPARE(saved.count(), 2);
    QVERIFY(saved.at(1).at(0).toBool());
    QCOMPARE(surface(), QColor("#0f0f0f"));
    menu.hide();
    capture("connection-overlay-dark.png");
    profile->reject();
}

void ModernUiTest::minimumWorkspaceKeepsQueryControlsInsideTheWindow() {
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("showSql")->trigger();
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    QTRY_VERIFY(appearance->isReady());
    QVERIFY(appearance->preview("dark"));
    window.resize(960, 640);
    window.show();
    QCoreApplication::processEvents();
    auto* toolbar = window.findChild<QToolBar*>();
    QVERIFY(toolbar);
    toolbar->layout()->invalidate();
    toolbar->layout()->activate();
    QCoreApplication::processEvents();
    const auto rendered = window.grab();
    QVERIFY(!rendered.isNull());
    auto* select = window.findChild<QPushButton*>("runStatementButton");
    QVERIFY(select->isVisible());
    QVERIFY(!select->visibleRegion().isEmpty());
    QVERIFY(window.rect().contains(QRect(select->mapTo(&window, QPoint()), select->size())));
    auto* settings = window.findChild<QPushButton*>("queryOptionsButton");
    QVERIFY(settings);
    QVERIFY(settings->isVisible());
    QVERIFY(!settings->visibleRegion().isEmpty());
    QVERIFY(window.rect().contains(QRect(settings->mapTo(&window, QPoint()), settings->size())));
}

void ModernUiTest::workspaceUsesApprovedButtonGeometryAndIcons() {
    choscordb::MainWindow window;
    window.show();
    const QStringList iconNames{"navigatorAddConnection", "navigatorRefresh"};
    for (const auto& name : iconNames) {
        auto* button = window.findChild<QPushButton*>(name);
        QVERIFY(button);
        QVERIFY2(qobject_cast<choscordb::design::Button*>(button), qPrintable(name));
        QVERIFY(button->text().isEmpty());
        QVERIFY(!button->icon().isNull());
        QCOMPARE(button->sizeHint(), QSize(26, 26));
    }
    QVERIFY(!window.findChild<QPushButton*>("navigatorDisconnect"));
    const QList<QPair<QString, int>> actions{
        {"previousPage", 26}, {"nextPage", 26}, {"exportResult", 26}};
    for (const auto& [name, height] : actions) {
        auto* button = window.findChild<QPushButton*>(name);
        QVERIFY(button);
        QVERIFY2(qobject_cast<choscordb::design::Button*>(button), qPrintable(name));
        QCOMPARE(button->sizeHint().height(), height);
    }
    auto* previous = window.findChild<QPushButton*>("previousPage");
    auto* next = window.findChild<QPushButton*>("nextPage");
    QVERIFY(!previous->icon().isNull());
    QVERIFY(!next->icon().isNull());
    QVERIFY(!previous->isEnabled());
    QVERIFY(!next->isEnabled());
}

void ModernUiTest::developmentMenuOpensIndependentPreview() {
    choscordb::MainWindow window;
    auto* action = window.findChild<QAction*>("openDesignSystemPreview");
    QVERIFY(action);
    const auto theme = window.findChild<choscordb::design::ThemeManager*>()->resolvedTheme();
    action->trigger();
    auto* preview = window.findChild<choscordb::design::PreviewWindow*>();
    QVERIFY(preview);
    QVERIFY(preview->isVisible());
    QVERIFY(!preview->isModal());
    QCOMPARE(window.findChild<choscordb::design::ThemeManager*>()->resolvedTheme(), theme);
    preview->close();
}

void ModernUiTest::workspaceProvidesDiscoverableModernControls() {
    choscordb::MainWindow window;
    window.resize(1000, 700);
    window.show();
    QTRY_VERIFY(mainWindowReady(window));

    auto* navigatorTitle = window.findChild<QLabel*>("navigatorTitle");
    auto* addConnection = window.findChild<QPushButton*>("navigatorAddConnection");
    auto* summary = window.findChild<QLabel*>("executionSummary");
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    auto* resetLayout = window.findChild<QAction*>("resetLayout");

    QVERIFY(navigatorTitle);
    QCOMPARE(navigatorTitle->text(), QString("Connections"));
    QVERIFY(addConnection);
    QVERIFY(!addConnection->accessibleName().isEmpty());
    QVERIFY(!addConnection->toolTip().isEmpty());
    QVERIFY(summary);
    QCOMPARE(summaryState(summary), choscordb::QueryState::Disconnected);
    QVERIFY(!summary->accessibleName().isEmpty());
    QVERIFY(toast);
    QVERIFY(!toast->accessibleName().isEmpty());
    QVERIFY(toast->isHidden());
    auto* host = &window;
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    QCoreApplication::processEvents();
    const auto contentBefore = window.findChild<QStackedWidget*>()->geometry();
    toast->showToast("Warning", "First notice", choscordb::ToastVariant::Warning, 10000);
    toast->showToast("Warning", "Replacement notice", choscordb::ToastVariant::Warning, 10000);
    QVERIFY(toast->text().contains("First notice"));
    toast->findChild<QAbstractButton*>("toastDismiss")->click();
    QVERIFY(toast->text().contains("Replacement notice"));
    QCOMPARE(toast->property("variant").toString(), QString("warning"));
    QCoreApplication::processEvents();
    QCOMPARE(toast->parentWidget(), host);
    QCOMPARE(window.findChild<QStackedWidget*>()->geometry(), contentBefore);
    QVERIFY(toast->geometry().right() <= host->width());
    QVERIFY(toast->geometry().bottom() <= host->height());
    QVERIFY(toast->geometry().right() > host->width() / 2);
    QVERIFY(toast->geometry().bottom() > host->height() / 2);
    window.resize(1200, 800);
    QCoreApplication::processEvents();
    QCOMPARE(toast->geometry().right(), host->width() - 33);
    int coveredTop = host->height();
    for (auto* line : window.findChildren<choscordb::design::StatusLine*>()) {
        if (!line->isVisible())
            continue;
        const QRect lineRect(line->mapTo(host, QPoint()), line->size());
        QVERIFY(!lineRect.intersects(toast->geometry()));
        if (lineRect.left() <= toast->geometry().right() &&
            lineRect.right() >= toast->geometry().left())
            coveredTop = qMin(coveredTop, lineRect.top());
    }
    QVERIFY(coveredTop < host->height());
    QCOMPARE(toast->geometry().bottom(), coveredTop - 33);
    toast->findChild<QAbstractButton*>("toastDismiss")->click();
    toast->showToast("Save", "Could not save", choscordb::ToastVariant::Danger);
    QCOMPARE(toast->property("variant").toString(), QString("danger"));
    QVERIFY(toast->text().contains("Could not save"));
    QCOMPARE(window.findChildren<choscordb::ToastRegion*>("toastRegion").size(), 1);
    QCOMPARE(choscordb::windowToast(&window), toast);
    toast->findChild<QAbstractButton*>("toastDismiss")->click();
    toast->showToast("Connected", "Example connected.", choscordb::ToastVariant::Success);
    QTRY_VERIFY_WITH_TIMEOUT(choscordb::design::detail::popoverOpacity(*toast) > 0.99, 2000);
    const auto sample = toast->mapTo(&window, QPoint(toast->width() - 20, toast->height() - 4));
    const auto capture = window.grab();
    const auto scale = capture.devicePixelRatioF();
    QCOMPARE(capture.toImage().pixelColor(qRound(sample.x() * scale), qRound(sample.y() * scale)),
             [&window] {
                 const auto& colors =
                     window.findChild<choscordb::design::ThemeManager*>()->resolvedTheme().colors;
                 return choscordb::design::composite(
                     choscordb::design::withOpacity(colors.successTint, 0.2), colors.base);
             }());
    QVERIFY(resetLayout);
    auto* run = window.findChild<QAction*>("runStatement");
    QVERIFY(run);
    QVERIFY(run->icon().isNull());
    QVERIFY(QFile::exists(":/icons/app-mark.svg"));
}

void ModernUiTest::navigatorContextActionsSupportKeyboardFocusAndMenus() {
    choscordb::MainWindow window;
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    auto* refresh = window.findChild<QPushButton*>("navigatorRefresh");
    auto* refreshAction = window.findChild<QAction*>("navigatorRefreshAction");
    auto* disconnectAction = window.findChild<QAction*>("navigatorDisconnectAction");
    QVERIFY(tree);
    QVERIFY(refresh);
    QVERIFY(!window.findChild<QPushButton*>("navigatorDisconnect"));
    QVERIFY(refreshAction);
    QVERIFY(disconnectAction);
    QCOMPARE(tree->contextMenuPolicy(), Qt::CustomContextMenu);
    QVERIFY(tree->actions().contains(refreshAction));
    QVERIFY(tree->actions().contains(disconnectAction));
    QCOMPARE(refreshAction->text(), QString("Refresh"));
    QVERIFY(refreshAction->shortcut().isEmpty());
    auto* refreshSidebar = window.findChild<QAction*>("refreshSidebar");
    QVERIFY(window.findChild<QMenu*>("databaseMenu")->actions().contains(refreshSidebar));
    QCOMPARE(refreshSidebar->shortcut(), QKeySequence(Qt::Key_F5));
    QCOMPARE(refresh->toolTip(), QString("Refresh"));

    window.show();
    QVERIFY(refresh->isVisible());
    QVERIFY(!refresh->isEnabled());
}

void ModernUiTest::runControlsStayInToolbarAtBothWidths() {
    choscordb::MainWindow window;
    window.findChild<QAction*>("showSql")->trigger();
    window.show();
    auto* toolbar = window.findChild<QToolBar*>("queryToolbar");
    QVERIFY(toolbar);
    QVERIFY(!window.findChild<QComboBox*>("connectionSelector"));
    QVERIFY(!window.findChild<QComboBox*>("transactionMode"));
    QVERIFY(!window.findChild<QPushButton*>("toolbarCommit"));
    QVERIFY(!window.findChild<QPushButton*>("toolbarRollback"));
    QVERIFY(!window.findChild<QWidget*>("sidebarQueryActions"));
    auto* runCurrent = window.findChild<QAction*>("runStatement");
    auto* runAll = window.findChild<QAction*>("runAll");
    auto* runButton = toolbar->findChild<QPushButton*>("runStatementButton");
    auto* modeButton = toolbar->findChild<QPushButton*>("runModeButton");
    QVERIFY(runCurrent && runAll && runButton && modeButton);
    QCOMPARE(runCurrent->shortcut(), QKeySequence("Ctrl+Return"));
    QCOMPARE(runAll->shortcut(), QKeySequence("Ctrl+Shift+Return"));
    QCOMPARE(runButton->text(), QString("Run"));
    QCOMPARE(runCurrent->text(), QString("Run"));
    QCOMPARE(runButton->accessibleName(), runCurrent->text());
    QCOMPARE(runAll->text(), QString("Run all"));
    QVERIFY(!runButton->icon().isNull());
    QCOMPARE(modeButton->accessibleName(), QString("Run options"));
    QVERIFY(modeButton->menu());
    auto* explain = window.findChild<QAction*>("explainStatement");
    QCOMPARE(explain->shortcut(), QKeySequence("Ctrl+Alt+E"));
    const auto runOptions = modeButton->menu()->actions();
    QCOMPARE(runOptions.size(), 5);
    QCOMPARE(runOptions.mid(0, 3), (QList<QAction*>{runCurrent, runAll, explain}));
    QVERIFY(runOptions.at(3)->isSeparator());
    QCOMPARE(runOptions.at(4), window.findChild<QAction*>("stopOnFirstError"));
    QVERIFY(!runButton->isEnabled() && !modeButton->isEnabled());
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(runCurrent->isEnabled());
    QVERIFY(runAll->isEnabled() && runButton->isEnabled() && modeButton->isEnabled());
    for (const int width : {960, 1280}) {
        window.resize(width, 640);
        for (auto* button :
             {runButton, modeButton, toolbar->findChild<QPushButton*>("queryOptionsButton")}) {
            QTRY_VERIFY(button->isVisible());
            QVERIFY(!button->icon().isNull());
            QVERIFY(!button->accessibleName().isEmpty());
            QVERIFY(
                window.rect().contains(QRect(button->mapTo(&window, QPoint()), button->size())));
        }
    }
    toolbar->findChild<QPushButton*>("queryOptionsButton")->click();
    auto* options = window.findChild<QMenu*>("queryOptionsMenu");
    QTRY_VERIFY(options->isVisible());
    window.findChild<QAction*>("querySettings")->trigger();
    options->close();
    QTRY_VERIFY(window.findChild<QDialog*>("preferencesDialog"));
}

void ModernUiTest::inactiveEditorCloseButtonAppearsOnHover() {
    choscordb::MainWindow window;
    auto* editors = window.findChild<QTabWidget*>("editorTabs");
    auto* newQuery = window.findChild<QAction*>("newQuery");
    QVERIFY(editors);
    QVERIFY(newQuery);
    newQuery->trigger();
    newQuery->trigger();
    QCOMPARE(editors->count(), 2);
    window.show();
    QCoreApplication::processEvents();

    auto* tabs = editors->tabBar();
    const auto side = static_cast<QTabBar::ButtonPosition>(
        tabs->style()->styleHint(QStyle::SH_TabBar_CloseButtonPosition, nullptr, tabs));
    const int inactive = editors->currentIndex() == 0 ? 1 : 0;
    auto* close = tabs->tabButton(inactive, side);
    QVERIFY(close);
    QVERIFY(!close->isVisible());
    QTest::mouseMove(tabs, tabs->tabRect(inactive).center());
    QTest::qWait(50);
    QVERIFY(close->isVisible());
    QVERIFY(tabs->tabButton(editors->currentIndex(), side)->isVisible());

    const QPoint hoverPoint = tabs->tabRect(inactive).center();
    QCursor::setPos(tabs->mapToGlobal(hoverPoint));
    const auto expectOnlyCurrentAndPointedTab = [&] {
        QTest::qWait(50);
        const int pointed = tabs->tabAt(tabs->mapFromGlobal(QCursor::pos()));
        QVERIFY(pointed >= 0);
        for (int index = 0; index < tabs->count(); ++index) {
            QCOMPARE(tabs->tabButton(index, side)->isVisible(),
                     index == editors->currentIndex() || index == pointed);
        }
    };
    newQuery->trigger();
    QCOMPARE(editors->count(), 3);
    expectOnlyCurrentAndPointedTab();
    tabs->moveTab(0, tabs->count() - 1);
    expectOnlyCurrentAndPointedTab();

    QEvent leave(QEvent::Leave);
    QCoreApplication::sendEvent(tabs, &leave);
    QTest::qWait(50);
    for (int index = 0; index < tabs->count(); ++index) {
        QCOMPARE(tabs->tabButton(index, side)->isVisible(), index == editors->currentIndex());
    }
}

void ModernUiTest::sidebarSectionTitlesUseTheKumoGroupLabel() {
    choscordb::MainWindow window;
    const QStringList titles{"Connections", "Pinned", "Schema & objects", "Saved queries",
                             "Query history"};
    const auto caption = choscordb::design::typographySpec(choscordb::design::TextStyle::Caption);
    QStringList found;
    for (auto* label : window.findChildren<choscordb::design::Text*>()) {
        if (!titles.contains(label->text())) {
            continue;
        }
        found << label->text();
        QCOMPARE(label->font().capitalization(), QFont::AllUppercase);
        QCOMPARE(label->font().pixelSize(), caption.pixelSize);
        QCOMPARE(label->font().weight(), QFont::DemiBold);
        QCOMPARE(label->property("designRole").toString(), QString("description"));
    }
    found.removeDuplicates();
    found.sort();
    auto expected = titles;
    expected.sort();
    QCOMPARE(found, expected);
}

void ModernUiTest::addSqlTabButtonCreatesAndSelectsEditor() {
    choscordb::MainWindow window;
    window.show();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* add = window.findChild<QPushButton*>("addSqlTabButton");
    QVERIFY(tabs);
    QVERIFY(add);
    const int before = tabs->count();
    add->click();
    QCOMPARE(tabs->count(), before + 1);
    QCOMPARE(tabs->currentIndex(), before);
    QVERIFY(qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget()));
    QVERIFY(tabs->tabText(before).startsWith("Untitled query"));
}

void ModernUiTest::paletteUpdatePreservesCompleteEditorState() {
    const auto originalPalette = qApp->palette();
    const auto originalStyleSheet = qApp->styleSheet();
    choscordb::design::ThemeManager theme;
    theme.installOn(qApp);
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::SqlEditor editor;
    editor.setText("SELECT alpha FROM sample;\nSELECT beta;");
    const auto path = directory.filePath("theme-state.sql");
    QSignalSpy saved(&editor, &choscordb::SqlEditor::fileSaved);
    editor.saveFile(path);
    QTRY_COMPARE(saved.count(), 1);
    QCOMPARE(saved.at(0).at(0).toString(), path);
    QVERIFY(saved.at(0).at(1).toString().isEmpty());
    editor.setModified(true);
    editor.setProfileId("profile-a");
    editor.SendScintilla(QsciScintilla::SCI_SETSEL, 7UL, 12L);
    editor.SendScintilla(QsciScintilla::SCI_SETFIRSTVISIBLELINE, 1);
    editor.insert("x");
    QVERIFY(editor.isUndoAvailable());
    const auto* lexer = editor.lexer();
    const auto keywordMeaning = lexer->description(QsciLexerSQL::Keyword);
    const auto bytes = editor.text().toUtf8();
    const auto cursor = editor.SendScintilla(QsciScintilla::SCI_GETCURRENTPOS);
    const auto anchor = editor.SendScintilla(QsciScintilla::SCI_GETANCHOR);
    const auto firstLine = editor.SendScintilla(QsciScintilla::SCI_GETFIRSTVISIBLELINE);

    theme.setMode(choscordb::design::ThemeMode::Dark);
    QCoreApplication::processEvents();

    QCOMPARE(editor.text().toUtf8(), bytes);
    QCOMPARE(editor.SendScintilla(QsciScintilla::SCI_GETCURRENTPOS), cursor);
    QCOMPARE(editor.SendScintilla(QsciScintilla::SCI_GETANCHOR), anchor);
    QCOMPARE(editor.SendScintilla(QsciScintilla::SCI_GETFIRSTVISIBLELINE), firstLine);
    QVERIFY(editor.isModified());
    QVERIFY(editor.isUndoAvailable());
    QCOMPARE(editor.filePath(), path);
    QCOMPARE(editor.lexer(), lexer);
    QCOMPARE(editor.lexer()->description(QsciLexerSQL::Keyword), keywordMeaning);
    editor.undo();
    QVERIFY(editor.isRedoAvailable());
    editor.redo();
    QCOMPARE(editor.text().toUtf8(), bytes);
    QCOMPARE(editor.property("profileId").toString(), QString("profile-a"));
    theme.installOn(nullptr);
    qApp->setPalette(originalPalette);
    qApp->setStyleSheet(originalStyleSheet);
}

void ModernUiTest::appearancePreviewsPersistAndRestoreAcrossRestart() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const auto path = directory.filePath("ui.sqlite");
    {
        choscordb::MainWindow window(nullptr, path);
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        auto* theme = window.findChild<choscordb::design::ThemeManager*>();
        QVERIFY(appearance);
        QVERIFY(theme);
        QTRY_VERIFY(appearance->isReady());
        QSignalSpy warning(appearance, &choscordb::AppearanceController::warningChanged);
        QVERIFY(appearance->preview("dark"));
        QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
        QVERIFY(!appearance->preview("sepia"));
        QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
        QVERIFY(!warning.isEmpty());
        QVERIFY(!warning.last().at(0).toString().isEmpty());
        QSignalSpy saved(appearance, &choscordb::AppearanceController::saveFinished);
        appearance->applyPreview();
        QTRY_COMPARE(saved.count(), 1);
        QVERIFY2(saved.at(0).at(0).toBool(), qPrintable(saved.at(0).at(1).toString()));
        appearance->resetLayout();
        QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
        QTest::qWait(400);
    }
    {
        choscordb::MainWindow window(nullptr, path);
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        auto* theme = window.findChild<choscordb::design::ThemeManager*>();
        QVERIFY(appearance);
        QVERIFY(theme);
        QTRY_VERIFY(appearance->isReady());
        QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
        appearance->reset();
        QTRY_COMPARE(theme->mode(), choscordb::design::ThemeMode::System);
    }
}

void ModernUiTest::preferencesUseSectionNavigationAndCancelableLivePreview() {
    choscordb::MainWindow window;
    window.show();
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    QTRY_VERIFY(appearance->isReady());
    window.findChild<QAction*>("preferences")->trigger();
    auto* dialog = window.findChild<QDialog*>("preferencesDialog");
    QVERIFY(dialog);
    auto* sections = dialog->findChild<QTabWidget*>("preferencesSections");
    auto* mode = dialog->findChild<QComboBox*>("appearanceTheme");
    auto* density = dialog->findChild<QComboBox*>("appearanceDensity");
    auto* accent = dialog->findChild<QComboBox*>("appearanceAccent");
    auto* custom = dialog->findChild<QLineEdit*>("appearanceCustomAccent");
    auto* status = dialog->findChild<QLabel*>("appearanceStatus");
    auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
    QVERIFY(sections);
    QCOMPARE(sections->count(), 6);
    QCOMPARE(dialog->layout()->contentsMargins().left(), 0);
    QTRY_VERIFY(apply->isEnabled());
    mode->setCurrentIndex(mode->findData("dark"));
    QVERIFY(!density);
    QVERIFY(!accent);
    QVERIFY(!custom);
    QCOMPARE(mode->count(), 3);
    QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
    QCOMPARE(dialog->layout()->contentsMargins().left(), 0);
    QVERIFY(apply->isEnabled());
    theme->setForcedContrast(true);
    QVERIFY(status->text().contains("high-contrast", Qt::CaseInsensitive));
    theme->setForcedContrast(false);
    const auto prompt = confirmNextPrompt();
    dialog->reject();
    QCOMPARE(*prompt, QString("Discard changes?"));
    QCOMPARE(theme->mode(), choscordb::design::ThemeMode::System);
}

void ModernUiTest::workspaceSplitterKeepsBothPanesVisible() {
    choscordb::MainWindow window;
    window.resize(1280, 800);
    window.show();
    auto* splitter = window.findChild<QSplitter*>("workspaceSplitter");
    QVERIFY(splitter);
    QVERIFY(!splitter->childrenCollapsible());
    for (const auto& sizes : {QList<int>{0, 800}, QList<int>{800, 0}}) {
        splitter->setSizes(sizes);
        QVERIFY(splitter->sizes().at(0) > 0);
        QVERIFY(splitter->sizes().at(1) > 0);
    }
}

void ModernUiTest::viewMenuGroupsItsCommandsOnEveryPlatform() {
    choscordb::MainWindow window;
    auto* view = window.findChild<QMenu*>("viewMenu");
    QVERIFY(view);
    QStringList groups{QString()};
    for (auto* action : view->actions()) {
        if (action->isSeparator())
            groups << QString();
        else
            groups.last() +=
                (action->menu() ? action->menu()->objectName() : action->objectName()) + ' ';
    }
    const QStringList expected{
        "quickSwitch command_next_area command_previous_area ",
        "toggleSidebar focusConnections showSaved showHistory ",
        "toggleResults tableViewMenu ",
        "toggleFullScreen resetLayout ",
    };
    for (const auto& group : expected)
        QVERIFY2(groups.contains(group), qPrintable(groups.join('|')));
}

void ModernUiTest::profileFormCaptionsShowTheirWholeText() {
    choscordb::MainWindow window;
    window.show();
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    QTRY_VERIFY(appearance->isReady());
    window.findChild<QPushButton*>("navigatorAddConnection")->click();
    auto* profile = window.findChild<choscordb::ProfileDialog*>();
    QVERIFY(profile);
    QTRY_VERIFY(profile->findChild<QPushButton*>("profileSave")->isEnabled());
    profile->findChild<QComboBox*>("profileDriver")->setCurrentText("PostgreSQL");
    QCoreApplication::processEvents();
    const auto inkRight = [](const QImage& image) {
        const auto background = image.pixel(image.width() - 1, 0);
        int right = -1;
        for (int x = 0; x < image.width(); ++x)
            for (int y = 0; y < image.height(); ++y)
                if (image.pixel(x, y) != background)
                    right = x;
        return right / image.devicePixelRatio();
    };
    int captions = 0;
    for (auto* caption : profile->findChildren<QLabel*>()) {
        if (caption->property("designRole").toString() != "formLabel" || !caption->isVisible())
            continue;
        ++captions;
        const auto text = caption->text();
        QCOMPARE(caption->font().family(), QApplication::font().family());
        const int width = caption->width();
        caption->resize(width + caption->height(), caption->height());
        const auto wide = caption->grab().toImage();
        QVERIFY2(inkRight(wide) < width, qPrintable(text));
        auto plain = text;
        plain.remove('&');
        caption->setText(plain);
        const auto unmarked = caption->grab().toImage();
        caption->setText(text);
        QVERIFY2(wide == unmarked, qPrintable(text));
        caption->resize(width, caption->height());
    }
    QVERIFY(captions >= 4);
}
