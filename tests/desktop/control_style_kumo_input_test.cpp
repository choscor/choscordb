#include "control_style_test.h"
#include "design_system/colors/colors.h"
#include "design_system/control_style.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/theme.h"
#include "design_system/theme_manager.h"
#include "ink_checks.h"
#include <QAbstractItemView>
#include <QCheckBox>
#include <QComboBox>
#include <QKeySequenceEdit>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QSpinBox>
#include <QStyle>
#include <QVBoxLayout>
#include <QtTest>

void ControlStyleTest::fieldsUseTheKumoInputSurface() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Dark);
    theme.applyTo(root);
    auto* layout = new QVBoxLayout(&root);
    auto* field = new QLineEdit(&root);
    auto* area = new QPlainTextEdit(&root);
    auto* select = new QComboBox(&root);
    select->addItem("PostgreSQL");
    layout->addWidget(field);
    layout->addWidget(area);
    layout->addWidget(select);
    root.resize(320, 260);
    root.show();
    QVERIFY(QTest::qWaitForWindowExposed(&root));
    const auto colors = resolvedThemeForWidget(root).colors;
    const auto pixel = [](QWidget* widget, QPoint point) {
        return widget->grab().toImage().pixelColor(point);
    };
    QCOMPARE(QFontInfo(field->font()).pixelSize(), 14);
    QCOMPARE(QFontInfo(select->font()).pixelSize(), 14);
    QCOMPARE(pixel(field, QPoint(field->width() / 2, field->height() / 2)), colors.control);
    QCOMPARE(pixel(area, QPoint(area->width() / 2, area->height() / 2)), colors.control);
    QCOMPARE(pixel(select, QPoint(select->width() / 3, select->height() / 2)), colors.control);
    field->setFocus(Qt::MouseFocusReason);
    QTRY_VERIFY(field->hasFocus());
    QVERIFY(pixel(field, QPoint(field->width() / 2, 0)) != colors.line);
    field->clearFocus();
    QCOMPARE(pixel(field, QPoint(field->width() / 2, 0)), colors.line);
    QTest::mouseMove(field, field->rect().center());
    QCOMPARE(pixel(field, QPoint(field->width() / 2, 0)), colors.line);
    QTest::mouseMove(select, select->rect().center());
    QTRY_COMPARE(pixel(select, QPoint(select->width() / 3, select->height() / 2)), colors.tint);
    field->setProperty("invalid", true);
    field->style()->unpolish(field);
    field->style()->polish(field);
    QCOMPARE(pixel(field, QPoint(field->width() / 2, 0)), colors.danger);
    select->showPopup();
    QTRY_VERIFY(select->view()->isVisible());
    const auto popup = select->view()->grab().toImage();
    QCOMPARE(popup.pixelColor(popup.width() - 4, popup.height() - 4), colors.control);
    select->hidePopup();
}

void ControlStyleTest::selectShowsTheSubtleKumoUpDownCaret() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(root);
    auto* layout = new QVBoxLayout(&root);
    auto* select = new QComboBox(&root);
    select->addItem("PostgreSQL");
    layout->addWidget(select);
    root.resize(240, 80);
    root.show();
    QVERIFY(QTest::qWaitForWindowExposed(&root));
    root.setFocus();
    const auto colors = resolvedThemeForWidget(root).colors;
    const auto image = root.grab(select->geometry()).toImage();
    const int right = select->width() - spacing(Spacing::Three);
    const int left = right - dimension(Dimension::Icon);
    const int middle = select->height() / 2;
    int above = 0;
    int below = 0;
    int darker = 0;
    for (int y = 0; y < image.height(); ++y)
        for (int x = left; x < right; ++x)
            if (image.pixelColor(x, y).lightness() < colors.textSubtle.lightness() - 24)
                ++darker;
            else if (choscordb::test::blendedInk(image.pixelColor(x, y), colors.textSubtle,
                                                 colors.control))
                ++(y < middle ? above : below);
    QCOMPARE(darker, 0);
    QVERIFY2(above > 4 && below > 4, qPrintable(QStringLiteral("%1 %2").arg(above).arg(below)));
    select->showPopup();
    QTRY_VERIFY(select->view()->isVisible());
    QCOMPARE(select->view()->viewport()->geometry().top(), 1 + spacing(Spacing::OneHalf));
    const auto popup = select->view()->grab().toImage();
    QCOMPARE(popup.pixelColor(popup.width() / 2, 0), composite(colors.line, colors.base));
    select->hidePopup();
}

void ControlStyleTest::checksAndRadiosKeepTheKumoLabelGap() {
    using namespace choscordb::design;
    ControlStyle style;
    QCOMPARE(style.pixelMetric(QStyle::PM_CheckBoxLabelSpacing), spacing(Spacing::Two));
    QCOMPARE(style.pixelMetric(QStyle::PM_RadioButtonLabelSpacing), spacing(Spacing::Two));
}

void ControlStyleTest::darkSwitchUsesTheKumoPaletteTrackAndThumb() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Dark);
    theme.applyTo(root);
    QCheckBox toggle("Save query history", &root);
    toggle.setProperty("designRole", "switch");
    toggle.resize(220, 32);
    root.resize(240, 60);
    root.show();
    toggle.clearFocus();
    QStyleOptionButton option;
    option.initFrom(&toggle);
    const auto indicator =
        toggle.style()->subElementRect(QStyle::SE_CheckBoxIndicator, &option, &toggle);
    const auto off = toggle.grab().toImage();
    QCOMPARE(off.pixelColor(indicator.left() + 9, indicator.top() + 9), QColor("#1f1f1f"));
    QCOMPARE(off.pixelColor(indicator.left() + 27, indicator.top() + 9), QColor("#404040"));
    toggle.setChecked(true);
    const auto on = toggle.grab().toImage();
    QCOMPARE(on.pixelColor(indicator.left() + 9, indicator.top() + 9), QColor("#155dfc"));
    QCOMPARE(on.pixelColor(indicator.left() + 27, indicator.top() + 9), QColor("#8ec5ff"));
}

void ControlStyleTest::menusUseTheKumoDropdownPopup() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.setMode(ThemeMode::Dark);
    theme.applyTo(root);
    QMenu menu(&root);
    menu.addAction("Copy");
    auto* disabled = menu.addAction("Paste");
    disabled->setEnabled(false);
    root.resize(300, 300);
    root.show();
    menu.popup(root.mapToGlobal(QPoint(20, 20)));
    QTRY_VERIFY(menu.isVisible());
    const auto colors = resolvedThemeForWidget(root).colors;
    const int margin = detail::menuShadowMargin();
    const auto image = menu.grab().toImage();
    const auto copy = menu.actionGeometry(menu.actions().first());
    QCOMPARE(copy.top(), margin + 1 + spacing(Spacing::OneHalf));
    QCOMPARE(image.pixelColor(copy.right() - 2, copy.center().y()), colors.control);
    QCOMPARE(image.pixelColor(image.width() / 2, margin), colors.line);
    QCOMPARE(QFontInfo(menu.font()).pixelSize(), 14);
    menu.close();
}

void ControlStyleTest::tooltipPointsTheKumoArrowAtItsOwner() {
    using namespace choscordb::design;
    QWidget root;
    ThemeManager theme;
    theme.applyTo(root);
    auto* field = new QLineEdit(&root);
    field->setToolTip("Synthetic tooltip");
    field->setGeometry(40, 160, 120, 32);
    root.resize(320, 240);
    root.show();
    QVERIFY(QTest::qWaitForWindowExposed(&root));
    QHelpEvent help(QEvent::ToolTip, QPoint(10, 10), field->mapToGlobal(QPoint(10, 10)));
    QApplication::sendEvent(field, &help);
    QApplication::processEvents();
    auto* tooltip = root.findChild<QWidget*>("designTooltip");
    QVERIFY(tooltip);
    QVERIFY(tooltip->isVisible());
    const auto image = tooltip->grab().toImage();
    const auto lowestOpaqueRow = [&image](int x) {
        int lowest = -1;
        for (int y = 0; y < image.height(); ++y)
            if (image.pixelColor(x, y).alpha() == 255)
                lowest = y;
        return lowest;
    };
    const int tip = field->x() + field->width() / 2 - tooltip->x();
    const int body = lowestOpaqueRow(tip + 30);
    QVERIFY(body > 0);
    QVERIFY(lowestOpaqueRow(tip) - body >= 4);
    QVERIFY(lowestOpaqueRow(tip) - body <= 5);
    QCOMPARE(image.pixelColor(tip, body + 3), resolvedThemeForWidget(root).colors.base);
    QVERIFY(field->y() - tooltip->y() - lowestOpaqueRow(tip) >= 3);
}

void ControlStyleTest::fieldCornersAreOneContinuousRing_data() {
    QTest::addColumn<QString>("kind");
    QTest::addColumn<bool>("dark");
    QTest::addColumn<int>("scale");
    for (const auto* kind : {"line", "keys", "select", "spin", "area"})
        for (const bool dark : {false, true})
            for (const int scale : {1, 2})
                QTest::addRow("%s-%s-%dx", kind, dark ? "dark" : "light", scale)
                    << QString::fromLatin1(kind) << dark << scale;
}

void ControlStyleTest::fieldCornersAreOneContinuousRing() {
    using namespace choscordb::design;
    QFETCH(QString, kind);
    QFETCH(bool, dark);
    QFETCH(int, scale);
    QWidget root;
    ThemeManager theme;
    theme.setMode(dark ? ThemeMode::Dark : ThemeMode::Light);
    theme.applyTo(root);
    auto* layout = new QVBoxLayout(&root);
    QWidget* field = nullptr;
    if (kind == QLatin1String("line"))
        field = new QLineEdit(&root);
    else if (kind == QLatin1String("keys"))
        field = new QKeySequenceEdit(QKeySequence("Shift+Ctrl+L"), &root);
    else if (kind == QLatin1String("select"))
        field = new QComboBox(&root);
    else if (kind == QLatin1String("spin"))
        field = new QSpinBox(&root);
    else
        field = new QPlainTextEdit(&root);
    field->setFocusPolicy(Qt::NoFocus);
    for (auto* child : field->findChildren<QWidget*>())
        child->setFocusPolicy(Qt::NoFocus);
    layout->addWidget(field);
    root.resize(200, 120);
    root.show();
    QVERIFY(QTest::qWaitForWindowExposed(&root));
    QImage image(root.size() * scale, QImage::Format_ARGB32_Premultiplied);
    image.setDevicePixelRatio(scale);
    root.render(&image);
    const QPoint origin = field->geometry().topLeft() * scale;
    const auto ink = [&](int x, int y) {
        const int lightness = image.pixelColor(origin + QPoint(x, y)).lightness();
        return dark ? lightness : 255 - lightness;
    };
    const int middle = field->width() * scale / 2;
    int edge = 0;
    for (int y = 0; y < scale; ++y)
        edge = std::max(edge, ink(middle, y));
    const int corner = radius(Radius::Large) * scale;
    for (int y = 0; y < corner; ++y)
        for (int x = 0; x < corner; ++x)
            QVERIFY2(ink(x, y) <= edge + 2,
                     qPrintable(QStringLiteral("(%1,%2) ink %3 is above the edge ink %4")
                                    .arg(x)
                                    .arg(y)
                                    .arg(ink(x, y))
                                    .arg(edge)));
}

void ControlStyleTest::fieldRingKeepsTheStateColor_data() {
    QTest::addColumn<QString>("state");
    QTest::addColumn<bool>("dark");
    for (const auto* state : {"rest", "readOnly", "focus", "invalid", "disabled"})
        for (const bool dark : {false, true})
            QTest::addRow("%s-%s", state, dark ? "dark" : "light")
                << QString::fromLatin1(state) << dark;
}

void ControlStyleTest::fieldRingKeepsTheStateColor() {
    using namespace choscordb::design;
    QFETCH(QString, state);
    QFETCH(bool, dark);
    QWidget root;
    ThemeManager theme;
    theme.setMode(dark ? ThemeMode::Dark : ThemeMode::Light);
    theme.applyTo(root);
    auto* layout = new QVBoxLayout(&root);
    auto* field = new QLineEdit(&root);
    auto* other = new QLineEdit(&root);
    layout->addWidget(field);
    layout->addWidget(other);
    root.resize(200, 120);
    root.show();
    QVERIFY(QTest::qWaitForWindowExposed(&root));
    other->setFocus();
    QTRY_VERIFY(other->hasFocus());
    const auto colors = resolvedThemeForWidget(root).colors;
    QColor ring = colors.line;
    if (state == QLatin1String("readOnly")) {
        field->setReadOnly(true);
        ring = colors.hairline;
    } else if (state == QLatin1String("focus")) {
        field->setFocus();
        QTRY_VERIFY(field->hasFocus());
        ring = withOpacity(colors.focus, 0.5);
    } else if (state == QLatin1String("invalid")) {
        field->setProperty("invalid", true);
        ring = colors.danger;
    } else if (state == QLatin1String("disabled")) {
        field->setEnabled(false);
        ring = withOpacity(colors.line, 0.5);
    }
    QImage image(root.size() * 2, QImage::Format_ARGB32_Premultiplied);
    image.setDevicePixelRatio(2);
    root.render(&image);
    const QPoint top = field->geometry().topLeft() * 2 + QPoint(field->width(), 0);
    const auto expected = composite(ring, image.pixelColor(top - QPoint(0, 2)));
    const auto actual = image.pixelColor(top);
    const auto near = [](int a, int b) { return std::abs(a - b) <= 2; };
    QVERIFY2(near(actual.red(), expected.red()) && near(actual.green(), expected.green()) &&
                 near(actual.blue(), expected.blue()),
             qPrintable(actual.name() + QStringLiteral(" != ") + expected.name()));
}
