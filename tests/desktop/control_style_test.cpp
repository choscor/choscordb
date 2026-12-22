#include "control_style_test.h"
#include "design_system/control_style.h"
#include "design_system/menu/menu.h"
#include "design_system/theme_manager.h"
#include <QAbstractButton>
#include <QAbstractItemView>
#include <QCheckBox>
#include <QComboBox>
#include <QDialog>
#include <QDir>
#include <QDoubleSpinBox>
#include <QFontComboBox>
#include <QHeaderView>
#include <QHelpEvent>
#include <QImage>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QPainter>
#include <QProgressBar>
#include <QPushButton>
#include <QRadioButton>
#include <QScreen>
#include <QScrollBar>
#include <QSignalSpy>
#include <QSpinBox>
#include <QStyleOptionButton>
#include <QStyledItemDelegate>
#include <QSvgRenderer>
#include <QTabBar>
#include <QTableWidget>
#include <QToolButton>
#include <QToolTip>
#include <QTreeWidget>
#include <QVBoxLayout>
#include <QWheelEvent>
#include <QtTest>

namespace {
class FontProbeDelegate : public QStyledItemDelegate {
  public:
    using QStyledItemDelegate::QStyledItemDelegate;
    mutable QFont::Weight paintedWeight = QFont::Bold;
    void paint(QPainter* painter, const QStyleOptionViewItem& option,
               const QModelIndex& index) const override {
        QStyleOptionViewItem effective = option;
        initStyleOption(&effective, index);
        paintedWeight = effective.font.weight();
        QStyledItemDelegate::paint(painter, option, index);
    }
};
void saveNativeSurface(QWidget& widget, const QString& filename) {
    const auto directory = qEnvironmentVariable("CHOSCORDB_TEST_CAPTURE_DIR");
    if (directory.isEmpty() || QGuiApplication::platformName() != "cocoa")
        return;
    QTest::qWait(300);
    const auto topLeft = widget.mapToGlobal(QPoint());
    const auto image =
        widget.screen()->grabWindow(0, topLeft.x(), topLeft.y(), widget.width(), widget.height());
    QVERIFY(!image.isNull());
    QVERIFY(QDir().mkpath(directory));
    QVERIFY(image.save(QDir(directory).filePath(filename)));
}
}

void ControlStyleTest::labelsAndTooltipsShowMarkupAsText() {
    const QString markup = "<img src='file:///missing.png'>name";
    QWidget root;
    QLabel detected(markup, &root);
    QLabel rich(markup, &root);
    rich.setTextFormat(Qt::RichText);
    root.show();
    QVERIFY(QTest::qWaitForWindowExposed(&root));
    QCOMPARE(detected.textFormat(), Qt::PlainText);
    QCOMPARE(detected.text(), markup);
    QCOMPARE(rich.textFormat(), Qt::RichText);

    QToolTip::showText(root.mapToGlobal(QPoint(1, 1)), markup, &root);
    QLabel* tip = nullptr;
    for (auto* widget : QApplication::topLevelWidgets())
        if (widget->inherits("QTipLabel"))
            tip = qobject_cast<QLabel*>(widget);
    QVERIFY(tip);
    QCOMPARE(tip->textFormat(), Qt::PlainText);
    QCOMPARE(tip->text(), markup);
    QToolTip::hideText();
}
void ControlStyleTest::menuCheckmarkUsesTheSharedVectorPath() {
    using namespace choscordb::design;
    ControlStyle style;
    QStyleOptionMenuItem option;
    option.rect = QRect(0, 0, 16, 16);
    option.state = QStyle::State_Enabled | QStyle::State_On;
    option.palette.setColor(QPalette::ButtonText, Qt::black);
    QImage actual(32, 32, QImage::Format_ARGB32_Premultiplied);
    actual.setDevicePixelRatio(2);
    actual.fill(Qt::transparent);
    QPainter painter(&actual);
    style.drawPrimitive(QStyle::PE_IndicatorMenuCheckMark, &option, &painter);
    painter.end();
    QImage expected(actual.size(), actual.format());
    expected.setDevicePixelRatio(2);
    expected.fill(Qt::transparent);
    QSvgRenderer svg(
        QByteArray("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 256 256' "
                   "fill='#000000'><path d='M229.66,77.66l-128,128a8,8,0,0,1-11.32,0l-56-56a8,8,"
                   "0,0,1,11.32-11.32L96,188.69,218.34,66.34a8,8,0,0,1,11.32,11.32Z'/></svg>"));
    QPainter reference(&expected);
    svg.render(&reference, QRectF(0, 0, 16, 16));
    reference.end();
    QCOMPARE(actual, expected);
}

void ControlStyleTest::treePointerSelectionDoesNotFrameTheEntireViewport() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QTreeWidget tree(&root);
    tree.setHeaderHidden(true);
    tree.addTopLevelItem(new QTreeWidgetItem({"Connection"}));
    tree.addTopLevelItem(new QTreeWidgetItem({"Other connection"}));
    tree.resize(300, 180);
    root.resize(340, 220);
    root.show();
    QVERIFY(QTest::qWaitForWindowActive(&root));
    QTest::mouseClick(tree.viewport(), Qt::LeftButton, {},
                      tree.visualItemRect(tree.topLevelItem(0)).center());
    QTRY_VERIFY(tree.hasFocus());
    QCoreApplication::processEvents();
    QCOMPARE(tree.currentItem(), tree.topLevelItem(0));
    const auto image = tree.grab().toImage();
    const auto scale = image.devicePixelRatio();
    QCOMPARE(image.pixelColor(0, qRound(150 * scale)), QColor("#ffffff"));
    saveNativeSurface(tree, "native-tree-pointer-focus.png");
    QTest::keyClick(&tree, Qt::Key_Down);
    QCOMPARE(tree.currentItem(), tree.topLevelItem(1));
}

void ControlStyleTest::comboPopupUsesOneBorderAndFilledSelection() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QComboBox combo(&root);
    combo.addItems({"PostgreSQL", "SQLite"});
    combo.resize(280, 33);
    root.resize(340, 150);
    root.show();
    QVERIFY(QTest::qWaitForWindowActive(&root));
    combo.showPopup();
    QCoreApplication::processEvents();
    auto* view = combo.view();
    const auto openArrow = combo.grab().toImage();
    combo.hidePopup();
    QCoreApplication::processEvents();
    const auto dpr = openArrow.devicePixelRatio();
    const auto arrowArea = QRect(qRound((combo.width() - 24) * dpr), 0, qRound(24 * dpr),
                                 qRound(combo.height() * dpr));
    QVERIFY(combo.grab().toImage().copy(arrowArea) != openArrow.copy(arrowArea));
    combo.showPopup();
    QCoreApplication::processEvents();
    QCOMPARE(view->parentWidget()->style()->pixelMetric(QStyle::PM_DefaultFrameWidth, nullptr,
                                                        view->parentWidget()),
             0);
    const auto viewImage = view->grab().toImage();
    QCOMPARE(viewImage.pixelColor(viewImage.width() - 1, viewImage.height() / 2),
             QColor("#e6e6e6"));
    QCOMPARE(viewImage.pixelColor(viewImage.width() / 2, viewImage.height() - 1),
             QColor("#e6e6e6"));
    const auto image = view->viewport()->grab().toImage();
    const auto scale = image.devicePixelRatio();
    const auto selected =
        view->visualRect(view->currentIndex()).intersected(view->viewport()->rect());
    QVERIFY(!selected.isEmpty());
    QCOMPARE(image.pixelColor(qRound((selected.right() - 15) * scale),
                              qRound(selected.center().y() * scale)),
             composite(resolveColors(ResolvedAppearance::Light).tint, QColor("#ffffff")));
    saveNativeSurface(*view->parentWidget(), "native-combo-popup.png");
    QTest::keyClick(view, Qt::Key_Down);
    QTest::keyClick(view, Qt::Key_Return);
    QCOMPARE(combo.currentText(), QString("SQLite"));
    QVERIFY(!view->isVisible());
    theme.setMode(ThemeMode::Dark);
    theme.applyTo(root);
    combo.showPopup();
    QCoreApplication::processEvents();
    const auto dark = view->viewport()->grab().toImage();
    const auto darkScale = dark.devicePixelRatio();
    const auto darkSelection =
        view->visualRect(view->currentIndex()).intersected(view->viewport()->rect());
    QCOMPARE(dark.pixelColor(qRound((darkSelection.right() - 15) * darkScale),
                             qRound(darkSelection.center().y() * darkScale)),
             composite(resolveColors(ResolvedAppearance::Dark).tint, QColor("#0f0f0f")));
    saveNativeSurface(*view->parentWidget(), "native-combo-popup-dark.png");
    QTest::keyClick(view, Qt::Key_Escape);
    QVERIFY(!view->isVisible());
    QCOMPARE(combo.currentText(), QString("SQLite"));
}

void ControlStyleTest::comboPopupDelegatePaintsNormalWeight() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.applyTo(root);
    QComboBox combo(&root);
    combo.addItems({"PostgreSQL", "SQLite"});
    auto* fontProbe = new FontProbeDelegate(&combo);
    combo.setItemDelegate(fontProbe);
    root.show();
    combo.showPopup();
    combo.view()->viewport()->grab();
    QCOMPARE(fontProbe->paintedWeight, QFont::Normal);
    combo.hidePopup();
}

void ControlStyleTest::buttonMenuPanelOpensBelowItsButton_data() {
    QTest::addColumn<bool>("push");
    QTest::newRow("tool button") << false;
    QTest::newRow("push button") << true;
}

void ControlStyleTest::buttonMenuPanelOpensBelowItsButton() {
    using namespace choscordb::design;
    QFETCH(bool, push);
    const ResolvedTheme theme{ResolvedAppearance::Light, resolveColors(ResolvedAppearance::Light),
                              false};
    QWidget root;
    root.setStyleSheet(applicationStyleSheet(theme));
    root.resize(600, 500);
    root.move(100, 100);
    QMenu* menu = nullptr;
    QAbstractButton* button = nullptr;
    if (push) {
        auto* pushButton = new QPushButton("Run", &root);
        menu = new QMenu(pushButton);
        pushButton->setMenu(menu);
        button = pushButton;
    } else {
        auto* toolButton = new QToolButton(&root);
        toolButton->setText("More");
        menu = new QMenu(toolButton);
        toolButton->setMenu(menu);
        button = toolButton;
    }
    menu->addAction("Commit");
    button->move(140, 140);
    root.show();
    menu->popup(button->mapToGlobal(QPoint(0, button->height())));
    QCoreApplication::processEvents();
    const int margin = detail::menuShadowMargin();
    QCOMPARE(menu->mapToGlobal(QPoint()).x() + margin, button->mapToGlobal(QPoint()).x());
    QCOMPARE(menu->mapToGlobal(QPoint()).y() + margin,
             button->mapToGlobal(QPoint(0, button->height() + spacing(Spacing::Two))).y());
    menu->close();
}

void ControlStyleTest::appMenusSuppressDuplicateNativeShadows_data() {
    QTest::addColumn<bool>("rtl");
    QTest::newRow("left-to-right") << false;
    QTest::newRow("right-to-left") << true;
}

void ControlStyleTest::appMenusSuppressDuplicateNativeShadows() {
    QFETCH(bool, rtl);
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    root.setGeometry(100, 100, 1200, 700);
    root.show();
    QVERIFY(QTest::qWaitForWindowActive(&root));
    QMenu menu(&root);
    menu.setLayoutDirection(rtl ? Qt::RightToLeft : Qt::LeftToRight);
    menu.addAction("Run query");
    auto* wrap = menu.addAction("Wrap text");
    wrap->setCheckable(true);
    wrap->setChecked(true);
    menu.addAction("Unavailable action")->setEnabled(false);
    menu.addSeparator();
    auto* submenu = menu.addMenu("Export format");
    submenu->addAction("CSV");
    submenu->addAction("JSON");
    menu.popup(root.mapToGlobal(QPoint(400, 80)));
    menu.setActiveAction(submenu->menuAction());
    QTest::keyClick(&menu, rtl ? Qt::Key_Left : Qt::Key_Right);
    QTRY_VERIFY(submenu->isVisible());
    const auto menuImage = menu.grab().toImage();
    const int inset = qRound(detail::menuShadowMargin() * menuImage.devicePixelRatio());
    const QRect panel(inset, inset, menuImage.width() - 2 * inset, menuImage.height() - 2 * inset);
    int strongestOutsideAlpha = 0;
    for (int y = 0; y < menuImage.height(); ++y)
        for (int x = 0; x < menuImage.width(); ++x)
            if (!panel.contains(x, y))
                strongestOutsideAlpha =
                    qMax(strongestOutsideAlpha, menuImage.pixelColor(x, y).alpha());
    double shadowOpacity = 0;
    for (const auto& layer : elevation(Elevation::Popover))
        shadowOpacity += layer.opacity;
    QVERIFY2(strongestOutsideAlpha >= 10 && strongestOutsideAlpha <= qRound(shadowOpacity * 255),
             qPrintable(QString("Menu shadow outside panel: %1").arg(strongestOutsideAlpha)));
    QVERIFY(menu.windowFlags().testFlag(Qt::NoDropShadowWindowHint));
    QVERIFY(submenu->windowFlags().testFlag(Qt::NoDropShadowWindowHint));
    saveNativeSurface(root,
                      rtl ? "native-menu-and-submenu-rtl.png" : "native-menu-and-submenu.png");
    const auto paintedBounds = [](QMenu& popup) {
        const auto capture = popup.grab();
        const auto image = capture.toImage();
        QRect opaque;
        for (int y = 0; y < image.height(); ++y)
            for (int x = 0; x < image.width(); ++x)
                if (image.pixelColor(x, y).alpha() == 255)
                    opaque = opaque.united(QRect(x, y, 1, 1));
        const auto scale = capture.devicePixelRatio();
        return QRect(
            popup.mapToGlobal(QPoint(qRound(opaque.x() / scale), qRound(opaque.y() / scale))),
            QSize(qRound(opaque.width() / scale), qRound(opaque.height() / scale)));
    };
    const auto parentPanel = paintedBounds(menu);
    const auto childPanel = paintedBounds(*submenu);
    const auto gap = childPanel.center().x() > parentPanel.center().x()
                         ? childPanel.left() - parentPanel.right()
                         : parentPanel.left() - childPanel.right();
    QVERIFY2(gap >= -8 && gap <= 8, qPrintable(QString("Submenu gap: %1px").arg(gap)));
    QCOMPARE(submenu->actionGeometry(submenu->actions().first()).width(),
             dimension(Dimension::MenuWidth));
    submenu->hide();
    menu.hide();
}

void ControlStyleTest::enterChoosesAnOptionWithoutPressingTheDefaultButton_data() {
    QTest::addColumn<Qt::Key>("key");
    QTest::addColumn<bool>("throughWindow");
    QTest::newRow("return") << Qt::Key_Return << false;
    QTest::newRow("enter") << Qt::Key_Enter << false;
    QTest::newRow("return through the window") << Qt::Key_Return << true;
    QTest::newRow("enter through the window") << Qt::Key_Enter << true;
}
void ControlStyleTest::enterChoosesAnOptionWithoutPressingTheDefaultButton() {
    QFETCH(Qt::Key, key);
    QFETCH(bool, throughWindow);
    QDialog dialog;
    auto* layout = new QVBoxLayout(&dialog);
    auto* combo = new QComboBox(&dialog);
    combo->addItems({"First", "Second"});
    auto* confirm = new QPushButton("Confirm", &dialog);
    confirm->setDefault(true);
    layout->addWidget(combo);
    layout->addWidget(confirm);
    QSignalSpy pressed(confirm, &QPushButton::clicked);
    dialog.show();
    QVERIFY(QTest::qWaitForWindowExposed(&dialog));
    combo->showPopup();
    QTRY_VERIFY(combo->view()->isVisible());
    QTRY_VERIFY(combo->view()->hasFocus());
    QTest::keyClick(QApplication::focusWidget(), Qt::Key_Down);
    if (throughWindow)
        QTest::keyClick(dialog.windowHandle(), key);
    else
        QTest::keyClick(QApplication::focusWidget(), key);
    QTRY_VERIFY(!combo->view()->isVisible());
    QCOMPARE(combo->currentText(), QString("Second"));
    QCOMPARE(pressed.count(), 0);
    combo->setFocus();
    QTest::keyClick(dialog.windowHandle(), key);
    QCOMPARE(pressed.count(), 1);
}
void ControlStyleTest::selectArrowPreservesPopupInput() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QComboBox combo(&root);
    combo.addItems({"SQLite", "PostgreSQL"});
    combo.resize(200, 33);
    root.resize(230, 70);
    root.show();
    QCoreApplication::processEvents();
    QStyleOptionComboBox option;
    option.initFrom(&combo);
    option.editable = combo.isEditable();
    option.frame = combo.hasFrame();
    const auto textArea = combo.style()->subControlRect(QStyle::CC_ComboBox, &option,
                                                        QStyle::SC_ComboBoxEditField, &combo);
    const auto buttonArea = combo.style()->subControlRect(QStyle::CC_ComboBox, &option,
                                                          QStyle::SC_ComboBoxArrow, &combo);
    QVERIFY(textArea.right() >= buttonArea.left() - 12);
    const auto image = combo.grab().toImage();
    QTest::mouseClick(&combo, Qt::LeftButton, {}, QPoint(combo.width() - 10, 16));
    QVERIFY(combo.view()->isVisible());
    combo.hidePopup();
    combo.setEnabled(false);
    QVERIFY(combo.grab().toImage() != image);
    QTest::mouseClick(&combo, Qt::LeftButton, {}, QPoint(combo.width() - 10, 16));
    QVERIFY(!combo.view()->isVisible());
    QCOMPARE(combo.currentText(), QString("SQLite"));
}

void ControlStyleTest::menuPanelHasReferenceMinimumWidthOutsideItsShadow() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QMenu menu(&root);
    auto* action = menu.addAction("Copy");
    QSignalSpy triggered(action, &QAction::triggered);
    menu.popup(QPoint(100, 100));
    QCoreApplication::processEvents();
    const auto capture = menu.grab();
    const auto image = capture.toImage();
    const auto scale = capture.devicePixelRatio();
    const auto y = qRound(menu.actionGeometry(action).center().y() * scale);
    int first = image.width(), last = -1;
    for (int x = 0; x < image.width(); ++x)
        if (image.pixelColor(x, y).alpha() == 255) {
            first = qMin(first, x);
            last = qMax(last, x);
        }
    QCOMPARE(qRound((last - first + 1) / scale),
             dimension(Dimension::MenuWidth) + 2 * spacing(Spacing::OneHalf));
    QTest::keyClick(&menu, Qt::Key_Down);
    QTest::keyClick(&menu, Qt::Key_Return);
    QCOMPARE(triggered.count(), 1);
}

void ControlStyleTest::paneTabsPaintReferenceInsetsWithoutMovingDocumentTabs() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QTabBar tabs(&root);
    tabs.setExpanding(false);
    tabs.addTab("Columns");
    tabs.addTab("Indexes");
    tabs.resize(tabs.sizeHint());
    root.resize(340, 80);
    root.show();
    QCoreApplication::processEvents();
    QCOMPARE(tabs.sizeHint().height(), dimension(Dimension::Tab));
    const auto capture = tabs.grab();
    const auto image = capture.toImage();
    const auto scale = capture.devicePixelRatio();
    const auto at = [&](int x, int y) {
        return image.pixelColor(qRound(x * scale), qRound(y * scale));
    };
    const QRect selected = tabs.tabRect(0);
    const QRect idle = tabs.tabRect(1);
    QCOMPARE(at(selected.left() + 4, selected.center().y()), QColor("#ffffff"));
    QCOMPARE(at(selected.center().x(), 0), QColor("#f3f3f3"));
    QCOMPARE(at(idle.left() + 4, idle.center().y()), QColor("#f3f3f3"));
    const auto parentImage = root.grab(tabs.geometry()).toImage();
    QVERIFY(parentImage.pixelColor(0, 0) != QColor("#f3f3f3"));
    QCOMPARE(parentImage.pixelColor(qRound(selected.center().x() * scale), 0), QColor("#f3f3f3"));
    QTest::mouseClick(&tabs, Qt::LeftButton, {}, tabs.tabRect(1).center());
    QCOMPARE(tabs.currentIndex(), 1);
    tabs.setProperty("designTabVariant", "document");
    tabs.style()->unpolish(&tabs);
    tabs.style()->polish(&tabs);
    tabs.setCurrentIndex(0);
    tabs.resize(320, 33);
    const auto document = tabs.grab().toImage();
    QCOMPARE(document.pixelColor(qRound(4 * scale), qRound(12 * scale)), QColor("#ffffff"));
    QCOMPARE(tabs.height(), 33);
}

void ControlStyleTest::documentOverflowDoesNotPaintTornEdges() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.applyTo(root);
    QTabBar tabs(&root);
    tabs.setProperty("designTabVariant", "document");
    tabs.setExpanding(false);
    tabs.setTabsClosable(true);
    for (int i = 0; i < 8; ++i)
        tabs.addTab(QString("History query %1").arg(i));
    tabs.resize(350, 33);
    root.resize(350, 60);
    root.show();
    tabs.setCurrentIndex(7);
    QCoreApplication::processEvents();
    QVERIFY(tabs.findChild<QToolButton*>("ScrollLeftButton")->isVisible());
    QStyleOptionTab option;
    option.initFrom(&tabs);
    option.rect = QRect(0, 0, 8, 33);
    for (auto edge : {QStyle::PE_IndicatorTabTearLeft, QStyle::PE_IndicatorTabTearRight}) {
        QImage image(8, 33, QImage::Format_ARGB32_Premultiplied);
        image.fill(Qt::transparent);
        QPainter painter(&image);
        tabs.style()->drawPrimitive(edge, &option, &painter, &tabs);
        painter.end();
        QImage clear(image.size(), image.format());
        clear.fill(Qt::transparent);
        QCOMPARE(image, clear);
    }
}

void ControlStyleTest::closableDocumentTabsUseCompactHeight() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.applyTo(root);
    QTabBar tabs(&root);
    tabs.setProperty("designTabVariant", "document");
    tabs.setExpanding(false);
    tabs.setTabsClosable(true);
    tabs.addTab("Query · modified");
    tabs.addTab("A much longer history query title");
    root.show();
    QCoreApplication::processEvents();
    QCOMPARE(tabs.sizeHint().height(), dimension(Dimension::DocumentTab));
    QCOMPARE(tabs.tabRect(0).height(), dimension(Dimension::DocumentTab));
    const auto side = static_cast<QTabBar::ButtonPosition>(
        tabs.style()->styleHint(QStyle::SH_TabBar_CloseButtonPosition));
    auto* close = tabs.tabButton(0, side);
    QVERIFY(close);
    QVERIFY(tabs.tabRect(0).contains(close->geometry()));
    QCOMPARE(tabs.tabRect(0).width(), tabs.tabRect(1).width());
    QVERIFY2(tabs.tabRect(0).width() >= 184 && tabs.tabRect(0).width() <= 204,
             qPrintable(QString::number(tabs.tabRect(0).width())));
}

void ControlStyleTest::inputUsesKumoTrackedBodyFontAndRemainsEditable() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.applyTo(root);
    QLineEdit field(&root);
    field.ensurePolished();
    QVERIFY(root.font().letterSpacing() < 0);
    QCOMPARE(field.font().letterSpacing(), resolveTypography(TextStyle::Body).letterSpacing());
    QCOMPARE(field.font().pixelSize(), 14);
    QCOMPARE(field.font().weight(), QFont::Normal);
    QTest::keyClicks(&field, "Connection");
    QCOMPARE(field.text(), QString("Connection"));
}

void ControlStyleTest::referenceSwitchMovesItsThumbAndKeepsKeyboardSemantics() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QCheckBox toggle("Save query history", &root);
    toggle.setProperty("designRole", "switch");
    toggle.resize(220, 32);
    root.resize(240, 60);
    root.show();
    toggle.clearFocus();
    QStyleOptionButton option;
    option.initFrom(&toggle);
    auto indicator = toggle.style()->subElementRect(QStyle::SE_CheckBoxIndicator, &option, &toggle);
    QCOMPARE(indicator.size(),
             QSize(dimension(Dimension::SwitchWidth), dimension(Dimension::SwitchHeight)));
    const auto unchecked = toggle.grab().toImage();
    QCOMPARE(unchecked.pixelColor(indicator.left() + 9, indicator.top() + 9), QColor(Qt::white));
    QCOMPARE(unchecked.pixelColor(indicator.left() + 27, indicator.top() + 9), QColor("#e5e5e5"));
    QTest::keyClick(&toggle, Qt::Key_Space);
    QVERIFY(toggle.isChecked());
    toggle.clearFocus();
    const auto checked = toggle.grab().toImage();
    QCOMPARE(checked.pixelColor(indicator.left() + 9, indicator.top() + 9), QColor("#2b7fff"));
    QCOMPARE(checked.pixelColor(indicator.left() + 27, indicator.top() + 9), QColor(Qt::white));
    toggle.setEnabled(false);
    QTest::keyClick(&toggle, Qt::Key_Space);
    QVERIFY(toggle.isChecked());
}

void ControlStyleTest::tabCloseUsesNeutralGlyphAndStillDispatches() {
    using namespace choscordb::design;
    QWidget host;
    ThemeManager theme;
    theme.applyTo(host);
    QTabBar tabs(&host);
    tabs.setTabsClosable(true);
    tabs.addTab("Query");
    tabs.resize(180, 32);
    host.show();
    const auto side = static_cast<QTabBar::ButtonPosition>(
        tabs.style()->styleHint(QStyle::SH_TabBar_CloseButtonPosition));
    auto* close = tabs.tabButton(0, side);
    QVERIFY(close);
    const auto image = close->grab().toImage();
    int ink = 0;
    for (int y = 0; y < image.height(); ++y)
        for (int x = 0; x < image.width(); ++x) {
            const auto pixel = image.pixelColor(x, y);
            QVERIFY(qAbs(pixel.red() - pixel.green()) < 16);
            if (pixel.lightness() < 180)
                ++ink;
        }
    QVERIFY(ink > 8);
    QSignalSpy requested(&tabs, &QTabBar::tabCloseRequested);
    QTest::mouseClick(close, Qt::LeftButton);
    QCOMPARE(requested.count(), 1);
    QCOMPARE(requested.at(0).at(0).toInt(), 0);
}

void ControlStyleTest::standardConfirmationVariantsKeepSafeDefaultDistinct() {
    using namespace choscordb::design;
    QWidget host;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(host);
    QPushButton destructive("Delete", &host);
    destructive.setProperty("variant", "destructive");
    destructive.resize(120, 32);
    auto tint = destructive.grab().toImage().pixelColor(60, 5);
    QVERIFY(tint.red() > tint.green() + 15);
    QPushButton cancel("Cancel", &host);
    cancel.setProperty("variant", "outline");
    cancel.setDefault(true);
    cancel.resize(120, 32);
    QCOMPARE(cancel.grab().toImage().pixelColor(60, 5).alpha(), 0);
}

void ControlStyleTest::scopedSelectAndSpinRenderArrows_data() {
    QTest::addColumn<bool>("dark");
    QTest::newRow("light") << false;
    QTest::newRow("dark") << true;
}

void ControlStyleTest::scopedSelectAndSpinRenderArrows() {
    QFETCH(bool, dark);
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(dark ? ThemeMode::Dark : ThemeMode::Light);
    theme.applyTo(root);
    QComboBox combo(&root);
    combo.addItems({"SQLite", "PostgreSQL"});
    combo.setGeometry(10, 10, 180, 32);
    QSpinBox spin(&root);
    spin.setRange(0, 10);
    spin.setValue(5);
    spin.setGeometry(10, 60, 180, 64);
    root.resize(220, 140);
    root.show();
    QApplication::processEvents();
    auto glyphPixels = [dark](const QImage& image, const QRect& rectangle) {
        int count = 0;
        for (int y = rectangle.top(); y <= rectangle.bottom(); ++y) {
            for (int x = rectangle.left(); x <= rectangle.right(); ++x) {
                const auto color = image.pixelColor(x, y);
                const auto luminance = color.lightness();
                if (((!dark && luminance < 210) || (dark && luminance > 70)) &&
                    qAbs(color.red() - color.green()) < 20 &&
                    qAbs(color.blue() - color.green()) < 20) {
                    ++count;
                }
            }
        }
        return count;
    };
    QStyleOptionComboBox comboOption;
    comboOption.initFrom(&combo);
    const auto comboArrow = combo.style()->subControlRect(QStyle::CC_ComboBox, &comboOption,
                                                          QStyle::SC_ComboBoxArrow, &combo);
    QVERIFY(glyphPixels(combo.grab().toImage(), comboArrow.adjusted(4, 4, -4, -4)) >= 8);
    QStyleOptionSpinBox spinOption;
    spinOption.initFrom(&spin);
    const auto up =
        spin.style()->subControlRect(QStyle::CC_SpinBox, &spinOption, QStyle::SC_SpinBoxUp, &spin);
    const auto down = spin.style()->subControlRect(QStyle::CC_SpinBox, &spinOption,
                                                   QStyle::SC_SpinBoxDown, &spin);
    QCOMPARE(spin.font().weight(), QFont::Normal);
    QVERIFY(down.top() > up.bottom());
    QVERIFY(down.center().y() - up.center().y() <= 18);
    QVERIFY(glyphPixels(spin.grab().toImage(), up.adjusted(2, 2, -2, -2)) >= 5);
    QVERIFY(glyphPixels(spin.grab().toImage(), down.adjusted(2, 2, -2, -2)) >= 5);
    QTest::mouseClick(&spin, Qt::LeftButton, {}, up.center());
    QCOMPARE(spin.value(), 6);
    QTest::mouseClick(&combo, Qt::LeftButton, {}, comboArrow.center());
    QVERIFY(combo.view()->isVisible());
    combo.hidePopup();
    combo.setEditable(true);
    combo.resize(210, 32);
    comboOption.initFrom(&combo);
    comboOption.editable = true;
    const auto resizedArrow = combo.style()->subControlRect(QStyle::CC_ComboBox, &comboOption,
                                                            QStyle::SC_ComboBoxArrow, &combo);
    QVERIFY(glyphPixels(combo.grab().toImage(), resizedArrow.adjusted(4, 4, -4, -4)) >= 8);
    const auto enabledUp = spin.grab().toImage().copy(up.adjusted(2, 2, -2, -2));
    spin.setValue(spin.maximum());
    const auto disabledUp = spin.grab().toImage().copy(up.adjusted(2, 2, -2, -2));
    QVERIFY(disabledUp != enabledUp);
    spin.setWrapping(true);
    QCOMPARE(spin.grab().toImage().copy(up.adjusted(2, 2, -2, -2)), enabledUp);
    spin.setReadOnly(true);
    QCOMPARE(spin.grab().toImage().copy(up.adjusted(2, 2, -2, -2)), disabledUp);
    spin.setButtonSymbols(QAbstractSpinBox::NoButtons);
    QCOMPARE(glyphPixels(spin.grab().toImage(), QRect(up.center() - QPoint(4, 4), QSize(8, 8))), 0);
    QFontComboBox fonts(&root);
    fonts.setGeometry(10, 100, 180, 32);
    fonts.show();
    QStyleOptionComboBox fontOption;
    fontOption.initFrom(&fonts);
    fontOption.editable = true;
    const auto fontArrow = fonts.style()->subControlRect(QStyle::CC_ComboBox, &fontOption,
                                                         QStyle::SC_ComboBoxArrow, &fonts);
    QVERIFY(glyphPixels(fonts.grab().toImage(), fontArrow.adjusted(4, 4, -4, -4)) >= 8);
    const auto beforeThemeChange = combo.grab().toImage().copy(resizedArrow);
    theme.setMode(dark ? ThemeMode::Light : ThemeMode::Dark);
    theme.applyTo(root);
    QApplication::processEvents();
    QVERIFY(combo.grab().toImage().copy(resizedArrow) != beforeThemeChange);
    QCOMPARE(combo.findChildren<QWidget*>("designControlGlyphs", Qt::FindDirectChildrenOnly).size(),
             1);
}

void ControlStyleTest::spinBoxesIgnoreWheelButKeepButtonStepping() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QSpinBox integer(&root);
    QDoubleSpinBox decimal(&root);
    const QList<QAbstractSpinBox*> spinBoxes{&integer, &decimal};
    for (auto* spinBox : spinBoxes) {
        spinBox->setGeometry(10, spinBox == &integer ? 10 : 60, 180, 32);
    }
    integer.setRange(0, 10);
    integer.setValue(5);
    decimal.setRange(0.0, 10.0);
    decimal.setValue(5.0);
    root.resize(210, 110);
    root.show();
    QApplication::processEvents();

    for (auto* spinBox : spinBoxes) {
        spinBox->setFocus();
        QWheelEvent wheel(spinBox->rect().center(), spinBox->mapToGlobal(spinBox->rect().center()),
                          {}, QPoint(0, 120), Qt::NoButton, Qt::NoModifier, Qt::ScrollUpdate,
                          false);
        QApplication::sendEvent(spinBox, &wheel);
    }
    QCOMPARE(integer.value(), 5);
    QCOMPARE(decimal.value(), 5.0);

    for (auto* spinBox : spinBoxes) {
        QStyleOptionSpinBox option;
        option.initFrom(spinBox);
        const auto up = spinBox->style()->subControlRect(QStyle::CC_SpinBox, &option,
                                                         QStyle::SC_SpinBoxUp, spinBox);
        QTest::mouseClick(spinBox, Qt::LeftButton, {}, up.center());
    }
    QCOMPARE(integer.value(), 6);
    QCOMPARE(decimal.value(), 6.0);
}

void ControlStyleTest::selectsIgnoreWheelButKeepExplicitSelection() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    QComboBox combo(&root);
    combo.addItems({"Password / passwordless", "Password command"});
    combo.setGeometry(10, 10, 280, 36);
    root.resize(300, 110);
    root.show();
    QApplication::processEvents();

    combo.setFocus();
    QWheelEvent wheel(combo.rect().center(), combo.mapToGlobal(combo.rect().center()), {},
                      QPoint(0, -120), Qt::NoButton, Qt::NoModifier, Qt::ScrollUpdate, false);
    QApplication::sendEvent(&combo, &wheel);
    QCOMPARE(combo.currentIndex(), 0);

    combo.showPopup();
    QTest::keyClick(combo.view(), Qt::Key_Down);
    QTest::keyClick(combo.view(), Qt::Key_Return);
    QCOMPARE(combo.currentIndex(), 1);
}

void ControlStyleTest::scopedCheckboxUsesKumoContrastFill_data() {
    QTest::addColumn<bool>("dark");
    QTest::addColumn<bool>("mixed");
    QTest::addColumn<QColor>("expected");
    QTest::newRow("light-checked") << false << false << QColor("#060606");
    QTest::newRow("light-mixed") << false << true << QColor("#060606");
    QTest::newRow("dark-checked") << true << false << QColor("#fafafa");
    QTest::newRow("dark-mixed") << true << true << QColor("#fafafa");
}

void ControlStyleTest::scopedCheckboxUsesKumoContrastFill() {
    QFETCH(bool, dark);
    QFETCH(bool, mixed);
    QFETCH(QColor, expected);
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(dark ? ThemeMode::Dark : ThemeMode::Light);
    theme.applyTo(root);
    QCheckBox checkbox("Scoped checkbox", &root);
    checkbox.setTristate(true);
    checkbox.setCheckState(mixed ? Qt::PartiallyChecked : Qt::Checked);
    checkbox.resize(200, 32);
    root.resize(220, 60);
    root.show();
    checkbox.clearFocus();
    QStyleOptionButton option;
    option.initFrom(&checkbox);
    const auto indicator =
        checkbox.style()->subElementRect(QStyle::SE_CheckBoxIndicator, &option, &checkbox);
    const auto image = checkbox.grab().toImage();
    QCOMPARE(image.pixelColor(indicator.center().x(), indicator.top() + 3), expected);
}

QTEST_MAIN(ControlStyleTest)

void ControlStyleTest::popupStaysInsideOwner_data() {
    QTest::addColumn<QString>("kind");
    QTest::newRow("menu") << QString("menu");
    QTest::newRow("tooltip") << QString("tooltip");
    QTest::newRow("select") << QString("select");
}
void ControlStyleTest::popupStaysInsideOwner() {
    QFETCH(QString, kind);
    QWidget owner;
    choscordb::design::ThemeManager theme;
    theme.applyTo(owner);
    owner.setGeometry(200, 200, 500, 300);
    QPushButton button("Anchor", &owner);
    button.setGeometry(380, 240, 100, 30);
    button.setToolTip("A tooltip contained in this window");
    QMenu menu(&owner);
    menu.addAction("Run query");
    QComboBox combo(&owner);
    combo.setGeometry(380, 200, 100, 30);
    combo.addItems({"One", "Two", "Three"});
    owner.show();
    QCoreApplication::processEvents();
    QWidget* popup = nullptr;
    if (kind == "menu") {
        menu.popup(button.mapToGlobal(QPoint(0, button.height())));
        popup = &menu;
    } else if (kind == "select") {
        combo.showPopup();
        popup = combo.view()->parentWidget();
    } else {
        QHelpEvent event(QEvent::ToolTip, button.rect().center(),
                         button.mapToGlobal(button.rect().center()));
        QApplication::sendEvent(&button, &event);
        popup = owner.findChild<QWidget*>("designTooltip");
    }
    QVERIFY(popup);
    QCoreApplication::processEvents();
    QVERIFY2(!popup->isWindow(), "Popup must render as part of its owner window");
    QCOMPARE(popup->window(), &owner);
    QVERIFY(owner.rect().contains(QRect(popup->mapTo(&owner, QPoint()), popup->size())));
    if (kind == "menu") {
        theme.setMode(choscordb::design::ThemeMode::Dark);
        theme.applyTo(owner);
        QCOMPARE(popup->palette().color(QPalette::Window), QColor("#0f0f0f"));
        QVERIFY(popup->isVisible());
        theme.setMode(choscordb::design::ThemeMode::Light);
        theme.applyTo(owner);
        QCOMPARE(popup->palette().color(QPalette::Window), QColor("#ffffff"));
        QVERIFY(popup->isVisible());
    }
    if (kind == "tooltip") {
        QVERIFY(popup->testAttribute(Qt::WA_TransparentForMouseEvents));
        owner.resize(250, 180);
        QVERIFY(!popup->isVisible());
    }
    popup->hide();
}

void ControlStyleTest::embeddedPopupInputAndLifetime() {
    QWidget owner;
    QWidget secondOwner;
    choscordb::design::ThemeManager theme;
    theme.applyTo(owner);
    owner.setGeometry(200, 200, 640, 480);
    QPushButton outside("Outside", &owner);
    outside.setGeometry(500, 400, 100, 30);
    QSignalSpy clicked(&outside, &QPushButton::clicked);
    QMenu menu(&owner);
    QAction* action = menu.addAction("Run query");
    auto* submenu = menu.addMenu("Export");
    QAction* nestedAction = submenu->addAction("CSV");
    QComboBox combo(&owner);
    combo.addItems({"One", "Two", "Three"});
    combo.setGeometry(200, 100, 200, 30);
    owner.show();
    QVERIFY(QTest::qWaitForWindowActive(&owner));
    QVERIFY(!menu.isVisible());
    QVERIFY(!combo.view()->isVisible());
    QTimer::singleShot(0, &menu, [&] {
        QVERIFY(!menu.isWindow());
        menu.setActiveAction(action);
        QTest::keyClick(owner.windowHandle(), Qt::Key_Return);
    });
    QCOMPARE(menu.exec(owner.mapToGlobal(QPoint(150, 150))), action);
    QVERIFY(!menu.isVisible());
    menu.popup(owner.mapToGlobal(QPoint(450, 250)));
    menu.setActiveAction(submenu->menuAction());
    QTest::keyClick(&menu, Qt::Key_Right);
    QTRY_VERIFY(submenu->isVisible());
    QVERIFY(!submenu->isWindow());
    QVERIFY(owner.rect().contains(submenu->geometry()));
    QSignalSpy triggered(nestedAction, &QAction::triggered);
    submenu->setActiveAction(nestedAction);
    QTest::mouseClick(owner.windowHandle(), Qt::LeftButton, {},
                      submenu->mapTo(&owner, submenu->actionGeometry(nestedAction).center()));
    QCOMPARE(triggered.count(), 1);
    QVERIFY(!menu.isVisible());
    QVERIFY(!submenu->isVisible());
    menu.popup(owner.mapToGlobal(QPoint(150, 150)));
    menu.setActiveAction(submenu->menuAction());
    QTest::keyClick(&menu, Qt::Key_Right);
    QTRY_VERIFY(submenu->isVisible());
    QSignalSpy parentTriggered(action, &QAction::triggered);
    QTest::mouseClick(owner.windowHandle(), Qt::LeftButton, {},
                      menu.mapTo(&owner, menu.actionGeometry(action).center()));
    QCOMPARE(parentTriggered.count(), 1);
    QVERIFY(!menu.isVisible());
    QVERIFY(!submenu->isVisible());
    menu.popup(owner.mapToGlobal(QPoint(150, 150)));
    QTest::mouseClick(&outside, Qt::LeftButton);
    QVERIFY(!menu.isVisible());
    QCOMPARE(clicked.count(), 0);
    combo.showPopup();
    QVERIFY(!combo.view()->parentWidget()->isWindow());
    QTest::keyClick(combo.view(), Qt::Key_Down);
    QTest::keyClick(combo.view(), Qt::Key_Return);
    QCOMPARE(combo.currentIndex(), 1);
    combo.showPopup();
    QTest::keyClick(combo.view(), Qt::Key_Escape);
    QVERIFY(!combo.view()->isVisible());
    combo.showPopup();
    QTest::mouseClick(&outside, Qt::LeftButton);
    QVERIFY(!combo.view()->isVisible());
    QCOMPARE(clicked.count(), 0);
    auto* temporary = new QPushButton("Temporary", &owner);
    auto* ownedMenu = new QMenu(temporary);
    ownedMenu->addAction("Close");
    ownedMenu->popup(owner.mapToGlobal(QPoint(150, 150)));
    QPointer<QMenu> guard(ownedMenu);
    delete temporary;
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    QVERIFY(guard.isNull());
    secondOwner.resize(400, 300);
    theme.applyTo(secondOwner);
    combo.setParent(&secondOwner);
    combo.move(20, 20);
    combo.show();
    secondOwner.show();
    QCoreApplication::processEvents();
    combo.showPopup();
    QCOMPARE(combo.view()->parentWidget()->window(), &secondOwner);
    QVERIFY(secondOwner.rect().contains(combo.view()->parentWidget()->geometry()));
    combo.hidePopup();
}

void ControlStyleTest::fontComboResizePreservesOwnerGeometry() {
    QWidget owner;
    choscordb::design::ThemeManager theme;
    theme.applyTo(owner);
    owner.resize(1000, 600);
    QFontComboBox combo(&owner);
    combo.setGeometry(20, 20, 200, 32);
    owner.show();
    QCoreApplication::processEvents();
    QCOMPARE(owner.size(), QSize(1000, 600));
    const QSize originalSize = owner.size();
    const QSize originalMinimum = owner.minimumSize();
    const QSize originalMaximum = owner.maximumSize();
    const int originalFieldWidth = combo.lineEdit()->width();
    combo.resize(300, 32);
    QCoreApplication::processEvents();
    QCOMPARE(owner.size(), originalSize);
    QCOMPARE(owner.minimumSize(), originalMinimum);
    QCOMPARE(owner.maximumSize(), originalMaximum);
    QVERIFY(combo.lineEdit()->width() > originalFieldWidth);
    QVERIFY(combo.count() > 1);
    combo.setCurrentIndex(0);
    combo.showPopup();
    QVERIFY(!combo.view()->parentWidget()->isWindow());
    QCOMPARE(combo.view()->window(), &owner);
    QVERIFY(owner.rect().contains(combo.view()->parentWidget()->geometry()));
    QTest::keyClick(combo.view(), Qt::Key_Down);
    QTest::keyClick(combo.view(), Qt::Key_Return);
    QCOMPARE(combo.currentIndex(), 1);
    combo.showPopup();
    combo.resize(350, 32);
    QVERIFY(!combo.view()->isVisible());
    QCOMPARE(owner.size(), originalSize);
    QCOMPARE(owner.minimumSize(), originalMinimum);
    QCOMPARE(owner.maximumSize(), originalMaximum);
}
