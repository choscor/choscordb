#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "confirmation_checks.h"
#include "design_system/menu/menu.h"
#include "design_system/spinner/spinner.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "main_window_ready.h"
#include "menu_actions.h"
#include "models/navigator_model.h"
#include "modern_ui_test.h"
#include "toast_checks.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QDialog>
#include <QDockWidget>
#include <QFile>
#include <QHeaderView>
#include <QItemSelectionModel>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QMessageBox>
#include <QPushButton>
#include <QSignalSpy>
#include <QStackedWidget>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTest>
#include <QTimer>
#include <QTreeView>

void ModernUiTest::sidebarConnectionDoesNotColorUnavailableSqlTargetFooter() {
    choscordb::MainWindow window;
    window.show();
    auto* newQuery = window.findChild<QAction*>("newQuery");
    QTRY_VERIFY(newQuery->isEnabled());
    newQuery->trigger();
    auto* editor = qobject_cast<choscordb::SqlEditor*>(
        window.findChild<QTabWidget*>("editorTabs")->currentWidget());
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    auto* footer = window.findChild<QWidget*>("sqlResultFooter");
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    QVERIFY(editor && workspace && theme && footer && profiles);
    editor->setConnectionTarget(quint64{0xF00D}, "Unavailable target");
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);

    choscordb::SavedProfile profile;
    profile.id = "sidebar-only";
    profile.name = "Sidebar Only";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 8200);
    QTRY_COMPARE(profiles->count(), 1);
    QSignalSpy opened(workspace, &choscordb::QueryWorkspace::connectionReady);
    QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                      profiles->visualItemRect(profiles->connectionItem(0)).center());
    QTRY_COMPARE(opened.count(), 1);
    QTRY_VERIFY(window.browsingConnection().has_value());
    QVERIFY(editor->connectionTarget() == quint64{0xF00D});
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    const auto browsingId = *window.browsingConnection();
    for (const auto mode :
         {choscordb::design::ThemeMode::Light, choscordb::design::ThemeMode::Dark}) {
        theme->setMode(mode);
        const auto colors = theme->resolvedTheme().colors;
        QCOMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(colors).fill);
        QVERIFY(choscordb::design::contrastRatio(colors.textDefault, colors.elevated) >= 4.5);
        editor->setConnectionTarget(browsingId, "Sidebar Only");
        QCOMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(colors).fill);
        QVERIFY(choscordb::design::contrastRatio(colors.textDefault, colors.elevated) >= 4.5);
        editor->setConnectionTarget(quint64{0xF00D}, "Unavailable target");
    }
    editor->setConnectionTarget(browsingId, "Sidebar Only");
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    QVERIFY(workspace->adapter()->disconnectConnection(browsingId));
    QTRY_COMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    QSignalSpy reconnected(workspace, &choscordb::QueryWorkspace::connectionReady);
    workspace->connectSqlite(":memory:");
    QTRY_COMPARE(reconnected.count(), 1);
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    editor->setConnectionTarget(reconnected.at(0).at(0).toULongLong(), "Reconnected");
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    editor->setConnectionTarget(quint64{0xF00D}, "Unavailable target");
    theme->setForcedContrast(true);
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    QCOMPARE(footer->accessibleName(), QString("Status"));
    QVERIFY(!footer->accessibleDescription().isEmpty());
    QVERIFY(choscordb::design::contrastRatio(theme->resolvedTheme().colors.textDefault,
                                             footer->palette().color(QPalette::Window)) >= 4.5);
    editor->setConnectionTarget(reconnected.at(0).at(0).toULongLong(), "Reconnected");
    QCOMPARE(footer->palette().color(QPalette::Window),
             choscordb::design::secondaryBanner(theme->resolvedTheme().colors).fill);
    QCOMPARE(footer->accessibleName(), QString("Status"));
}

void ModernUiTest::savedProfileSelectionKeepsEditorTargetAndShowsMultipleTrees() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    QVERIFY(workspace && profiles && tree && tabs);
    const auto currentTarget = [tabs]() -> std::optional<quint64> {
        const auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        return editor ? editor->connectionTarget() : std::nullopt;
    };
    QSignalSpy opened(workspace, &choscordb::QueryWorkspace::connectionReady);
    choscordb::SavedProfile profile;
    profile.id = "browse-alpha";
    profile.name = "Browse Alpha";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 8101);
    profile.id = "browse-beta";
    profile.name = "Browse Beta";
    workspace->adapter()->saveProfile(profile, 8102);
    QTRY_COMPARE(profiles->count(), 2);
    auto click = [profiles](const QString& name) {
        for (int row = 0; row < profiles->count(); ++row)
            if (profiles->connectionItem(row)->text(0).startsWith(name)) {
                QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                                  profiles->visualItemRect(profiles->connectionItem(row)).center());
                return;
            }
    };
    click("Browse Alpha");
    QTRY_VERIFY(window.browsingConnection().has_value());
    const auto first = *window.browsingConnection();
    QTRY_COMPARE(tree->model()->rowCount(), 1);
    QVERIFY(tree->model()->index(0, 0).data().toString().contains("Browse Alpha"));
    const auto editorTarget = currentTarget();
    click("Browse Beta");
    QTRY_COMPARE(tree->model()->rowCount(), 2);
    QTRY_COMPARE(opened.count(), 2);
    QVERIFY(tree->model()->index(0, 0).data().toString().contains("Browse Alpha"));
    QVERIFY(tree->model()->index(1, 0).data().toString().contains("Browse Beta"));
    QVERIFY(profiles->connectionItem(0)->isSelected());
    QVERIFY(profiles->connectionItem(1)->isSelected());
    QCOMPARE(currentTarget(), editorTarget);
    click("Browse Alpha");
    QTRY_COMPARE(tree->model()->rowCount(), 1);
    QVERIFY(tree->model()->index(0, 0).data().toString().contains("Browse Beta"));
    QVERIFY(!profiles->connectionItem(0)->isSelected());
    QVERIFY(profiles->connectionItem(1)->isSelected());
    QVERIFY(workspace->liveConnectionLabel(first).has_value());
    click("Browse Alpha");
    QTRY_COMPARE(tree->model()->rowCount(), 2);
    QCOMPARE(opened.count(), 2);
    QVERIFY(workspace->liveConnectionLabel(first).has_value());
    profiles->setCurrentItem(profiles->connectionItem(1), 0, QItemSelectionModel::NoUpdate);
    profiles->setFocus();
    QTest::keyClick(profiles, Qt::Key_Return);
    QTRY_COMPARE(tree->model()->rowCount(), 1);
    QVERIFY(profiles->connectionItem(0)->isSelected());
    QVERIFY(!profiles->connectionItem(1)->isSelected());
    profiles->setCurrentItem(profiles->connectionItem(0), 0, QItemSelectionModel::NoUpdate);
    QTest::keyClick(profiles, Qt::Key_Space);
    QTRY_COMPARE(tree->model()->rowCount(), 0);
    QVERIFY(!profiles->connectionItem(0)->isSelected());
    click("Browse Beta");
    click("Browse Alpha");
    QTRY_COMPARE(tree->model()->rowCount(), 2);
    QVERIFY(tree->model()->index(0, 0).data().toString().contains("Browse Alpha"));
    QVERIFY(tree->model()->index(1, 0).data().toString().contains("Browse Beta"));
    QCOMPARE(opened.count(), 2);
    QVERIFY(workspace->adapter()->disconnectConnection(first));
    QTRY_COMPARE(tree->model()->rowCount(), 1);
    QVERIFY(tree->model()->index(0, 0).data().toString().contains("Browse Beta"));
    QVERIFY(!profiles->connectionItem(0)->isSelected());
    QVERIFY(profiles->connectionItem(1)->isSelected());
}

void ModernUiTest::savedProfileSelectionSurvivesRefreshEditAndDeletionOnlyForExistingIds() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const auto store = directory.filePath("profiles.sqlite");
    {
        choscordb::MainWindow window(nullptr, store);
        window.show();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
        auto* tree = window.findChild<QTreeView*>("databaseNavigator");
        QVERIFY(workspace && profiles && tree);
        choscordb::SavedProfile alpha;
        alpha.id = "stable-alpha";
        alpha.name = "Stable Alpha";
        alpha.path = ":memory:";
        auto beta = alpha;
        beta.id = "stable-beta";
        beta.name = "Stable Beta";
        workspace->adapter()->saveProfile(alpha, 8120);
        workspace->adapter()->saveProfile(beta, 8121);
        QTRY_COMPARE(profiles->count(), 2);
        auto find = [profiles](const QString& id) -> QTreeWidgetItem* {
            for (int row = 0; row < profiles->count(); ++row) {
                auto* item = profiles->connectionItem(row);
                const QVariant data = item->data(0, Qt::UserRole);
                if (data.value<choscordb::SavedProfile>().id == id)
                    return item;
            }
            return nullptr;
        };
        for (const auto& id : {alpha.id, beta.id}) {
            auto* item = find(id);
            QVERIFY(item);
            QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                              profiles->visualItemRect(item).center());
        }
        QTRY_COMPARE(tree->model()->rowCount(), 2);
        window.findChild<QAction*>("refreshSidebar")->trigger();
        QTRY_VERIFY(find(alpha.id) && find(beta.id));
        QVERIFY(find(alpha.id)->isSelected());
        QVERIFY(find(beta.id)->isSelected());
        beta.name = "Edited Beta";
        workspace->adapter()->saveProfile(beta, 8122);
        QTRY_VERIFY(find(beta.id) && find(beta.id)->text(0) == "Edited Beta");
        QVERIFY(find(alpha.id)->isSelected());
        QVERIFY(find(beta.id)->isSelected());
        workspace->adapter()->deleteProfile(alpha.id, 8123);
        QTRY_COMPARE(profiles->count(), 1);
        const QVariant remaining = profiles->connectionItem(0)->data(0, Qt::UserRole);
        QCOMPARE(remaining.value<choscordb::SavedProfile>().id, beta.id);
        QVERIFY(profiles->connectionItem(0)->isSelected());
        QTRY_COMPARE(tree->model()->rowCount(), 1);
        QVERIFY(tree->model()->index(0, 0).data().toString().contains("Edited Beta"));
    }
    choscordb::MainWindow restarted(nullptr, store);
    restarted.show();
    auto* profiles = restarted.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* tree = restarted.findChild<QTreeView*>("databaseNavigator");
    QTRY_COMPARE(profiles->count(), 1);
    QVERIFY(!profiles->connectionItem(0)->isSelected());
    QCOMPARE(tree->model()->rowCount(), 0);
}

void ModernUiTest::failedSidebarOpenShowsReasonAndClearsBrowseSelection() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    QVERIFY(workspace && profiles);
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::SavedProfile profile;
    profile.id = "broken-sidebar";
    profile.name = "Broken Sidebar";
    profile.path = directory.filePath("missing/database.sqlite");
    workspace->adapter()->saveProfile(profile, 8103);
    QTRY_COMPARE(profiles->count(), 1);
    QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                      profiles->visualItemRect(profiles->connectionItem(0)).center());
    QTRY_VERIFY(toastMessage(&window).contains("Broken Sidebar"));
    QVERIFY(toastMessage(&window).contains("unable to open", Qt::CaseInsensitive));
    QVERIFY(!toastMessage(&window).contains("notices"));
    QVERIFY(!window.browsingConnection().has_value());
    QVERIFY(!profiles->connectionItem(0)->isSelected());
}

void ModernUiTest::failedSidebarOpenRestoresLastSuccessfulProfile() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    QVERIFY(workspace && profiles && tree);
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::SavedProfile valid;
    valid.id = "valid-browse";
    valid.name = "Valid Browse";
    valid.path = ":memory:";
    workspace->adapter()->saveProfile(valid, 8104);
    auto broken = valid;
    broken.id = "invalid-browse";
    broken.name = "Invalid Browse";
    broken.path = directory.filePath("missing/database.sqlite");
    workspace->adapter()->saveProfile(broken, 8105);
    QTRY_COMPARE(profiles->count(), 2);
    auto click = [profiles](const QString& name) {
        for (int row = 0; row < profiles->count(); ++row)
            if (profiles->connectionItem(row)->text(0).startsWith(name)) {
                QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                                  profiles->visualItemRect(profiles->connectionItem(row)).center());
                return;
            }
    };
    click("Valid Browse");
    QTRY_VERIFY(window.browsingConnection().has_value());
    const auto validId = *window.browsingConnection();
    click("Invalid Browse");
    QTRY_VERIFY(toastMessage(&window).contains("Invalid Browse"));
    QCOMPARE(window.browsingConnection(), std::optional<quint64>(validId));
    auto* validItem = profiles->connectionItem(0)->text(0).startsWith("Valid Browse")
                          ? profiles->connectionItem(0)
                          : profiles->connectionItem(1);
    auto* invalidItem = validItem == profiles->connectionItem(0) ? profiles->connectionItem(1)
                                                                 : profiles->connectionItem(0);
    QVERIFY(validItem->isSelected());
    QVERIFY(!invalidItem->isSelected());
    QTRY_COMPARE(tree->model()->rowCount(), 1);
    QVERIFY(tree->model()->index(0, 0).data().toString().contains("Valid Browse"));
}

void ModernUiTest::rejectedSidebarOpenKeepsOtherRootsAndShowsOneReason() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    QVERIFY(workspace && profiles && tree);
    QSignalSpy opened(workspace, &choscordb::QueryWorkspace::connectionReady);
    choscordb::SavedProfile alpha;
    alpha.id = "accepted-sidebar";
    alpha.name = "Accepted Sidebar";
    alpha.path = ":memory:";
    auto beta = alpha;
    beta.id = "rejected-sidebar";
    beta.name = "Rejected Sidebar";
    workspace->adapter()->saveProfile(alpha, 8110);
    workspace->adapter()->saveProfile(beta, 8111);
    QTRY_COMPARE(profiles->count(), 2);
    auto click = [profiles](const QString& name) {
        for (int row = 0; row < profiles->count(); ++row)
            if (profiles->connectionItem(row)->text(0) == name) {
                QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                                  profiles->visualItemRect(profiles->connectionItem(row)).center());
                return;
            }
    };
    click(alpha.name);
    QTRY_COMPARE(tree->model()->rowCount(), 1);
    QTRY_COMPARE(opened.count(), 1);
    QTRY_VERIFY(window.browsingConnection().has_value());
    const auto first = *window.browsingConnection();
    workspace->setExternalWork(true);
    click(beta.name);
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(toast);
    QTRY_VERIFY(toast->text().contains(beta.name));
    QVERIFY(toast->text().contains("Finish or cancel active database work"));
    QVERIFY(!toast->text().contains("notices"));
    QCOMPARE(window.browsingConnection(), std::optional<quint64>(first));
    QCOMPARE(tree->model()->rowCount(), 1);
    QCOMPARE(opened.count(), 1);
    QVERIFY(profiles->connectionItem(0)->isSelected());
    QVERIFY(!profiles->connectionItem(1)->isSelected());
    workspace->setExternalWork(false);
}

void ModernUiTest::removedPendingSidebarOpenCannotRestoreItsRoot() {
    choscordb::MainWindow window;
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    QVERIFY(theme);
    theme->setReducedMotion(false);
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* tree = window.findChild<QTreeView*>("databaseNavigator");
    auto* filter = window.findChild<QLineEdit*>("navigatorFilter");
    auto* section = window.findChild<QWidget*>("sidebarObjectsSection");
    QVERIFY(section);
    auto* busy = section->findChild<choscordb::design::Spinner*>("sidebarSectionBusy");
    auto* toast = window.findChild<choscordb::ToastRegion*>("toastRegion");
    QVERIFY(workspace && profiles && tree && filter && busy && toast);
    QVERIFY(busy->isHidden());
    QVERIFY(!filter->isEnabled());
    choscordb::SavedProfile alpha;
    alpha.id = "visible-session";
    alpha.name = "Alpha Visible Session";
    alpha.path = ":memory:";
    auto beta = alpha;
    beta.id = "removed-attempt";
    beta.name = "Beta Removed Attempt";
    workspace->adapter()->saveProfile(alpha, 8130);
    workspace->adapter()->saveProfile(beta, 8131);
    QTRY_COMPARE(profiles->count(), 2);
    QSignalSpy opened(workspace, &choscordb::QueryWorkspace::connectionReady);
    auto click = [profiles](int row) {
        QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                          profiles->visualItemRect(profiles->connectionItem(row)).center());
    };
    click(0);
    QTRY_COMPARE(opened.count(), 1);
    QVERIFY(busy->isHidden());
    QVERIFY(filter->isEnabled());
    click(1);
    QCOMPARE(tree->model()->rowCount(), 2);
    QCOMPARE(tree->model()->index(1, 0).data(choscordb::NavigatorModel::StatusRole).toInt(),
             int(choscordb::RowStatusKind::Loading));
    filter->setText("needle");
    QTRY_VERIFY(!busy->isHidden());
    QCOMPARE(busy->accessibleName(), QString("Searching objects…"));
    QVERIFY(busy->isTurning());
    filter->clear();
    QVERIFY(busy->isHidden());
    QVERIFY(!toast->text().contains("Search", Qt::CaseInsensitive));
    click(1);
    QCOMPARE(tree->model()->rowCount(), 1);
    QVERIFY(!profiles->connectionItem(1)->isSelected());
    QTRY_COMPARE(opened.count(), 2);
    QCOMPARE(tree->model()->rowCount(), 1);
    QVERIFY(!profiles->connectionItem(1)->isSelected());
    QVERIFY(busy->isHidden());
    click(1);
    QTRY_COMPARE(tree->model()->rowCount(), 2);
    QCOMPARE(opened.count(), 2);
}

void ModernUiTest::savedConnectionMenuDuplicatesTheChosenProfileWithoutConnecting() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    choscordb::SavedProfile profile;
    profile.id = "alpha";
    profile.name = "Alpha";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 991);
    profile.id = "beta";
    profile.name = "Beta";
    workspace->adapter()->saveProfile(profile, 992);
    QTRY_COMPARE(profiles->count(), 2);
    QTreeWidgetItem* chosen = nullptr;
    for (int i = 0; i < profiles->count(); ++i)
        if (profiles->connectionItem(i)->text(0).startsWith("Beta"))
            chosen = profiles->connectionItem(i);
    QVERIFY(chosen);
    QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
    const auto position = profiles->visualItemRect(chosen).center();
    QContextMenuEvent event(QContextMenuEvent::Mouse, position,
                            profiles->viewport()->mapToGlobal(position));
    QApplication::sendEvent(profiles->viewport(), &event);
    auto* menu = window.findChild<QMenu*>("savedConnectionMenu");
    QVERIFY(menu);
    QTRY_VERIFY(menu->isVisible());
    QVERIFY(!chosen->isSelected());
    const QPoint panel =
        menu->mapToGlobal(QPoint()) + QPoint(choscordb::design::detail::menuShadowMargin(),
                                             choscordb::design::detail::menuShadowMargin());
    QCOMPARE(panel, event.globalPos());
    auto* duplicate = menuAction(menu, "duplicateSavedConnection");
    QVERIFY(duplicate);
    auto* remove = menuAction(menu, "deleteSavedConnection");
    QVERIFY(remove);
    const auto removeAt = menu->actions().indexOf(remove);
    QCOMPARE(removeAt, menu->actions().size() - 1);
    QVERIFY(menu->actions().at(removeAt - 1)->isSeparator());
    duplicate->trigger();
    menu->close();
    QTRY_COMPARE(profiles->count(), 3);
    bool found = false;
    for (int i = 0; i < profiles->count(); ++i)
        found |= profiles->connectionItem(i)->text(0).startsWith("Beta copy");
    QVERIFY(found);
    QCOMPARE(connected.count(), 0);
    auto* dialog = window.findChild<QDialog*>("profileDialog");
    QTRY_VERIFY(dialog->findChild<QLabel*>("profileStatus")->text().startsWith("Save this copy"));
    QVERIFY(toastMessage(&window).isEmpty());
    dialog->reject();
    QTRY_COMPARE(profiles->count(), 2);
    QVERIFY(toastMessage(&window).isEmpty());
}

void ModernUiTest::deletedConnectionComesBackWithUndo() {
    choscordb::MainWindow window;
    window.show();
    QTRY_VERIFY(mainWindowReady(window));
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    choscordb::SavedProfile profile;
    profile.id = "alpha";
    profile.name = "Alpha";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 993);
    QTRY_COMPARE(profiles->count(), 1);
    const auto position = profiles->visualItemRect(profiles->connectionItem(0)).center();
    emit profiles->customContextMenuRequested(position);
    auto* menu = window.findChild<QMenu*>("savedConnectionMenu");
    QVERIFY(menu);
    const auto prompt = confirmNextPrompt();
    menuAction(menu, "deleteSavedConnection")->trigger();
    QCOMPARE(*prompt, QString("Delete connection"));
    QVERIFY(!window.findChild<QDialog*>("profileDialog"));
    QTRY_COMPARE(profiles->count(), 0);
    QPushButton* undo = nullptr;
    QTRY_VERIFY((undo = window.findChild<QPushButton*>("toastAction")) && undo->isVisible());
    undo->click();
    QTRY_COMPARE(profiles->count(), 1);
    QCOMPARE(choscordb::ConnectionTree::profile(*profiles->connectionItem(0)).id, QString("alpha"));
}

void ModernUiTest::aNewQueryTabSkipsTheNumbersOfOpenTabs() {
    choscordb::MainWindow window;
    window.show();
    auto* newQuery = window.findChild<QAction*>("newQuery");
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    newQuery->trigger();
    const auto number = tabs->tabText(tabs->currentIndex()).section(' ', -1).toInt();
    tabs->currentWidget()->setProperty("documentTitle",
                                       QString("Untitled query %1").arg(number + 1));
    newQuery->trigger();
    QCOMPARE(tabs->tabText(tabs->currentIndex()), QString("Untitled query %1").arg(number + 2));
}

void ModernUiTest::closingAChangedQueryCanSaveIt() {
    QTemporaryDir directory;
    const auto path = directory.filePath("report.sql");
    choscordb::MainWindow window;
    window.show();
    window.findChild<QAction*>("newQuery")->trigger();
    auto* tabs = window.findChild<QTabWidget*>("editorTabs");
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
    QVERIFY(editor);
    QSignalSpy saved(editor, &choscordb::SqlEditor::fileSaved);
    editor->saveFile(path);
    QTRY_COMPARE(saved.count(), 1);
    editor->setText("SELECT 42");
    const auto close = [&](const QString& answer) {
        QString title;
        QTimer poll;
        connect(&poll, &QTimer::timeout, this, [&] {
            for (auto* widget : QApplication::allWidgets())
                if (auto* box = qobject_cast<QMessageBox*>(widget); box && box->isVisible())
                    for (auto* button : box->buttons())
                        if (title.isEmpty() && button->text() == answer) {
                            title = box->windowTitle();
                            button->click();
                            return;
                        }
        });
        poll.start(5);
        emit tabs->tabCloseRequested(tabs->currentIndex());
        return title;
    };
    QCOMPARE(close("Cancel"), QString("Save changes?"));
    QCOMPARE(tabs->count(), 1);
    QCOMPARE(close("Save"), QString("Save changes?"));
    QTRY_COMPARE(tabs->count(), 0);
    QFile file(path);
    QVERIFY(file.open(QIODevice::ReadOnly));
    QCOMPARE(file.readAll(), QByteArray("SELECT 42"));
}

void ModernUiTest::sidebarFiltersWaitForTypingAndHaveAClearButton() {
    choscordb::MainWindow window;
    window.show();
    auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
    auto* profiles = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    choscordb::SavedProfile profile;
    profile.id = "filter-session";
    profile.name = "Filter Session";
    profile.path = ":memory:";
    workspace->adapter()->saveProfile(profile, 8140);
    QTRY_COMPARE(profiles->count(), 1);
    QSignalSpy opened(workspace, &choscordb::QueryWorkspace::connectionReady);
    QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                      profiles->visualItemRect(profiles->connectionItem(0)).center());
    QTRY_COMPARE(opened.count(), 1);
    for (const auto* name : {"navigatorFilter", "sidebarSavedSearch", "sidebarHistorySearch"}) {
        auto* field = window.findChild<choscordb::FilterField*>(name);
        QVERIFY2(field, name);
        auto* clear = field->findChild<QPushButton*>("filterFieldClear");
        QVERIFY2(clear, name);
        QVERIFY(clear->isHidden());
        QSignalSpy changed(field, &choscordb::FilterField::filterChanged);
        field->setFocus();
        QTest::keyClicks(field, "ord");
        QCOMPARE(changed.count(), 0);
        QVERIFY(!clear->isHidden());
        QCoreApplication::processEvents();
        const auto clearRect = clear->geometry();
        QVERIFY2(
            qAbs(clearRect.center().y() - field->rect().center().y()) <= 1,
            qPrintable(
                QString("%1 vs %2").arg(clearRect.center().y()).arg(field->rect().center().y())));
        QVERIFY2(field->width() - clearRect.right() - 1 >=
                     choscordb::design::spacing(choscordb::design::Spacing::Two),
                 qPrintable(QString::number(field->width() - clearRect.right() - 1)));
        QTRY_COMPARE(changed.count(), 1);
        QCOMPARE(changed.last().at(0).toString(), QString("ord"));
        clear->click();
        QVERIFY(field->text().isEmpty());
        QCOMPARE(changed.count(), 2);
        QCOMPARE(changed.last().at(0).toString(), QString());
        QVERIFY(clear->isHidden());
    }
}

void ModernUiTest::layoutRestoresTheSidebarTabAndVisibility() {
    QTemporaryDir directory;
    const auto path = directory.filePath("layout.sqlite");
    {
        choscordb::MainWindow window(nullptr, path);
        window.show();
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        QTRY_VERIFY(appearance->isReady());
        window.findChild<QPushButton*>("sidebarHistory")->click();
        window.findChild<QAction*>("toggleSidebar")->trigger();
        QTRY_COMPARE(appearance->persisted().sidebarTab, quint8(2));
        QTRY_VERIFY(!appearance->persisted().navigatorVisible);
    }
    choscordb::MainWindow restored(nullptr, path);
    restored.show();
    QTRY_VERIFY(restored.findChild<choscordb::AppearanceController*>()->isReady());
    QCOMPARE(restored.findChild<QStackedWidget*>("sidebarPanels")->currentIndex(), 2);
    QVERIFY(restored.findChild<QPushButton*>("sidebarHistory")->isChecked());
    QVERIFY(!restored.findChild<QAction*>("toggleSidebar")->isChecked());
    QVERIFY(!restored.findChild<QDockWidget*>("navigator")->isVisible());
}

void ModernUiTest::layoutRestoresResultColumnWidthsAfterARestart() {
    QTemporaryDir directory;
    const auto path = directory.filePath("layout.sqlite");
    const auto connectEditor = [](choscordb::MainWindow& window) {
        window.findChild<QAction*>("showSql")->trigger();
        QCoreApplication::processEvents();
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        workspace->connectSqlite(":memory:");
        if (!QTest::qWaitFor([workspace] { return workspace->liveConnections().size() == 1; }))
            return static_cast<choscordb::SqlEditor*>(nullptr);
        const auto live = workspace->liveConnections().constFirst();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        editor->setConnectionTarget(live.id, live.label);
        return editor;
    };
    const auto runQuery = [](choscordb::MainWindow& window, choscordb::SqlEditor* editor,
                             const QString& sql, const QString& firstColumn) {
        editor->setText(sql);
        auto* run = window.findChild<QAction*>("runStatement");
        if (!QTest::qWaitFor([run] { return run->isEnabled(); }))
            return static_cast<QTableView*>(nullptr);
        run->trigger();
        QTableView* grid = nullptr;
        const bool shown = QTest::qWaitFor([&window, &grid, &firstColumn] {
            for (auto* candidate : window.findChildren<QTableView*>("queryResults"))
                if (candidate->isVisible() && candidate->model()->rowCount() == 1 &&
                    candidate->model()->headerData(0, Qt::Horizontal).toString() == firstColumn)
                    grid = candidate;
            return grid != nullptr;
        });
        return shown ? grid : nullptr;
    };
    const QString customers("SELECT 1 AS customer_name, 2 AS total");
    {
        choscordb::MainWindow window(nullptr, path);
        window.show();
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        QTRY_VERIFY(appearance->isReady());
        auto* editor = connectEditor(window);
        QVERIFY(editor);
        auto* grid = runQuery(window, editor, customers, "customer_name");
        QVERIFY(grid);
        grid->horizontalHeader()->resizeSection(0, 211);
        grid->horizontalHeader()->resizeSection(1, 150);
        grid->horizontalHeader()->resizeSection(0, 237);
        QVERIFY(runQuery(window, editor, "SELECT 3 AS region", "region"));
        const QList<QPair<QString, quint32>> changed{{"total", 150}, {"customer_name", 237}};
        QTRY_COMPARE(appearance->persisted().resultColumnWidths, changed);
    }
    choscordb::MainWindow restored(nullptr, path);
    restored.show();
    QTRY_VERIFY(restored.findChild<choscordb::AppearanceController*>()->isReady());
    auto* editor = connectEditor(restored);
    QVERIFY(editor);
    auto* grid = runQuery(restored, editor, customers, "customer_name");
    QVERIFY(grid);
    QTRY_COMPARE(grid->columnWidth(0), 237);
    QCOMPARE(grid->columnWidth(1), 150);
}
