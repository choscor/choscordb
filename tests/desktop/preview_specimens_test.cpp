#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/control_style.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/field/field.h"
#include "design_system/icons.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/navigation_profile_row/navigation_profile_row.h"
#include "design_system/right_sheet/right_sheet.h"
#include "design_system/tabs/segmented_control.h"
#include "design_system/tabs/tab_add_corner.h"
#include "design_system/tabs/tabs_style.h"
#include "design_system/text/text.h"
#include "design_system/toast_region/toast_region.h"
#include "design_system/tree/navigation_tree_view.h"
#include "models/navigator_model.h"
#include "models/result_table_model.h"
#include "preview_test.h"
#include "preview_test_helpers.h"
#include "tools/preview/preview_window.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemView>
#include <QApplication>
#include <QCheckBox>
#include <QComboBox>
#include <QCompleter>
#include <QContextMenuEvent>
#include <QDateTimeEdit>
#include <QDialog>
#include <QDir>
#include <QDockWidget>
#include <QDoubleSpinBox>
#include <QFile>
#include <QFocusEvent>
#include <QGraphicsOpacityEffect>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QHelpEvent>
#include <QImage>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QPainter>
#include <QPlainTextEdit>
#include <QProcess>
#include <QProgressBar>
#include <QPushButton>
#include <QRadioButton>
#include <QScreen>
#include <QScrollArea>
#include <QScrollBar>
#include <QSpinBox>
#include <QSplitter>
#include <QSvgRenderer>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTableWidget>
#include <QTemporaryDir>
#include <QTextBlock>
#include <QTextEdit>
#include <QToolBar>
#include <QToolButton>
#include <QTreeView>
#include <QWheelEvent>
#include <QtTest>
#include <cstring>

void PreviewTest::codePreviewTextAreaUsesSharedVariantInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("textareas"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* code = host->findChild<QPlainTextEdit*>("previewCodePreview");
        QVERIFY(code);
        QVERIFY(code->isVisible());
        QVERIFY(code->isReadOnly());
        QCOMPARE(code->property("designRole").toString(), QString("codePreview"));
        QCOMPARE(code->frameShape(), QFrame::NoFrame);
        QVERIFY(code->toPlainText().contains("CREATE TABLE example"));
        QCOMPARE(code->viewport()->geometry().top(), 0);
        QCOMPARE(code->viewport()->geometry().left(), 0);
    }
}
void PreviewTest::workspaceToolbarSpecimenUsesSurfaceInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("toolbar"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* toolbar = host->findChild<QToolBar*>("previewWorkspaceToolbar");
        QVERIFY(toolbar && toolbar->isVisible());
        QCOMPARE(toolbar->property("designToolbarVariant").toString(), QString("workspace"));
        auto* surface = toolbar->parentWidget();
        QCOMPARE(surface->property("designToolbarSurface").toString(), QString("workspace"));
        const auto sample =
            toolbar->mapTo(surface, QPoint(toolbar->width() - 20, toolbar->height() / 2));
        QCOMPARE(surface->grab().toImage().pixelColor(sample),
                 choscordb::design::resolvedThemeForWidget(*toolbar).colors.base);
    }
}

void PreviewTest::displayedIconsRasterizeAtTargetScale_data() {
    QTest::addColumn<int>("size");
    QTest::addColumn<qreal>("scale");
    for (const int size : {choscordb::design::dimension(choscordb::design::Dimension::IconSmall),
                           choscordb::design::dimension(choscordb::design::Dimension::Icon)}) {
        for (const qreal scale : {qreal(1), qreal(1.5), qreal(2)})
            QTest::newRow(qPrintable(QString("%1px-%2x").arg(size).arg(scale))) << size << scale;
    }
}

void PreviewTest::displayedIconsRasterizeAtTargetScale() {
    QFETCH(int, size);
    QFETCH(qreal, scale);
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("icons"));
    auto* host = window.findChild<QWidget*>("previewLight");
    auto* display = host->findChild<QWidget*>(QString("icon-database-%1").arg(size));
    QVERIFY(display);
    display->setFixedSize(size, size);
    display->ensurePolished();
    const auto physical = QSizeF(size * scale, size * scale).toSize();
    QImage actual(physical, QImage::Format_ARGB32_Premultiplied);
    actual.setDevicePixelRatio(scale);
    actual.fill(Qt::transparent);
    QPainter painter(&actual);
    display->render(&painter, QPoint{}, QRegion{}, QWidget::DrawChildren);
    painter.end();
    QCOMPARE(actual.pixelColor(0, 0).alpha(), 0);

    QImage expected(physical, QImage::Format_ARGB32_Premultiplied);
    expected.setDevicePixelRatio(scale);
    expected.fill(Qt::transparent);
    QPainter vectorPainter(&expected);
    QSvgRenderer reference(QByteArrayLiteral(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\" fill=\"#171717\"><pa"
        "th d=\"M128,24C74.17,24,32,48.6,32,80v96c0,31.4,42.17,56,96,56s96-24.6,96-56V80C2"
        "24,48.6,181.83,24,128,24Zm80,104c0,9.62-7.88,19.43-21.61,26.92C170.93,163.35,150"
        ".19,168,128,168s-42.93-4.65-58.39-13.08C55.88,147.43,48,137.62,48,128V111.36c17."
        "06,15,46.23,24.64,80,24.64s62.94-9.68,80-24.64ZM69.61,53.08C85.07,44.65,105.81,4"
        "0,128,40s42.93,4.65,58.39,13.08C200.12,60.57,208,70.38,208,80s-7.88,19.43-21.61,"
        "26.92C170.93,115.35,150.19,120,128,120s-42.93-4.65-58.39-13.08C55.88,99.43,48,89"
        ".62,48,80S55.88,60.57,69.61,53.08ZM186.39,202.92C170.93,211.35,150.19,216,128,21"
        "6s-42.93-4.65-58.39-13.08C55.88,195.43,48,185.62,48,176V159.36c17.06,15,46.23,24"
        ".64,80,24.64s62.94-9.68,80-24.64V176C208,185.62,200.12,195.43,186.39,202.92Z\"/><"
        "/svg>"));
    reference.render(&vectorPainter, QRectF(0, 0, size, size));
    vectorPainter.end();
    QCOMPARE(actual, expected);
}

void PreviewTest::iconsShowNamedProductionAssetsAtSupportedSizes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("icons"));
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        QVERIFY(host);
        for (const auto* name :
             {"database", "grid-four", "square", "copy", "postgresql", "sqlite", "mysql"}) {
            QVERIFY(host->findChildren<QLabel*>(QString("icon-%1-24").arg(name)).isEmpty());
            for (int size : {choscordb::design::dimension(choscordb::design::Dimension::IconSmall),
                             choscordb::design::dimension(choscordb::design::Dimension::Icon)}) {
                const auto icons =
                    host->findChildren<QLabel*>(QString("icon-%1-%2").arg(name).arg(size));
                QCOMPARE(icons.size(), 1);
                auto* icon = icons.front();
                QCOMPARE(icon->sizeHint(), QSize(size, size));
                QCOMPARE(icon->accessibleName(), QString("%1 · %2 pixels").arg(name).arg(size));
            }
        }
    }
}

void PreviewTest::examplesOpenActualDismissibleSurfaces() {
    choscordb::design::PreviewWindow window;
    window.show();
    QVERIFY(window.selectSpecimen("dialogs"));
    auto* light = window.findChild<QWidget*>("previewLight");
    auto* open = light->findChild<QPushButton*>("previewOpenDialog");
    QVERIFY(open);
    open->click();
    auto* dialog = previewSurface<QDialog>(light);
    QVERIFY(dialog);
    QVERIFY(dialog->isVisible());
    QCOMPARE(choscordb::design::DialogPresentation::activeDialog(), dialog);
    QTest::keyClick(dialog, Qt::Key_Escape);
    QVERIFY(!dialog->isVisible());
    QCOMPARE(dialog->result(), int(QDialog::Rejected));
    QVERIFY(window.selectSpecimen("menus"));
    auto* menuButton = light->findChild<QPushButton*>("previewOpenMenu");
    QVERIFY(menuButton);
    menuButton->click();
    auto* menu = previewSurface<QMenu>(light, "previewOpenMenu");
    QVERIFY(menu);
    QVERIFY(menu->isVisible());
    QTest::keyClick(menu, Qt::Key_Escape);
    QVERIFY(!menu->isVisible());
}

void PreviewTest::fieldSpecimenRetainsEditingAndValidationStates() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("fields"));
    auto* light = window.findChild<QWidget*>("previewLight");
    auto* editable = light->findChild<QLineEdit*>("field-editable");
    QVERIFY(editable);
    QCOMPARE(editable->font().weight(), int(QFont::Normal));
    QTest::keyClicks(editable, "analyst");
    QCOMPARE(editable->text(), QString("analyst"));
    QCOMPARE(editable->font().weight(), int(QFont::Normal));
    auto* password = light->findChild<QLineEdit*>("field-password");
    QVERIFY(password);
    QCOMPARE(password->echoMode(), QLineEdit::Password);
    auto* toggle = password->findChild<QAction*>("field-password-toggle");
    QVERIFY(toggle);
    auto* iconButton = password->findChild<QToolButton*>();
    QVERIFY(iconButton);
    window.show();
    QCoreApplication::processEvents();
    QVERIFY(qAbs(iconButton->geometry().center().y() - password->rect().center().y()) <= 1);
    const auto hiddenIcon = toggle->icon().pixmap(16, 16).toImage();
    QVERIFY(!hiddenIcon.isNull());
    toggle->trigger();
    QCOMPARE(password->echoMode(), QLineEdit::Normal);
    const auto shownIcon = toggle->icon().pixmap(16, 16).toImage();
    QVERIFY(!shownIcon.isNull());
    QVERIFY(hiddenIcon != shownIcon);
    toggle->trigger();
    QCOMPARE(password->echoMode(), QLineEdit::Password);
    QCOMPARE(toggle->icon().pixmap(16, 16).toImage(), hiddenIcon);
    auto* readOnly = light->findChild<QLineEdit*>("field-readonly");
    QVERIFY(readOnly);
    QVERIFY(readOnly->isReadOnly());
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        QVERIFY(host);
        auto* invalid = host->findChild<QLineEdit*>("field-invalid");
        QVERIFY(invalid);
        QVERIFY(invalid->property("invalid").toBool());
        auto* validation = dynamic_cast<choscordb::design::FieldValidation*>(
            host->findChild<QWidget*>("field-validation"));
        QVERIFY(validation);
        QCOMPARE(validation->control(), invalid);
        QCOMPARE(validation->error(), QString("A value is required."));
        QCOMPARE(invalid->accessibleDescription(), QString("A value is required."));
        auto* error = validation->findChild<QLabel*>();
        QVERIFY(error);
        QCOMPARE(error->text(), QString("A value is required."));
        QCOMPARE(error->property("designRole").toString(), QString("fieldError"));
        QVERIFY(error->isVisible());
    }
}

void PreviewTest::sidebarTabSpecimenUsesProductionContextInBothThemes() {
    using namespace choscordb::design;
    PreviewWindow window;
    QVERIFY(window.selectSpecimen("buttons"));
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* tab = host->findChild<Button*>("previewSidebarTab");
        QVERIFY(tab);
        auto* navigator = host->findChild<QWidget*>("navigatorBody");
        QVERIFY(navigator);
        QVERIFY(navigator->findChild<QListWidget*>("savedConnections"));
        QCOMPARE(tab->buttonContext(), ButtonContext::Segment);
        QVERIFY(host->findChild<SegmentedControl*>("previewSidebarTabs"));
        QVERIFY(tab->isChecked());
    }
}

void PreviewTest::sidebarTabFocusRingSurvivesOnlyKeyboardActivation() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("buttons"));
    window.show();
    QApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* tab = host->findChild<choscordb::design::Button*>("previewSidebarTab");
        QVERIFY(tab);
        tab->setFocus(Qt::MouseFocusReason);
        auto focus = [tab](Qt::FocusReason reason) {
            QFocusEvent event(QEvent::FocusIn, reason);
            QApplication::sendEvent(tab, &event);
        };
        focus(Qt::MouseFocusReason);
        const auto mouse = visibleSurfaceSnapshot(*tab);
        focus(Qt::ActiveWindowFocusReason);
        QCOMPARE(visibleSurfaceSnapshot(*tab), mouse);
        focus(Qt::TabFocusReason);
        const auto keyboard = visibleSurfaceSnapshot(*tab);
        QVERIFY(keyboard != mouse);
        focus(Qt::ActiveWindowFocusReason);
        QCOMPARE(visibleSurfaceSnapshot(*tab), keyboard);
        focus(Qt::MouseFocusReason);
        QCOMPARE(visibleSurfaceSnapshot(*tab), mouse);
    }
}

void PreviewTest::buttonsUseProductionVariantsAndStates() {
    using namespace choscordb::design;
    PreviewWindow window;
    QVERIFY(window.selectSpecimen("buttons"));
    auto* light = window.findChild<QWidget*>("previewLight");
    auto* destructive = light->findChild<Button*>("button-normal-destructive");
    QVERIFY(destructive);
    QCOMPARE(destructive->variant(), ButtonVariant::Destructive);
    auto* pressed = light->findChild<Button*>("button-pressed-default");
    QVERIFY(pressed);
    QVERIFY(pressed->isDown());
    auto* loading = light->findChild<Button*>("button-loading-default");
    QVERIFY(loading);
    QVERIFY(loading->isLoading());
    auto* disabled = light->findChild<Button*>("button-disabled-default");
    QVERIFY(disabled);
    QVERIFY(!disabled->isEnabled());
    auto* smallest = light->findChild<Button*>("button-size-xs");
    QVERIFY(smallest);
    QCOMPARE(smallest->buttonSize(), ButtonSize::ExtraSmall);
    QCOMPARE(smallest->font().pixelSize(), typographySpec(TextStyle::Caption).pixelSize);
    QCOMPARE(pressed->font().pixelSize(), typographySpec(TextStyle::Body).pixelSize);
    auto* largest = light->findChild<Button*>("button-size-icon");
    QVERIFY(largest);
    QCOMPARE(largest->buttonSize(), ButtonSize::Icon);
    QCOMPARE(largest->size(), QSize(dimension(Dimension::Control), dimension(Dimension::Control)));
}

void PreviewTest::individualSpecimensAreSelectableAndSearchable() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.specimenIds().contains("buttons"));
    QVERIFY(window.specimenIds().contains("dialogs"));
    QVERIFY(!window.specimenIds().contains("paging"));
    QVERIFY(!window.specimenIds().contains("paging-unknown"));
    QVERIFY(window.selectSpecimen("dialogs"));
    QVERIFY(!window.selectSpecimen("missing"));
    auto* search = window.findChild<QLineEdit*>("previewSearch");
    search->setText("password");
    QCOMPARE(window.visibleSections(), QStringList({"Components"}));
}

void PreviewTest::fieldValidationIsBelowInputAndSelectInBothThemes() {
    choscordb::design::PreviewWindow window;
    for (const auto& specimen : {"fields", "selects"}) {
        QVERIFY(window.selectSpecimen(specimen));
        for (const auto& theme : {"previewLight", "previewDark"}) {
            auto* host = window.findChild<QWidget*>(theme);
            QVERIFY(host);
            auto* validated =
                dynamic_cast<choscordb::design::FieldValidation*>(host->findChild<QWidget*>(
                    specimen == QStringLiteral("fields") ? "field-validation"
                                                         : "select-validation"));
            QVERIFY(validated);
            QVERIFY(validated->control());
            QVERIFY(validated->control()->property("invalid").toBool());
            auto* message = validated->findChild<QLabel*>();
            QVERIFY(message);
            QVERIFY(!message->isHidden());
            validated->resize(300, validated->sizeHint().height());
            validated->layout()->activate();
            QVERIFY(message->geometry().top() >= validated->control()->geometry().bottom());
            validated->setError({});
            QVERIFY(!validated->control()->property("invalid").toBool());
            QVERIFY(message->isHidden());
        }
    }
}

void PreviewTest::exportsAreDeterministicAndFailuresVisible() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSection("Typography"));
    const auto first = directory.filePath("first.png");
    QVERIFY(window.exportCapture(first));
    QImage firstImage(first);
    QCOMPARE(firstImage.size(), QSize(1280, 900));
    const auto second = directory.filePath("second.png");
    QVERIFY(window.exportCapture(second));
    QCOMPARE(QImage(second), firstImage);
    const auto single = directory.filePath("single.png");
    QVERIFY(window.exportCapture(single, false));
    QCOMPARE(QImage(single).size(), QSize(640, 900));
    QVERIFY(window.selectSection("Icons"));
    const auto icons = directory.filePath("icons.png");
    QVERIFY(window.exportCapture(icons));
    QVERIFY(QImage(icons) != firstImage);
    QVERIFY(!window.exportCapture(directory.filePath("missing/capture.png")));
    auto* status = window.findChild<QLabel*>("previewExportStatus");
    QVERIFY(status);
    QVERIFY(status->text().startsWith("Could not save the capture"));
    QVERIFY(!window.selectSection("Unknown"));
}

void PreviewTest::comparisonThemesAreIndependent() {
    const auto applicationPalette = qApp->palette();
    const auto applicationStyle = qApp->styleSheet();
    choscordb::design::PreviewWindow window;
    auto* light = window.findChild<QWidget*>("previewLight");
    auto* dark = window.findChild<QWidget*>("previewDark");
    QVERIFY(light);
    QVERIFY(dark);
    QVERIFY(light->palette().color(QPalette::Window) != dark->palette().color(QPalette::Window));
    const auto darkPalette = dark->palette();
    auto changed = light->palette();
    changed.setColor(QPalette::Window, Qt::red);
    light->setPalette(changed);
    QCOMPARE(dark->palette(), darkPalette);
    QCOMPARE(qApp->palette(), applicationPalette);
    QCOMPARE(qApp->styleSheet(), applicationStyle);
}

void PreviewTest::navigationIsSearchable() {
    choscordb::design::PreviewWindow window;
    QCOMPARE(window.visibleSections(),
             QStringList({"Tokens", "Typography", "Icons", "Components"}));
    QVERIFY(window.specimenIds().contains("dialogs"));
    QVERIFY(window.specimenIds().contains("menus"));
    QVERIFY(window.specimenIds().contains("feedback"));
    QVERIFY(!window.specimenIds().contains("paging"));
    QVERIFY(!window.specimenIds().contains("results"));
    QVERIFY(!window.specimenIds().contains("connection-form"));
    QVERIFY(!window.selectSection("Compositions"));
    QVERIFY(!window.selectSection("Database UI"));
    auto* search = window.findChild<QLineEdit*>("previewSearch");
    QVERIFY(search);
    search->setText("dialog");
    QCOMPARE(window.visibleSections(), QStringList({"Components"}));
    search->setText("dataBASE");
    QVERIFY(window.visibleSections().isEmpty());
    search->clear();
    QCOMPARE(window.visibleSections().size(), 4);
}

void PreviewTest::componentFamiliesAreRendered() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("dock"));
    auto* light = window.findChild<QWidget*>("previewLight");
    QVERIFY(light->findChild<QDockWidget*>());

    QVERIFY(window.selectSpecimen("lists-navigation"));
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* tree = window.findChild<QWidget*>(name)->findChild<QTreeView*>();
        QVERIFY(tree);
        QVERIFY(dynamic_cast<choscordb::design::NavigationTreeView*>(tree));
        QCOMPARE(tree->property("designSurface").toString(), QString("sidebar"));
        QVERIFY(tree->currentIndex().isValid());
        QCOMPARE(tree->indentation(), 16);
        QVERIFY(tree->model()->index(0, 0).data(Qt::DecorationRole).isNull());
        QVERIFY(!tree->model()
                     ->index(0, 0, tree->model()->index(0, 0))
                     .data(Qt::DecorationRole)
                     .isNull());
    }
    QVERIFY(window.selectSpecimen("numeric-fields"));
    QVERIFY(light->findChild<QDoubleSpinBox*>());
    auto* moment = light->findChild<QDateTimeEdit*>("previewDateTimeField");
    QVERIFY(moment);
    QCOMPARE(moment->height(), light->findChild<QDoubleSpinBox*>()->height());
    QCOMPARE(moment->text(), QString("2026-11-15 09:30:00"));
    QVERIFY(window.selectSpecimen("textareas"));
    QVERIFY(light->findChild<QTextEdit*>());
    QVERIFY(window.selectSpecimen("checks-toggles"));
    QVERIFY(light->findChild<QRadioButton*>());
    QVERIFY(window.selectSpecimen("separators-splitters"));
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host->findChild<QDockWidget*>("previewResizableSidebar"));
        auto* separator = host->findChild<QFrame*>("toolbarSeparator");
        QVERIFY(separator && separator->frameShape() == QFrame::VLine);
        auto* tone = host->findChild<QFrame*>("previewToneLine");
        QVERIFY(tone && tone->property("designRole") == "toneLine");
        QCOMPARE(tone->property("variant").toString(), QString("danger"));
        QVERIFY(!tone->isHidden());
    }
    QVERIFY(window.selectSpecimen("tabs"));
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        auto* tabs = host->findChild<QTabBar*>("previewObjectTabs");
        QVERIFY(tabs);
        QCOMPARE(tabs->count(), 5);
        QCOMPARE(tabs->currentIndex(), 3);
        QCOMPARE(tabs->tabText(3), QString("DDL"));
    }
}

void PreviewTest::navigationProfileRowsShowRegularAndSelectedStates() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("navigation-profile-row"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* list = host->findChild<QListWidget*>("previewNavigationProfiles");
        QVERIFY(list);
        QCOMPARE(list->count(), 17);
        const auto folderRow = list->visualItemRect(list->item(16));
        const auto folderIcon = list->viewport()->grab(folderRow).toImage();
        list->item(16)->setData(choscordb::design::NavigationProfileDelegate::FolderRole, false);
        QVERIFY(folderIcon != list->viewport()->grab(folderRow).toImage());
        list->item(16)->setData(choscordb::design::NavigationProfileDelegate::FolderRole, true);
        QCOMPARE(list->item(7)->text(), QString("test clickhouse"));
        QCOMPARE(list->item(7)->toolTip(), QString("ClickHouse · Bars icon"));
        int row = 8;
        for (const char* driver : {"mongodb", "redis", "valkey", "cassandra", "scylladb",
                                   "influxdb", "elasticsearch", "dynamodb"})
            QCOMPARE(list->item(row++)->text(), QString("test %1").arg(driver));
        QCOMPARE(list->item(6)->text(), QString("test duckdb"));
        QCOMPARE(list->item(6)->toolTip(), QString("DuckDB · Duck icon"));
        QCOMPARE(list->item(5)->text(), QString("test sqlserver"));
        QCOMPARE(list->item(5)->toolTip(), QString("SQL Server · Lattice icon"));
        QCOMPARE(list->item(4)->text(), QString("test oracle"));
        QCOMPARE(list->item(4)->toolTip(), QString("Oracle · O mark icon"));
        const auto oracleRow = list->visualItemRect(list->item(4));
        const auto mark = list->viewport()->grab(oracleRow).toImage();
        list->item(4)->setData(choscordb::design::NavigationProfileDelegate::DriverRole, "unknown");
        QVERIFY(mark != list->viewport()->grab(oracleRow).toImage());
        list->item(4)->setData(choscordb::design::NavigationProfileDelegate::DriverRole, "oracle");
        QCOMPARE(list->item(3)->text(), QString("test mariadb"));
        QCOMPARE(list->item(3)->toolTip(), QString("MariaDB · Seal icon"));
        const auto mariadbRow = list->visualItemRect(list->item(3));
        const auto toneColors = choscordb::design::resolvedThemeForWidget(*list).colors;
        using choscordb::design::Spacing;
        const int markerCenter = mariadbRow.right() - choscordb::design::spacing(Spacing::One) -
                                 choscordb::design::spacing(Spacing::Three) -
                                 choscordb::design::spacing(Spacing::Two) / 2 + 1;
        QCOMPARE(
            list->viewport()
                ->grab(mariadbRow)
                .toImage()
                .pixelColor(markerCenter - mariadbRow.left(), mariadbRow.height() / 2),
            choscordb::design::statusToneColor(toneColors, choscordb::design::StatusTone::Danger));
        const auto seal = list->viewport()->grab(mariadbRow).toImage();
        list->item(3)->setData(choscordb::design::NavigationProfileDelegate::DriverRole, "unknown");
        QVERIFY(seal != list->viewport()->grab(mariadbRow).toImage());
        list->item(3)->setData(choscordb::design::NavigationProfileDelegate::DriverRole, "mariadb");
        QCOMPARE(list->item(2)->text(), QString("test mysql"));
        QCOMPARE(list->item(2)->toolTip(), QString("MySQL · Dolphin icon"));
        const auto mysqlRow = list->visualItemRect(list->item(2));
        const auto branded = list->viewport()->grab(mysqlRow).toImage();
        list->item(2)->setData(choscordb::design::NavigationProfileDelegate::DriverRole, "unknown");
        const auto generic = list->viewport()->grab(mysqlRow).toImage();
        QVERIFY(branded != generic);
        list->item(2)->setData(choscordb::design::NavigationProfileDelegate::DriverRole, "mysql");
        QCOMPARE(list->item(2)
                     ->data(choscordb::design::NavigationProfileDelegate::DriverRole)
                     .toString(),
                 QString("mysql"));
        QCOMPARE(list->spacing(), 0);
        QCOMPARE(list->currentRow(), 1);
        QCOMPARE(list->selectionMode(), QAbstractItemView::MultiSelection);
        QVERIFY(list->item(0)->isSelected());
        QVERIFY(list->item(1)->isSelected());
        QVERIFY(!list->item(2)->isSelected());
        const auto colors = choscordb::design::resolvedThemeForWidget(*list).colors;
        const auto firstSelectedRow = list->visualItemRect(list->item(0));
        const auto selectedRow = list->visualItemRect(list->item(1));
        const auto regularRow = list->visualItemRect(list->item(2));
        QEvent leave(QEvent::Leave);
        QCoreApplication::sendEvent(list->viewport(), &leave);
        const auto image = list->viewport()->grab().toImage();
        QCOMPARE(image.pixelColor(firstSelectedRow.right() - 30, firstSelectedRow.center().y()),
                 colors.tint);
        QCOMPARE(image.pixelColor(selectedRow.right() - 30, selectedRow.center().y()), colors.tint);
        QCOMPARE(image.pixelColor(regularRow.right() - 30, regularRow.center().y()),
                 colors.elevated);
        QVERIFY(list->visualItemRect(list->item(1)).bottom() < list->viewport()->height());
        QCOMPARE(list->item(0)->text(), QString("test sqlite"));
        QCOMPARE(list->item(1)
                     ->data(choscordb::design::NavigationProfileDelegate::DriverRole)
                     .toString(),
                 QString("postgres"));
        QVERIFY(dynamic_cast<choscordb::design::NavigationProfileDelegate*>(list->itemDelegate()));
        QCOMPARE(
            choscordb::design::resolveTypography(choscordb::design::TextStyle::Callout).pixelSize(),
            13);
        const auto height = list->visualItemRect(list->item(0)).height();
        QCOMPARE(height, choscordb::design::dimension(choscordb::design::Dimension::Row));
    }
}

void PreviewTest::dockSpecimenRendersThemedTitleAndButtons() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("dock"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        auto* dock = host->findChild<QDockWidget*>();
        QVERIFY(dock);
        auto* title = dock->findChild<QLabel*>("dockTitleLabel");
        QVERIFY(title);
        const auto theme = choscordb::design::resolvedThemeForWidget(*host);
        const auto image = dock->grab().toImage();
        QCOMPARE(image.pixelColor(image.width() / 2, image.height() / 2), theme.colors.base);
        for (const auto* buttonName : {"dockFloatButton", "dockCloseButton"}) {
            auto* button = dock->findChild<QToolButton*>(buttonName);
            QVERIFY(button);
            QVERIFY(!button->icon().isNull());
            const auto buttonImage = button->grab().toImage();
            int paintedColumns = 0;
            for (int x = 0; x < buttonImage.width(); ++x) {
                bool painted = false;
                for (int y = 0; y < buttonImage.height(); ++y)
                    painted |= buttonImage.pixelColor(x, y) != theme.colors.base;
                paintedColumns += painted;
            }
            QVERIFY2(paintedColumns >= 7, qPrintable(buttonName));
        }
    }
}

void PreviewTest::navigationTreeTogglesAndRenamesFromMenu() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("lists-navigation"));
    auto* tree = window.findChild<QWidget*>("previewLight")->findChild<QTreeView*>();
    QVERIFY(tree);
    window.show();
    QVERIFY(QTest::qWaitForWindowExposed(&window));
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* specimen = window.findChild<QWidget*>(theme)->findChild<QTreeView*>();
        QVERIFY(specimen);
        const auto root = specimen->model()->index(0, 0);
        const auto child = specimen->model()->index(0, 0, root);
        QVERIFY(specimen->visualRect(root).height() >= 18);
        QCOMPARE(specimen->visualRect(root).height(),
                 choscordb::design::dimension(choscordb::design::Dimension::Row));
        QVERIFY(specimen->visualRect(child).left() - specimen->visualRect(root).left() <= 20);
    }
    const auto group = tree->model()->index(0, 0);
    const auto nested = tree->model()->index(0, 0, group);
    QVERIFY(tree->visualRect(group).height() <=
            choscordb::design::dimension(choscordb::design::Dimension::Row));
    QVERIFY(tree->visualRect(nested).left() - tree->visualRect(group).left() <= 20);
    const QPoint label = tree->visualRect(group).center() + QPoint(20, 0);
    QTest::mouseClick(tree->viewport(), Qt::LeftButton, {}, label);
    QVERIFY(!tree->isExpanded(group));
    QTest::mouseClick(tree->viewport(), Qt::LeftButton, {}, label);
    QVERIFY(tree->isExpanded(group));
    QTest::mouseDClick(tree->viewport(), Qt::LeftButton, {}, label);
    QVERIFY(!tree->findChild<QLineEdit*>());
    QSignalSpy menuRequested(tree, &QWidget::customContextMenuRequested);
    QContextMenuEvent contextEvent(QContextMenuEvent::Mouse, label,
                                   tree->viewport()->mapToGlobal(label));
    QApplication::sendEvent(tree->viewport(), &contextEvent);
    QCOMPARE(menuRequested.size(), 1);
    auto* menu = qobject_cast<QMenu*>(choscordb::design::detail::activeEmbeddedPopup());
    QVERIFY(menu);
    auto* rename = menu->actions().isEmpty() ? nullptr : menu->actions().first();
    QVERIFY(rename);
    QCOMPARE(rename->text(), QStringLiteral("Rename"));
    const QPoint visibleMenu = menu->mapToGlobal(menu->actionGeometry(rename).topLeft());
    QVERIFY(qAbs(visibleMenu.y() - contextEvent.globalY()) <= 10);
    rename->trigger();
    QTRY_VERIFY(tree->findChild<QLineEdit*>());
    auto* editor = tree->findChild<QLineEdit*>();
    QVERIFY(editor);
    QVERIFY(tree->isExpanded(group));
    editor->selectAll();
    QTest::keyClicks(editor, "Renamed group");
    QCOMPARE(editor->text(), QStringLiteral("Renamed group"));
    QTest::keyClick(editor, Qt::Key_Return);
    QTRY_COMPARE(group.data().toString(), QStringLiteral("Renamed group"));
}

void PreviewTest::popupSpecimensStayInsideWindowInBothThemes() {
    choscordb::design::PreviewWindow window;
    window.resize(960, 640);
    window.show();
    for (const auto* specimen : {"menus", "selects"}) {
        QVERIFY(window.selectSpecimen(specimen));
        for (const auto* theme : {"previewLight", "previewDark"}) {
            auto* host = window.findChild<QWidget*>(theme);
            QVERIFY(host);
            QWidget* popup = nullptr;
            QComboBox* select = nullptr;
            if (QString(specimen) == "menus") {
                auto* menu = previewSurface<QMenu>(host, "previewOpenMenu");
                QVERIFY(menu);
                host->findChild<QPushButton*>("previewOpenMenu")->click();
                popup = menu;
            } else {
                select = host->findChild<QComboBox*>();
                QVERIFY(select);
                select->setFocus();
                QWheelEvent wheel(select->rect().center(),
                                  select->mapToGlobal(select->rect().center()), {}, QPoint(0, -120),
                                  Qt::NoButton, Qt::NoModifier, Qt::ScrollUpdate, false);
                QApplication::sendEvent(select, &wheel);
                QCOMPARE(select->currentIndex(), 0);
                select->showPopup();
                popup = select->view()->parentWidget();
            }
            QTRY_VERIFY(popup->isVisible());
            QVERIFY(!popup->isWindow());
            QCOMPARE(popup->window(), &window);
            QVERIFY(window.rect().contains(QRect(popup->mapTo(&window, QPoint()), popup->size())));
            if (select)
                select->hidePopup();
            else
                popup->hide();
        }
    }
}

void PreviewTest::rightSheetSpecimenUsesModalBoundaryInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("right-sheet"));
    window.resize(1100, 740);
    window.show();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* open = host->findChild<QPushButton*>("previewOpenRightSheet");
        QVERIFY(open);
        open->setFocus();
        open->click();
        auto* sheet = qobject_cast<choscordb::design::RightSheet*>(
            open->property("previewSurface").value<QObject*>());
        QVERIFY(sheet);
        QTRY_VERIFY(sheet->isVisible());
        QCOMPARE(sheet->parentWidget(), &window);
        QCOMPARE(sheet->geometry().right(), window.rect().right());
        QCOMPARE(sheet->height(), window.height());
        QVERIFY(window.findChild<QWidget*>("modalBackdrop"));
        QTRY_VERIFY(sheet->isAncestorOf(QApplication::focusWidget()));
        auto* close = sheet->findChild<QPushButton*>("rightSheetClose");
        QVERIFY(close);
        QCOMPARE(close->accessibleName(), QString("Close Example details"));
        QCOMPARE(sheet->accessibleName(), QString("Example details"));
        QVERIFY(sheet->findChild<QWidget*>("rightSheetBody"));
        auto* footer = sheet->findChild<QWidget*>("dialogSectionsFooter");
        QVERIFY(footer);
        QCOMPARE(footer->geometry().bottom(), sheet->rect().bottom());
        const auto footerColor = footer->grab(QRect(1, 1, 1, 1)).toImage().pixelColor(0, 0);
        QCOMPARE(footerColor, choscordb::design::resolvedThemeForWidget(*sheet).colors.elevated);
        QSignalSpy backgroundClicks(open, &QPushButton::clicked);
        QTest::mouseClick(open, Qt::LeftButton);
        QCOMPARE(backgroundClicks.count(), 0);
        QVERIFY(sheet->isVisible());
        window.resize(1000, 650);
        QTRY_COMPARE(sheet->geometry().right(), window.rect().right());
        QTRY_COMPARE(sheet->height(), window.height());
        close->click();
        QTRY_VERIFY(!sheet->isVisible());
        QTRY_VERIFY(open->hasFocus());
        open->click();
        QTRY_VERIFY(sheet->isVisible());
        QTest::keyClick(sheet, Qt::Key_Escape);
        QTRY_VERIFY(!sheet->isVisible());
        QTRY_VERIFY(open->hasFocus());
        open->click();
        QTRY_VERIFY(sheet->isVisible());
        QWidget* backdrop = nullptr;
        for (auto* candidate : window.findChildren<QWidget*>("modalBackdrop")) {
            if (candidate->isVisible())
                backdrop = candidate;
        }
        QVERIFY(backdrop);
        QVERIFY(backdrop->isVisible());
        QCOMPARE(choscordb::design::DialogPresentation::activeDialog(&window), sheet);
        QTest::mouseClick(backdrop, Qt::LeftButton, Qt::NoModifier, QPoint(10, 10));
        QTRY_VERIFY(!sheet->isVisible());
        QTRY_VERIFY(open->hasFocus());
    }
    QWidget narrowOwner;
    narrowOwner.resize(300, 420);
    narrowOwner.show();
    choscordb::design::RightSheet narrowSheet(&narrowOwner);
    narrowSheet.setTitle("Details");
    narrowSheet.setBody(new QPlainTextEdit(&narrowSheet));
    auto* narrowAction =
        narrowSheet.sections()->addAction(choscordb::design::DialogActionRole::Primary, "Done");
    narrowSheet.open();
    QTRY_COMPARE(narrowSheet.geometry(), QRect(0, 0, 300, 420));
    QVERIFY(narrowSheet.rect().contains(
        QRect(narrowAction->mapTo(&narrowSheet, QPoint()), narrowAction->size())));
    narrowSheet.reject();
}

void PreviewTest::modalSpecimenNamesTheDialogSurface() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("dialogs"));
    auto* selector = window.findChild<QComboBox*>("previewSpecimen");
    QVERIFY(selector);
    QCOMPARE(selector->currentText(), QString("Modal dialog"));
}

void PreviewTest::documentTabScrollButtonsAreSquareOnTheBaseSurface() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("tabs"));
    window.resize(720, window.height());
    window.show();
    QVERIFY(QTest::qWaitForWindowExposed(&window));
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        QVERIFY(host);
        auto* bar = host->findChild<QTabWidget*>()->tabBar();
        QList<QToolButton*> scrollers;
        for (auto* button : bar->findChildren<QToolButton*>())
            if (button->isVisible())
                scrollers << button;
        QCOMPARE(scrollers.size(), 2);
        const auto colors = choscordb::design::resolvedThemeForWidget(*bar).colors;
        for (auto* button : std::as_const(scrollers)) {
            QCOMPARE(button->width(),
                     choscordb::design::dimension(choscordb::design::Dimension::DocumentTab));
            QCOMPARE(button->height(), bar->height());
            const auto pixels = button->grab().toImage();
            QCOMPARE(pixels.pixelColor(button->width() / 2, 2), colors.base);
            QVERIFY(pixels.pixelColor(0, button->height() / 2) != colors.base);
        }
    }
}

void PreviewTest::documentTabSpecimenShowsFixedWidthTabsInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("tabs"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        QVERIFY(host);
        auto* tabs = host->findChild<QTabWidget*>();
        QVERIFY(tabs);
        auto* corner = dynamic_cast<choscordb::design::TabAddCorner*>(
            tabs->findChild<QWidget*>("tabAddCorner"));
        QVERIFY(corner);
        QVERIFY(corner->addButton()->isVisible());
        QCOMPARE(corner->addButton()->variant(), choscordb::design::ButtonVariant::Ghost);
        QCOMPARE(corner->grab().toImage().pixelColor(1, corner->height() / 2),
                 choscordb::design::resolvedThemeForWidget(*corner).colors.base);
        QCOMPARE(tabs->tabText(0), QString("Untitled query 1"));
        auto* documentBar = dynamic_cast<choscordb::design::DocumentTabBar*>(tabs->tabBar());
        QVERIFY(documentBar);
        QCOMPARE(documentBar->tabTone(0), std::optional(choscordb::design::StatusTone::Danger));
        QCOMPARE(documentBar->tabTagLabel(0), QString("Production"));
        QVERIFY(!documentBar->tabTone(1));
        QCOMPARE(tabs->tabText(1), QString("orders"));
        QCOMPARE(tabs->tabText(2), QString("customers"));
        QCOMPARE(tabs->tabText(3), QString("order_items"));
        QVERIFY(!tabs->tabIcon(2).isNull());
        QVERIFY(!tabs->tabIcon(3).isNull());
        QVERIFY(!tabs->tabIcon(1).isNull());
        QCOMPARE(qobject_cast<QLabel*>(tabs->widget(0))->text(),
                 QString("Neutral document chrome"));
        QVERIFY(!tabs->tabIcon(0).isNull());
        QCOMPARE(tabs->tabBar()->font().pixelSize(),
                 choscordb::design::typographySpec(choscordb::design::TextStyle::Body).pixelSize);
        QCOMPARE(tabs->tabBar()->tabRect(1).width(), tabs->tabBar()->tabRect(2).width());
        QVERIFY(qAbs(tabs->tabBar()->tabRect(1).width() - 188) <= 6);
        QVERIFY(tabs->tabBar()->tabRect(0).width() > tabs->tabBar()->tabRect(1).width());
        QCOMPARE(tabs->tabBar()->style()->pixelMetric(QStyle::PM_TabBarIconSize, nullptr,
                                                      tabs->tabBar()),
                 choscordb::design::dimension(choscordb::design::Dimension::IconSmall));
        const auto selected = tabs->tabBar()->tabRect(0);
        const auto tabPixels = tabs->tabBar()->grab().toImage();
        const auto background = tabPixels.pixelColor(selected.left() + 38, selected.top() + 3);
        int leftTextInk = 0;
        for (int y = selected.center().y() - 6; y <= selected.center().y() + 6; ++y)
            for (int x = selected.left() + 33; x <= selected.left() + 45; ++x)
                leftTextInk +=
                    qAbs(tabPixels.pixelColor(x, y).lightness() - background.lightness()) > 50;
        QVERIFY(leftTextInk > 5);
        tabs->setTabText(0, {});
        tabs->setTabIcon(0, {});
        const auto withoutIcon = tabs->tabBar()->grab().toImage();
        tabs->setTabIcon(0, choscordb::design::themedIcon(
                                choscordb::design::Icon::Table,
                                choscordb::design::resolvedThemeForWidget(*tabs).colors.textSubtle,
                                16));
        const auto withTableIcon = tabs->tabBar()->grab().toImage();
        int iconPixels = 0;
        for (int y = selected.center().y() - 8; y <= selected.center().y() + 8; ++y)
            for (int x = selected.left() + 4; x <= selected.left() + 28; ++x)
                iconPixels += withTableIcon.pixelColor(x, y) != withoutIcon.pixelColor(x, y);
        QVERIFY2(iconPixels > 10, qPrintable(QString("Table icon pixels: %1").arg(iconPixels)));
        tabs->setTabText(0, "Untitled query 1");
        QVERIFY(qAbs(corner->addButton()->geometry().center().y() - corner->rect().center().y()) <=
                1);
        auto* paneTabs = host->findChild<QTabBar*>("previewObjectTabs");
        QVERIFY(paneTabs);
        const auto paneRect = paneTabs->tabRect(paneTabs->currentIndex());
        const auto paneImage = paneTabs->grab().toImage();
        const auto colors = choscordb::design::resolvedThemeForWidget(*paneTabs).colors;
        QCOMPARE(paneImage.pixelColor(paneRect.left() + 4, paneRect.center().y()), colors.segment);
        QCOMPARE(paneImage.pixelColor(paneRect.left() + 1, paneRect.top() + 1), colors.recessed);
        while (tabs->count() > 1)
            tabs->removeTab(tabs->count() - 1);
        QCoreApplication::processEvents();
        const auto addPoint = corner->addButton()->mapTo(tabs, QPoint(1, 2));
        QVERIFY(addPoint.x() - tabs->tabBar()->tabRect(0).right() <= 6);
        QCOMPARE(tabs->grab().toImage().pixelColor(addPoint),
                 choscordb::design::resolvedThemeForWidget(*tabs).colors.base);
        const QPoint hoverLocal(5, corner->addButton()->height() / 2);
        const auto hoverPoint = corner->addButton()->mapTo(tabs, hoverLocal);
        const auto normalImage = tabs->grab().toImage();
        QTest::mouseMove(corner->addButton(), hoverLocal);
        QCoreApplication::processEvents();
        const auto hoverImage = tabs->grab().toImage();
        QCOMPARE(hoverImage.pixelColor(hoverPoint), normalImage.pixelColor(hoverPoint));
        const auto buttonTopLeft = corner->addButton()->mapTo(tabs, QPoint());
        const QRect iconArea(buttonTopLeft.x() + 7, buttonTopLeft.y() + 7, 16, 16);
        int changedIconPixels = 0;
        for (int y = iconArea.top(); y <= iconArea.bottom(); ++y)
            for (int x = iconArea.left(); x <= iconArea.right(); ++x)
                changedIconPixels += hoverImage.pixelColor(x, y) != normalImage.pixelColor(x, y);
        QVERIFY(changedIconPixels > 0);
    }
}

void PreviewTest::documentTabContentsSitAtVerticalCenterInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("tabs"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        QVERIFY(host);
        auto* tabs = host->findChild<QTabWidget*>();
        QVERIFY(tabs);
        auto* bar = tabs->tabBar();
        for (int index : {0, 1}) {
            const QRect tab = bar->tabRect(index);
            const auto inkCenter = [tab](const QImage& withContent, const QImage& withoutContent) {
                const qreal scale = withContent.devicePixelRatio();
                int first = withContent.height();
                int last = -1;
                for (int y = qRound((tab.top() + 3) * scale);
                     y < qRound((tab.bottom() - 3) * scale); ++y) {
                    for (int x = qRound((tab.left() + 3) * scale);
                         x < qRound((tab.right() - 20) * scale); ++x) {
                        if (withContent.pixel(x, y) != withoutContent.pixel(x, y)) {
                            first = qMin(first, y);
                            last = qMax(last, y);
                        }
                    }
                }
                return last < 0 ? -1.0 : (first + last) / (2.0 * scale);
            };
            const QString originalText = tabs->tabText(index);
            const QIcon originalIcon = tabs->tabIcon(index);
            tabs->setTabText(index, {});
            const auto withIcon = bar->grab().toImage();
            tabs->setTabIcon(index, {});
            const auto withoutIcon = bar->grab().toImage();
            const qreal iconCenter = inkCenter(withIcon, withoutIcon);
            QVERIFY(iconCenter >= 0);
            tabs->setTabText(index, "orders");
            const auto withText = bar->grab().toImage();
            tabs->setTabText(index, {});
            const auto withoutText = bar->grab().toImage();
            const qreal textCenter = inkCenter(withText, withoutText);
            QVERIFY(textCenter >= 0);
            QVERIFY(qAbs(iconCenter - tab.center().y()) <= 0.5);
            QVERIFY2(qAbs(textCenter - tab.center().y()) <= 0.5,
                     qPrintable(QString("Text center %1, tab center %2")
                                    .arg(textCenter)
                                    .arg(tab.center().y())));
            QVERIFY2(
                qAbs(iconCenter - textCenter) <= 1.0,
                qPrintable(
                    QString("Icon center %1, text center %2").arg(iconCenter).arg(textCenter)));
            tabs->setTabIcon(index, originalIcon);
            tabs->setTabText(index, originalText);
        }
    }
}

void PreviewTest::documentTabsShowKeyboardFocusInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("tabs"));
    window.show();
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        auto* tabs = host->findChild<QTabWidget*>();
        QVERIFY(tabs);
        auto* selector = window.findChild<QComboBox*>("previewSpecimen");
        QVERIFY(selector);
        selector->setFocus();
        QCoreApplication::processEvents();
        QVERIFY(!tabs->tabBar()->hasFocus());
        const auto before = tabs->tabBar()->grab().toImage();
        tabs->tabBar()->setFocus(Qt::TabFocusReason);
        QCoreApplication::processEvents();
        QVERIFY(tabs->tabBar()->hasFocus());
        QVERIFY(tabs->tabBar()->grab().toImage() != before);
    }
}
