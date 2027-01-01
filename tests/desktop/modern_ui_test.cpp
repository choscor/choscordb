#include "modern_ui_test.h"
#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/navigator_controller.h"
#include "app/object_explorer.h"
#include "app/object_pane_tabs.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "main_window_ready.h"
#include "menu_actions.h"
#include "models/navigator_model.h"
#include "screen_state_checks.h"
#include "sharded_test_main.h"
#include "tools/preview/preview_window.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractButton>
#include <QAction>
#include <QApplication>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QDialog>
#include <QDir>
#include <QDockWidget>
#include <QFile>
#include <QFontInfo>
#include <QHeaderView>
#include <QIcon>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLayout>
#include <QLineEdit>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QProcess>
#include <QProcessEnvironment>
#include <QPushButton>
#include <QScrollBar>
#include <QSignalSpy>
#include <QSortFilterProxyModel>
#include <QStackedWidget>
#include <QStatusBar>
#include <QStyle>
#include <QSysInfo>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTest>
#include <QToolBar>
#include <QToolButton>
#include <QTreeView>
#include <QVBoxLayout>
#include <Qsci/qscilexersql.h>
#include <Qsci/qsciscintilla.h>
#include <algorithm>

void ModernUiTest::applicationMenusExposeHelpAndAbout() {
    choscordb::MainWindow window;
    window.show();
    auto* help = window.findChild<QMenu*>("helpMenu");
    QVERIFY(help);
    QVERIFY(window.menuBar()->actions().contains(help->menuAction()));
    auto* about = window.findChild<QAction*>("aboutChoscorDB");
    QVERIFY(about);
    QCOMPARE(about->menuRole(), QAction::AboutRole);
    auto* quit = window.findChild<QAction*>("quit");
    QVERIFY(quit);
    QCOMPARE(quit->menuRole(), QAction::QuitRole);
    about->trigger();
    auto* dialog = window.findChild<QMessageBox*>("aboutChoscorDBDialog");
    QVERIFY(dialog);
    QVERIFY(dialog->isVisible());
    QVERIFY(dialog->text().contains("ChoscorDB"));
    QVERIFY(!dialog->iconPixmap().isNull());
    dialog->close();
    QVERIFY(menuAction(help, "openDocumentation"));
    auto* view = window.findChild<QMenu*>("viewMenu");
    QVERIFY(view);
    const auto viewActions = view->actions();
    const auto at = [&viewActions](const char* name) {
        for (int index = 0; index < viewActions.size(); ++index)
            if (viewActions[index]->objectName() == QLatin1String(name))
                return index;
        return -1;
    };
    QCOMPARE(at("quickSwitch"), 0);
    for (const auto* groupStart : {"toggleSidebar", "toggleResults", "toggleFullScreen"}) {
        const int index = at(groupStart);
        QVERIFY2(index > 0 && viewActions[index - 1]->isSeparator(), groupStart);
    }
    QVERIFY(at("showSaved") > 0);
    QCOMPARE(at("showHistory"), at("showSaved") + 1);
    for (const auto* removed : {"showStart", "showSql", "showObjects", "listEditorTabs"})
        QCOMPARE(at(removed), -1);
    auto* windowMenu = window.findChild<QMenu*>("windowMenu");
    QVERIFY(windowMenu);
    QVERIFY(windowMenu->actions().contains(window.findChild<QAction*>("listEditorTabs")));
    QList<QMenu*> menus;
    for (auto* action : window.menuBar()->actions())
        if (action->menu())
            menus.append(action->menu());
    for (int index = 0; index < menus.size(); ++index)
        for (auto* action : menus[index]->actions()) {
            if (action->menu())
                menus.append(action->menu());
            QVERIFY2(action->isSeparator() || action->menuRole() != QAction::TextHeuristicRole,
                     qPrintable(action->text()));
        }
}

void ModernUiTest::eachWindowCommandHasOneLabel() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.findChild<QAction*>("showSql")->trigger();
    QCoreApplication::processEvents();
    const auto label = [](QString text) {
        text.remove('&');
        if (text.endsWith(QChar(0x2026)))
            text.chop(1);
        return text;
    };
    QHash<QString, QString> byShortcut;
    QHash<QString, QString> byName;
    for (auto* action : window.findChildren<QAction*>()) {
        if (action->text().isEmpty() || action->isSeparator())
            continue;
        const auto text = label(action->text());
        if (const auto key = action->shortcut().toString(QKeySequence::PortableText);
            !key.isEmpty()) {
            const auto known = byShortcut.value(key, text);
            QVERIFY2(known == text, qPrintable(key + ": " + known + " / " + text));
            byShortcut.insert(key, text);
        }
        if (!action->objectName().isEmpty()) {
            const auto known = byName.value(action->objectName(), text);
            QVERIFY2(known == text, qPrintable(action->objectName() + ": " + known + " / " + text));
            byName.insert(action->objectName(), text);
        }
    }
    int presented = 0;
    for (auto* button : window.findChildren<QAbstractButton*>()) {
        QString command;
        if (auto* tool = qobject_cast<QToolButton*>(button); tool && tool->defaultAction())
            command = tool->defaultAction()->objectName();
        else if (button->objectName().endsWith("Button"))
            command = button->objectName().chopped(6);
        if (!byName.contains(command))
            continue;
        ++presented;
        const auto name =
            button->accessibleName().isEmpty() ? button->text() : button->accessibleName();
        QCOMPARE(label(name), byName.value(command));
    }
    QVERIFY(presented > 0);
}

void ModernUiTest::menuBarMenusShowNoIcons() {
    choscordb::MainWindow window;
    window.show();
    const auto walk = [&window] {
        QList<QAction*> pending = window.menuBar()->actions();
        QVERIFY(!pending.isEmpty());
        int checked = 0;
        while (!pending.isEmpty()) {
            auto* action = pending.takeLast();
            const auto name =
                action->objectName().isEmpty() ? action->text() : action->objectName();
            QVERIFY2(action->icon().isNull(), qPrintable(name));
            ++checked;
            if (auto* menu = action->menu())
                pending.append(menu->actions());
        }
        QVERIFY(checked > window.menuBar()->actions().size());
    };
    walk();
    auto palette = window.palette();
    palette.setColor(QPalette::Window, palette.color(QPalette::WindowText));
    window.setPalette(palette);
    QCoreApplication::processEvents();
    walk();
}

void ModernUiTest::applicationMenusProvideWindowControlsWithoutConnectionMenu() {
    choscordb::MainWindow window;
    window.show();
    QStringList topLevelMenus;
    for (auto* action : window.menuBar()->actions())
        topLevelMenus.append(action->text().remove('&'));
    QVERIFY(!topLevelMenus.contains("Connection"));
    QCOMPARE(topLevelMenus,
             QStringList({"File", "Edit", "View", "Query", "Rows", "Database", "Window", "Help"}));

    auto* file = window.menuBar()->actions().first()->menu();
    QVERIFY(file);
    bool hasNewSession = false;
    for (auto* action : file->actions())
        hasNewSession |= action->text() == "New connection…";
    QVERIFY(hasNewSession);
    auto* addConnection = window.findChild<QPushButton*>("navigatorAddConnection");
    QCOMPARE(addConnection->toolTip(), QString("New connection…"));
    QCOMPARE(addConnection->accessibleName(), QString("New connection…"));

    auto* windowMenu = window.findChild<QMenu*>("windowMenu");
    auto* minimize = window.findChild<QAction*>("minimizeWindow");
    auto* zoom = window.findChild<QAction*>("zoomWindow");
    auto* bringToFront = window.findChild<QAction*>("bringAllWindowsToFront");
    QVERIFY(minimize && zoom && bringToFront);
    QVERIFY(windowMenu);
    QVERIFY(window.menuBar()->actions().contains(windowMenu->menuAction()));
    QVERIFY(windowMenu->actions().contains(minimize));
    minimize->trigger();
    QVERIFY(window.windowState().testFlag(Qt::WindowMinimized));
    zoom->trigger();
    QVERIFY(window.windowState().testFlag(Qt::WindowMaximized));
    zoom->trigger();
    QVERIFY(!window.windowState().testFlag(Qt::WindowMaximized));
}

void ModernUiTest::resultActionsUseIconsInPaneHeaderAndFootersOnlyContainPagination() {
    choscordb::MainWindow window;
    auto* toolbar = window.findChild<QToolBar*>("queryToolbar");
    auto* paneHeader = window.findChild<QWidget*>("sqlResultPaneHeader");
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    QVERIFY(toolbar && paneHeader && footer);

    const auto buttons = footer->findChildren<QPushButton*>();
    QCOMPARE(buttons.size(), 6);
    QVERIFY(footer->isAncestorOf(window.findChild<QPushButton*>("previousPage")));
    QVERIFY(footer->isAncestorOf(window.findChild<QPushButton*>("nextPage")));
    for (const char* name : {"queryResultUndoEdit", "queryResultRedoEdit",
                             "queryResultDiscardEdits", "queryResultApplyEdits"})
        QVERIFY2(footer->isAncestorOf(window.findChild<QPushButton*>(name)), name);
    for (const char* name : {"queryResultAddRow", "exportResult"}) {
        auto* button = window.findChild<QPushButton*>(name);
        QVERIFY(button);
        QVERIFY2(paneHeader->isAncestorOf(button) && !toolbar->isAncestorOf(button), name);
        QVERIFY(!button->icon().isNull());
        QVERIFY(!button->accessibleName().isEmpty());
        QVERIFY(!button->toolTip().isEmpty());
    }
    for (auto* action : toolbar->actions()) {
        auto* widget = toolbar->widgetForAction(action);
        QVERIFY(!widget || widget->sizePolicy().horizontalPolicy() != QSizePolicy::Expanding);
    }
    auto* startFooter = window.findChild<QWidget*>("startFooter");
    QVERIFY(startFooter->findChildren<QPushButton*>().isEmpty());
    QVERIFY(!window.findChild<QWidget*>("startToolbar"));
    QVERIFY(!window.findChild<QPushButton*>("startNewConnection"));
}

void ModernUiTest::recoveryKeepsUnavailableToolbarActionsDisabled() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("workspace.sqlite"));
    window.show();
    auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>();
    QTRY_VERIFY(recovery->isReady());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* save = window.findChild<QAction*>("saveSql");
    QVERIFY(save->isEnabled());
    QVERIFY(QMetaObject::invokeMethod(recovery, "errorOccurred", Qt::DirectConnection,
                                      Q_ARG(QString, QStringLiteral("Save failed")),
                                      Q_ARG(bool, true)));
    auto* toast =
        window.findChild<choscordb::ToastRegion*>("toastRegion", Qt::FindDirectChildrenOnly);
    QVERIFY(toast && toast->isVisible());
    auto* dismiss = toast->findChild<QAbstractButton*>("toastDismiss");
    QVERIFY(dismiss);
    dismiss->click();
    QVERIFY(window.findChild<QAction*>("closeWithoutRecovery")->isEnabled());
    window.findChild<QAction*>("cancelRecoveryClose")->trigger();
    QVERIFY(save->isEnabled());
    for (const char* name : {"runStatementButton", "cancelQueryButton", "queryResultAddRow",
                             "queryResultApplyEdits", "exportResult"}) {
        auto* button = window.findChild<QPushButton*>(name);
        QCOMPARE(button->isVisible(), button->objectName() == "runStatementButton");
        QVERIFY2(!button->isEnabled(), name);
    }
}

void ModernUiTest::startUsesPanelAndMutedSupportingText() {
    choscordb::MainWindow window;
    window.show();
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    QTRY_VERIFY(appearance->isReady());
    auto* start = window.findChild<QWidget*>("startScreen");
    QVERIFY(start);
    for (const auto& mode : {QString("light"), QString("dark")}) {
        QVERIFY(appearance->preview(mode));
        QCoreApplication::processEvents();
        const auto pixels = start->grab();
        QCOMPARE(
            pixels.toImage().pixelColor(QPoint(start->width() / 2, 60) * pixels.devicePixelRatio()),
            QColor(mode == "light" ? "#ffffff" : "#0f0f0f"));
        auto* hint = start->findChild<QLabel*>("startHint");
        QVERIFY(hint);
        QCOMPARE(hint->palette().color(hint->foregroundRole()),
                 choscordb::design::resolvedThemeForWidget(*hint).colors.textSubtle);
        auto* icon = start->findChild<QLabel*>("panelStateIcon");
        QVERIFY(icon);
        const int side = choscordb::design::dimension(choscordb::design::Dimension::PanelStateIcon);
        QCOMPARE(icon->pixmap().deviceIndependentSize(), QSizeF(side, side));
        const auto iconImage = icon->pixmap().toImage();
        bool subtleInk = false;
        for (int y = 0; y < iconImage.height() && !subtleInk; ++y)
            for (int x = 0; x < iconImage.width() && !subtleInk; ++x) {
                const auto pixel = iconImage.pixelColor(x, y);
                subtleInk =
                    pixel.alpha() == 255 &&
                    pixel.rgb() ==
                        choscordb::design::resolvedThemeForWidget(*icon).colors.textSubtle.rgb();
            }
        QVERIFY2(subtleInk, qPrintable(mode));
        QCOMPARE(hint->mapTo(start, QPoint()).y() -
                     icon->mapTo(start, QPoint(0, icon->height())).y(),
                 choscordb::design::spacing(choscordb::design::Spacing::Three));
        const auto hintImage = hint->grab().toImage();
        const auto background = hintImage.pixel(0, 0);
        int inkTop = -1;
        for (int y = 0; y < hintImage.height() && inkTop < 0; ++y)
            for (int x = 0; x < hintImage.width() && inkTop < 0; ++x)
                if (hintImage.pixel(x, y) != background)
                    inkTop = y;
        QVERIFY(inkTop >= 0);
        QVERIFY2(inkTop / hintImage.devicePixelRatio() <
                     choscordb::design::spacing(choscordb::design::Spacing::Two),
                 qPrintable(mode));
    }
}

void ModernUiTest::emptyStatesUseOneTextWithOneLineBreak() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("workspace.sqlite"));
    window.show();
    auto* start = window.findChild<QWidget*>("startScreen");
    auto* startHint = start->findChild<QLabel*>("startHint");
    QVERIFY(startHint);
    QVERIFY(startHint->isVisibleTo(&window));
    QCOMPARE(startHint->text(), QString("Welcome to ChoscorDB\nSelect a connection in the sidebar, "
                                        "create a new one or drop a CSV or Parquet file here."));
    int startMessageLabels = 0;
    for (auto* label : start->findChildren<QLabel*>())
        startMessageLabels += label->text().contains("Welcome to ChoscorDB");
    QCOMPARE(startMessageLabels, 1);
    auto* connections = window.findChild<QLabel*>("sidebarConnectionsEmpty");
    QVERIFY(connections);
    QCOMPARE(connections->text(),
             QString("No saved connections yet.\nUse + to add a database connection."));
    auto* objects = window.findChild<QLabel*>("sidebarObjectsEmpty");
    QVERIFY(objects);
    QCOMPARE(
        objects->text(),
        QString("No connection selected.\nSelect a connection to browse its schemas and objects."));
}

void ModernUiTest::savedAndHistoryEmptyStatesUseOneLineBreak() {
    if (!qEnvironmentVariableIsSet("CHOSCORDB_EMPTY_STATES_CHILD")) {
        QTemporaryDir home;
        QVERIFY(home.isValid());
        QProcess child;
        auto environment = QProcessEnvironment::systemEnvironment();
        environment.insert("CFFIXED_USER_HOME", home.path());
        environment.insert("XDG_DATA_HOME", home.filePath("data"));
        environment.insert("APPDATA", home.filePath("data"));
        environment.insert("LOCALAPPDATA", home.filePath("data"));
        environment.insert("CHOSCORDB_EMPTY_STATES_CHILD", "1");
        environment.remove("CHOSCORDB_TEST_SHARD");
        child.setProcessEnvironment(environment);
        QFile log(home.filePath("qtest.txt"));
        child.start(QCoreApplication::applicationFilePath(),
                    {"savedAndHistoryEmptyStatesUseOneLineBreak", "-o", log.fileName() + ",txt"});
        QVERIFY(child.waitForStarted());
        QVERIFY(child.waitForFinished(30000));
        QVERIFY(log.open(QIODevice::ReadOnly));
        const auto output = log.readAll() + child.readAllStandardError();
        QVERIFY2(child.exitStatus() == QProcess::NormalExit && child.exitCode() == 0,
                 output.constData());
        QCOMPARE(output.count("PASS   : "), 3);
        return;
    }
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("workspace.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    window.findChild<QPushButton*>("sidebarSaved")->click();
    auto* saved = window.findChild<QLabel*>("sidebarSavedStatus");
    QVERIFY(saved);
    QTRY_COMPARE(saved->text(), QString("No saved queries yet.\nSave a query as a SQL file in the "
                                        "default folder to find it here."));
    window.findChild<QPushButton*>("sidebarHistory")->click();
    auto* history = window.findChild<QLabel*>("sidebarHistoryStatus");
    QVERIFY(history);
    QTRY_COMPARE(history->text(), QString("No query history yet.\nRun a query to see it here."));
}

void ModernUiTest::navigatorEmptyVariantsUseOneLineBreak() {
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("workspace.sqlite"));
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* objects = window.findChild<QLabel*>("sidebarObjectsEmpty");
    QLineEdit* filter = nullptr;
    QVERIFY(workspace && profiles && objects);
    choscordb::SavedProfile profile;
    profile.id = "empty-nav";
    profile.name = "Empty navigator";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 801);
    QTRY_COMPARE(profiles->count(), 1);
    QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                      profiles->visualItemRect(profiles->connectionItem(0)).center());
    QTRY_VERIFY(window.browsingConnection().has_value());
    QTRY_VERIFY(objects->isHidden());
    for (auto* candidate : window.findChildren<QLineEdit*>())
        if (candidate->accessibleName() == "Filter database objects")
            filter = candidate;
    QVERIFY(filter);
    filter->setText("missing");
    QTRY_COMPARE(objects->text(),
                 QString("No matching objects.\nTry a different filter or clear the search."));
    QVERIFY(objects->isVisible());
}

void ModernUiTest::freshSidebarUsesResponsiveReferenceWidthsAndSeamlessSections() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    window.findChild<choscordb::design::ThemeManager*>()->setMode(
        choscordb::design::ThemeMode::Light);
    auto* sidebar = window.findChild<QDockWidget*>("navigator");
    QTRY_COMPARE(sidebar->width(), 260);
    window.resize(960, 640);
    QTRY_COMPARE(sidebar->width(), 235);
    window.resize(1280, 900);
    QTRY_COMPARE(sidebar->width(), 260);
    QCOMPARE(window.centralWidget()->geometry().left() - sidebar->geometry().right() - 1,
             choscordb::design::spacing(choscordb::design::Spacing::One));
    auto* title = window.findChild<QLabel*>("navigatorTitle");
    QVERIFY(!window.findChild<QStatusBar*>());
    auto* navBody = sidebar->widget();
    QVERIFY(navBody);
    QCOMPARE(navBody->objectName(), QString("navigatorBody"));
    QVERIFY(qApp->styleSheet().contains("QWidget#navigatorBody"));
    QCOMPARE(navBody->layout()->contentsMargins().top(),
             choscordb::design::spacing(choscordb::design::Spacing::One));
    const auto sidebarGray =
        choscordb::design::resolveColors(choscordb::design::ResolvedAppearance::Light).elevated;
    const auto flatSidebar = navBody->grab().toImage();
    const auto flatScale = flatSidebar.devicePixelRatio();
    for (const auto& point :
         {QPoint(navBody->width() - 3, 2), QPoint(3, 2), QPoint(3, navBody->height() / 2),
          QPoint(navBody->width() - 3, navBody->height() - 3)})
        QVERIFY2(flatSidebar.pixelColor(point * flatScale) == sidebarGray,
                 qPrintable(QString("sidebar pixel at %1,%2").arg(point.x()).arg(point.y())));
    QCOMPARE(title->text(), QString("Connections"));
    QCOMPARE(title->font().pixelSize(),
             choscordb::design::typographySpec(choscordb::design::TextStyle::Caption).pixelSize);
    QCOMPARE(title->font().weight(), QFont::DemiBold);
    QCOMPARE(title->font().capitalization(), QFont::AllUppercase);
    QCOMPARE(
        title->palette().color(title->foregroundRole()),
        choscordb::design::resolveColors(choscordb::design::ResolvedAppearance::Light).textSubtle);
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    const auto pixels = tree->viewport()->grab().toImage();
    const auto navigatorPixel = pixels.pixelColor(QPoint(4, 4) * pixels.devicePixelRatio());
    QCOMPARE(navigatorPixel.alpha(), 0);
    const auto composedSidebar = navBody->grab().toImage();
    const auto treePoint = tree->mapTo(navBody, QPoint(4, 4)) * composedSidebar.devicePixelRatio();
    QVERIFY(composedSidebar.pixelColor(treePoint).lightness() > 220);
    auto* start = window.findChild<QWidget*>("startScreen");
    auto* footer = window.findChild<QWidget*>("startFooter");
    QVERIFY(footer);
    QCOMPARE(footer->mapTo(start, QPoint()).x(), 0);
    QCOMPARE(footer->width(), start->width());
    QCOMPARE(footer->mapTo(start, footer->rect().bottomLeft()).y(), start->rect().bottom());
}

void ModernUiTest::savedProfileBadgesDistinguishDriversInBothThemes() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    choscordb::SavedProfile sqlite;
    sqlite.id = "badge-sqlite";
    sqlite.name = "SQLite badge";
    sqlite.path = ":memory:";
    auto postgres = sqlite;
    postgres.id = "badge-postgres";
    postgres.name = "PostgreSQL badge";
    postgres.driver = "postgres";
    postgres.host = "localhost";
    postgres.database = "analytics";
    postgres.user = "analyst";
    workspace->adapter()->saveProfile(sqlite, 881);
    workspace->adapter()->saveProfile(postgres, 882);
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    QTRY_COMPARE(profiles->count(), 2);
    auto* title = window.findChild<QLabel*>("navigatorTitle");
    const auto* navLayout = qobject_cast<QVBoxLayout*>(title->parentWidget()->layout());
    QVERIFY(navLayout);
    QCOMPARE(navLayout->spacing(), choscordb::design::spacing(choscordb::design::Spacing::One));
    QTRY_COMPARE(profiles->geometry().top() - navLayout->itemAt(0)->geometry().bottom() - 1,
                 navLayout->spacing());
    QTRY_VERIFY(!profiles->verticalScrollBar()->isVisible());
    const auto firstRow = profiles->visualItemRect(profiles->connectionItem(0));
    const auto secondRow = profiles->visualItemRect(profiles->connectionItem(1));
    QCOMPARE(firstRow.height(), choscordb::design::dimension(choscordb::design::Dimension::Row));
    QCOMPARE(secondRow.top(), firstRow.bottom() + 1);
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    for (const auto mode :
         {choscordb::design::ThemeMode::Light, choscordb::design::ThemeMode::Dark}) {
        theme->setMode(mode);
        QCoreApplication::processEvents();
        QTRY_VERIFY(profiles->viewport()->rect().contains(
            profiles->visualItemRect(profiles->connectionItem(profiles->count() - 1))));
        const auto pixels = profiles->viewport()->grab().toImage();

        for (int row = 0; row < profiles->count(); ++row) {
            auto* item = profiles->connectionItem(row);
            const auto rect = profiles->visualItemRect(item);
            const int middle = rect.center().y();
            const int rowInside =
                rect.left() + choscordb::design::spacing(choscordb::design::Spacing::One) + 2;
            const int beforeLogo =
                rect.left() + choscordb::design::spacing(choscordb::design::Spacing::Three) - 2;
            QCOMPARE(pixels.pixelColor(QPoint(beforeLogo, middle) * pixels.devicePixelRatio()),
                     pixels.pixelColor(QPoint(rowInside, middle) * pixels.devicePixelRatio()));
        }
    }
}

void ModernUiTest::completedResultsKeepContentWidthsAndDisableCancel() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(window.findChild<choscordb::AppearanceController*>()->isReady());
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    workspace->connectSqlite(":memory:");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* run = window.findChild<QAction*>("runStatement");
    QTRY_VERIFY(run->isEnabled());
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    editor->setText("CREATE TABLE previous_result(value INTEGER)");
    run->trigger();
    QTRY_VERIFY(queryCompleted(summaryState(window.findChild<QLabel*>("executionSummary"))));
    editor->setText(
        "SELECT 1 AS id, 'Olivia Rhye' AS name, 'olivia@acme.test' AS email, "
        "'Pro' AS plan, 'active' AS status, '2026-09-12' AS created_at, 128 AS total_spent");
    run->trigger();
    auto* grid = window.findChild<QTableView*>("queryResults");
    QTRY_COMPARE(grid->model()->rowCount(), 1);
    QTRY_VERIFY(queryCompleted(summaryState(window.findChild<QLabel*>("executionSummary"))));
    QCoreApplication::processEvents();
    QVERIFY(window.findChild<QPushButton*>("cancelQueryButton")->isHidden());
    QVERIFY(!window.findChild<QPushButton*>("cancelQueryButton")->isEnabled());
    auto* header = grid->horizontalHeader();
    QVERIFY(!header->stretchLastSection());
    QList<int> widths;
    for (int column = 0; column < 7; ++column) {
        const auto width = header->sectionSize(column);
        QVERIFY(width >= 80 && width <= 400);
        widths.append(width);
    }
    const int previousViewportWidth = grid->viewport()->width();
    window.resize(window.width() + 200, window.height());
    QTRY_VERIFY(grid->viewport()->width() > previousViewportWidth);
    for (int column = 0; column < 7; ++column)
        QCOMPARE(header->sectionSize(column), widths.at(column));
}

void ModernUiTest::findFromHistoryReturnsToExistingSqlAndDoesNotCreateClosedDocuments() {
    choscordb::MainWindow window;
    window.show();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
    window.findChild<QAction*>("newQuery")->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    editor->setText("SELECT customer_name FROM customers");
    QVERIFY(window.showScreen(choscordb::MainWindow::Screen::History));
    auto* find = window.findChild<QAction*>("command_find");
    QVERIFY(find);
    find->trigger();
    QCOMPARE(window.findChild<QStackedWidget*>("centralScreens")->currentWidget()->objectName(),
             QString("sqlScreen"));
    auto* panel = window.findChild<QWidget*>("searchPanel");
    QVERIFY(panel->isVisible());
    QCOMPARE(tabs->currentWidget(), editor);
    QTRY_VERIFY(panel->mapTo(&window, QPoint()).y() >
                tabs->tabBar()->mapTo(&window, QPoint(0, tabs->tabBar()->height())).y());
    QTRY_VERIFY(panel->mapTo(&window, QPoint()).y() >=
                editor->mapTo(&window, QPoint(0, editor->height())).y());
    auto* replaceAll = window.findChild<choscordb::design::Button*>("searchReplaceAll");
    QVERIFY(replaceAll);
    QCOMPARE(replaceAll->variant(), choscordb::design::ButtonVariant::Outline);
    editor->setModified(false);
    while (tabs->count())
        tabs->tabCloseRequested(0);
    find->trigger();
    QCOMPARE(tabs->count(), 0);
    QCOMPARE(window.findChild<QStackedWidget*>("centralScreens")->currentWidget()->objectName(),
             QString("startScreen"));
}

int main(int argc, char** argv) {
    return runShardedTests<ModernUiTest>(argc, argv);
}

void ModernUiTest::sidebarHeaderButtonHoverUsesHoverOverlay() {
    choscordb::MainWindow window;
    window.resize(1000, 700);
    window.show();
    auto* addConnection = window.findChild<QPushButton*>("navigatorAddConnection");
    QVERIFY(addConnection);
    const auto colors = choscordb::design::resolvedThemeForWidget(*addConnection).colors;
    const QPoint edge(2, addConnection->height() / 2);
    const auto fill = [addConnection, edge] {
        const auto image = addConnection->window()->grab().toImage();
        return image.pixelColor(addConnection->mapTo(addConnection->window(), edge) *
                                image.devicePixelRatio());
    };
    QTest::mouseMove(&window, QPoint(window.width() - 2, window.height() - 2));
    QTRY_COMPARE(fill(), colors.elevated);
    QTest::mouseMove(addConnection, addConnection->rect().center());
    const auto hovered = choscordb::design::composite(colors.tint, colors.elevated);
    const auto near = [](const QColor& left, const QColor& right) {
        return qAbs(left.red() - right.red()) <= 1 && qAbs(left.green() - right.green()) <= 1 &&
               qAbs(left.blue() - right.blue()) <= 1;
    };
    QTRY_VERIFY(near(fill(), hovered));
}
