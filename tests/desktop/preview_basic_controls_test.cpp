#include "design_system/button/button.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include "preview_test.h"
#include "tools/preview/preview_window.h"

#include <QCheckBox>
#include <QLabel>
#include <QSplitter>
#include <QtTest>

void PreviewTest::editorResultsSplitUsesEqualPanesInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("separators-splitters"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* splitter = host->findChild<QSplitter*>("previewEditorResultsSplit");
        QVERIFY(splitter);
        QCOMPARE(splitter->orientation(), Qt::Vertical);
        const auto sizes = splitter->sizes();
        QVERIFY(qAbs(sizes[0] - sizes[1]) <= 2);
    }
}

void PreviewTest::switchSpecimenUsesRealControlsInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("switches"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* off = host->findChild<QCheckBox*>("previewSwitchOff");
        auto* on = host->findChild<QCheckBox*>("previewSwitchOn");
        QVERIFY(off && on);
        QVERIFY(off->isVisible() && on->isVisible());
        QCOMPARE(off->property("designRole").toString(), QString("switch"));
        QCOMPARE(on->property("designRole").toString(), QString("switch"));
        QVERIFY(!off->isChecked());
        QVERIFY(on->isChecked());
    }
}

void PreviewTest::panelStateSpecimenShowsEachPlaceholderInBothThemes() {
    using namespace choscordb::design;
    PreviewWindow window;
    QVERIFY(window.selectSpecimen("panel-state"));
    window.show();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        for (const auto* placeholder : {"previewPanelEmpty", "previewPanelNoMatch"}) {
            auto* label = host->findChild<Text*>(placeholder);
            QVERIFY(label && label->isVisible());
            QCOMPARE(label->property("designRole").toString(), QString("description"));
            QVERIFY(label->foregroundRole() != QPalette::PlaceholderText);
            const auto colors = resolvedThemeForWidget(*label).colors;
            QVERIFY(contrastRatio(colors.textSubtle, colors.base) >= 4.5);
            QCOMPARE(label->palette().color(label->foregroundRole()), colors.textSubtle);
            const auto capture = label->grab();
            const auto image = capture.toImage();
            const qreal scale = capture.devicePixelRatio();
            const int middle = label->height() / 2;
            QCOMPARE(image.pixelColor(QPoint(0, middle) * scale),
                     image.pixelColor(QPoint(6, middle) * scale));
        }
        auto* group = host->findChild<QWidget*>("previewPanelIcon");
        QVERIFY(group && group->isVisible());
        auto* icon = group->findChild<QLabel*>("panelStateIcon");
        auto* iconText = group->findChild<Text*>("previewPanelIconText");
        QVERIFY(icon && iconText);
        const int side = dimension(Dimension::PanelStateIcon);
        QCOMPARE(icon->pixmap().deviceIndependentSize(), QSizeF(side, side));
        QCOMPARE(iconText->y() - icon->geometry().bottom() - 1, spacing(Spacing::Three));
        const auto textImage = iconText->grab().toImage();
        const auto background = textImage.pixel(0, 0);
        int inkTop = -1;
        for (int y = 0; y < textImage.height() && inkTop < 0; ++y)
            for (int x = 0; x < textImage.width() && inkTop < 0; ++x)
                if (textImage.pixel(x, y) != background)
                    inkTop = y;
        QVERIFY(inkTop >= 0);
        QVERIFY(inkTop / textImage.devicePixelRatio() < spacing(Spacing::Two));
        auto* failed = host->findChild<Text*>("previewPanelFailed");
        QVERIFY(failed && failed->isVisible());
        QCOMPARE(failed->property("designRole").toString(), QString("fieldError"));
        QCOMPARE(failed->property("state").toString(), QString("error"));
        QVERIFY(failed->text().startsWith("Could not load saved queries"));
    }
}

void PreviewTest::smallFieldsMatchSmallButtonsInBothThemes() {
    using namespace choscordb::design;
    PreviewWindow window;
    QVERIFY(window.selectSpecimen("fields"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* theme : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(theme);
        QVERIFY(host);
        Button button("Small", host);
        button.setButtonSize(ButtonSize::Small);
        for (const auto* name : {"field-small", "select-small"}) {
            auto* field = host->findChild<QWidget*>(name);
            QVERIFY(field);
            QCOMPARE(field->height(), button.height());
            QCOMPARE(field->font().pixelSize(), button.font().pixelSize());
            QCOMPARE(field->font().weight(), QFont::Normal);
        }
    }
}
