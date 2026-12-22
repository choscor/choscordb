#include "design_system/button/button.h"
#include "dialog_layout_guard.h"
#include "screens/line_sharpness.h"
#include "screens/screen_catalog.h"
#include "sharded_test_main.h"
#include <QHeaderView>
#include <QLabel>
#include <QPainter>
#include <QPushButton>
#include <QScrollBar>

class ScreenScalingTest final : public QObject {
    Q_OBJECT

  private slots:
    void mainScreensStaySharpAndComplete_data() { addRows(choscordb::test::mainScreens()); }
    void mainScreensStaySharpAndComplete() { check(); }
    void dialogsStaySharpAndComplete_data() { addRows(choscordb::test::dialogScreens()); }
    void dialogsStaySharpAndComplete() { check(); }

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

int main(int argc, char** argv) {
    qputenv("FONTCONFIG_FILE", CHOSCORDB_SCREEN_FONTS);
    return runShardedTests<ScreenScalingTest>(argc, argv);
}

#include "screen_scaling_test.moc"
