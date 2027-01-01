#include "design_system/button/button.h"
#include "design_system/field/field.h"
#include "design_system/metrics/metrics.h"
#include "design_system/theme.h"
#include "design_system/theme_manager.h"
#include "dialog_layout_guard.h"
#include "screens/line_sharpness.h"
#include "screens/screen_catalog.h"
#include "sharded_test_main.h"
#include <QCheckBox>
#include <QComboBox>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QPainter>
#include <QPushButton>
#include <QScrollBar>
#include <QStyleOptionButton>
#include <QVBoxLayout>
#include <algorithm>

class ScreenScalingTest final : public QObject {
    Q_OBJECT

  private slots:
    void mainScreensStaySharpAndComplete_data() { addRows(choscordb::test::mainScreens()); }
    void mainScreensStaySharpAndComplete() { check(); }
    void firstDialogsStaySharpAndComplete_data() { addRows(choscordb::test::firstDialogScreens()); }
    void firstDialogsStaySharpAndComplete() { check(); }
    void lastDialogsStaySharpAndComplete_data() { addRows(choscordb::test::lastDialogScreens()); }
    void lastDialogsStaySharpAndComplete() { check(); }
    void focusRingsCoverWholePixels();

  private:
    static void addRows(const QList<choscordb::test::Screen>& screens) {
        QTest::addColumn<int>("index");
        for (qsizetype index = 0; index < screens.size(); ++index)
            QTest::newRow(qPrintable(screens.at(index).name)) << int(index);
    }
    static bool borderComesFromStyleSheet(const QWidget* widget) {
        for (; widget; widget = widget->parentWidget())
            if (qobject_cast<const QHeaderView*>(widget) || qobject_cast<const QLabel*>(widget) ||
                qobject_cast<const QScrollBar*>(widget) || widget->inherits("QTableCornerButton") ||
                (qobject_cast<const QPushButton*>(widget) &&
                 !qobject_cast<const choscordb::design::Button*>(widget)))
                return true;
        return false;
    }
    static void check() {
        const QString name = QTest::currentDataTag();
        const auto screens = choscordb::test::allScreens();
        const auto screen = std::ranges::find(screens, name, &choscordb::test::Screen::name);
        choscordb::test::ScreenStage stage("light");
        QCOMPARE(stage.prepare(), QString());
        const qreal scale = stage.window().devicePixelRatioF();
        QVERIFY2(scale > 1, "Set QT_SCALE_FACTOR to 1.25 or 1.5");
        QCOMPARE(screen->open(stage), QString());
        const auto picture = stage.picture();
        QVERIFY2(!picture.isNull(), "The screen did not come to rest");
        auto problems = choscordb::test::widgetLayoutProblems(stage.surface());
        for (const auto& line : choscordb::test::blurredLines(picture)) {
            const QPoint center = (QPointF(line.center()) / scale).toPoint();
            const auto* widget = stage.surface().childAt(center);
            if (!borderComesFromStyleSheet(widget))
                problems << QString("blurred line at %1,%2 %3x%4 in %5 %6")
                                .arg(center.x())
                                .arg(center.y())
                                .arg(line.width())
                                .arg(line.height())
                                .arg(widget ? widget->metaObject()->className() : "window")
                                .arg(widget ? widget->objectName() : QString());
        }
        QVERIFY2(problems.isEmpty(), qPrintable(problems.join('\n')));
    }
};

void ScreenScalingTest::focusRingsCoverWholePixels() {
    using namespace choscordb::design;
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.installOn(qApp);
    QWidget owner;
    auto* start = new QPushButton("Start", &owner);
    auto* field = new QLineEdit(&owner);
    auto* small = new QLineEdit(&owner);
    setFieldSize(*small, FieldSize::Small);
    auto* choice = new QComboBox(&owner);
    auto* button = new Button("Apply", &owner);
    auto* check = new QCheckBox("Select row", &owner);
    auto* toggle = new QCheckBox("Keep alive", &owner);
    toggle->setProperty("designRole", "switch");
    auto* layout = new QVBoxLayout(&owner);
    layout->setSpacing(13);
    for (QWidget* widget : QList<QWidget*>{start, field, small, choice, button, check, toggle})
        layout->addWidget(widget);
    owner.resize(323, 401);
    owner.show();
    owner.activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(&owner));
    start->setFocus(Qt::MouseFocusReason);
    const qreal scale = owner.devicePixelRatioF();
    const int thickness = int(focusSpec().ringWidth * scale);
    for (QWidget* widget : QList<QWidget*>{field, small, choice, button, check, toggle}) {
        QTest::keyClick(QApplication::focusWidget(), Qt::Key_Tab);
        QVERIFY(widget->hasFocus());
        QTest::qWait(300);
        const auto picture = owner.grab().toImage();
        QStyleOptionButton option;
        option.initFrom(widget);
        const auto shape =
            qobject_cast<QCheckBox*>(widget)
                ? widget->style()->subElementRect(QStyle::SE_CheckBoxIndicator, &option, widget)
                : widget->rect();
        const auto center = QPointF(widget->mapTo(&owner, shape.center())) * scale;
        const int top = int(widget->mapTo(&owner, shape.topLeft()).y() * scale) - 3 * thickness;
        QStringList column;
        for (int y = top; y < int(center.y()); ++y)
            column << picture.pixelColor(int(center.x()), y).name();
        const auto background = column.first();
        const auto outside =
            std::ranges::find_if(column, [&](const QString& color) { return color != background; });
        QVERIFY(outside != column.end());
        const auto inside = std::find_if(outside, column.end(),
                                         [&](const QString& color) { return color != *outside; });
        QVERIFY2(inside - outside == thickness, qPrintable(column.join(' ')));
    }
}

int main(int argc, char** argv) {
    qputenv("FONTCONFIG_FILE", CHOSCORDB_SCREEN_FONTS);
    return runShardedTests<ScreenScalingTest>(argc, argv);
}

#include "screen_scaling_test.moc"
