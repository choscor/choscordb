#include "design_system/meter_cell/meter_cell.h"
#include "design_system/theme.h"
#include "preview_test.h"
#include "tools/preview/preview_window.h"
#include <QTreeView>
#include <QtTest>

void PreviewTest::meterCellSpecimenScalesTheBarInBothThemes() {
    using namespace choscordb::design;
    PreviewWindow window;
    QVERIFY(window.selectSpecimen("meter-cell"));
    window.show();
    QCoreApplication::processEvents();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* table = window.findChild<QWidget*>(name)->findChild<QTreeView*>("previewMeterCells");
        QVERIFY(table && table->isVisible());
        QVERIFY(dynamic_cast<MeterCellDelegate*>(table->itemDelegateForColumn(1)));
        table->resizeColumnToContents(1);
        QCoreApplication::processEvents();
        const auto colors = resolvedThemeForWidget(*table).colors;
        const auto filled = [&](int row, StatusTone tone) {
            const auto image =
                table->viewport()->grab(table->visualRect(table->model()->index(row, 1))).toImage();
            const auto color = statusToneColor(colors, tone);
            int count = 0;
            for (int x = 0; x < image.width(); ++x)
                count += image.pixelColor(x, image.height() / 2) == color;
            return count;
        };
        const int small = filled(0, StatusTone::Brand);
        const int medium = filled(1, StatusTone::Brand);
        const int slowest = filled(2, StatusTone::Warning);
        QVERIFY2(small > 0 && medium > 2 * small && slowest > 2 * medium,
                 qPrintable(QString("%1 %2 %3").arg(small).arg(medium).arg(slowest)));
        QCOMPARE(filled(3, StatusTone::Brand), 0);
        QCOMPARE(filled(4, StatusTone::Brand), 0);
    }
}
