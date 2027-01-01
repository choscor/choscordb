#include "screens/picture_compare.h"
#include "screens/screen_catalog.h"
#include "sharded_test_main.h"

class ScreenPicturesTest final : public QObject {
    Q_OBJECT

  private slots:
    void initTestCase() { QVERIFY(QDir().mkpath(outputFolder())); }
    void lightMainScreensMatch_data() { addRows(choscordb::test::mainScreens()); }
    void lightMainScreensMatch() { compare("light"); }
    void darkMainScreensMatch_data() { addRows(choscordb::test::mainScreens()); }
    void darkMainScreensMatch() { compare("dark"); }
    void lightFirstDialogsMatch_data() { addRows(choscordb::test::firstDialogScreens()); }
    void lightFirstDialogsMatch() { compare("light"); }
    void lightLastDialogsMatch_data() { addRows(choscordb::test::lastDialogScreens()); }
    void lightLastDialogsMatch() { compare("light"); }
    void darkFirstDialogsMatch_data() { addRows(choscordb::test::firstDialogScreens()); }
    void darkFirstDialogsMatch() { compare("dark"); }
    void darkLastDialogsMatch_data() { addRows(choscordb::test::lastDialogScreens()); }
    void darkLastDialogsMatch() { compare("dark"); }
    void everyApprovedPictureHasAScreen() {
        QStringList expected;
        for (const auto& screen : choscordb::test::allScreens())
            for (const auto* theme : {"light", "dark"})
                expected << QString("%1-%2.png").arg(theme, screen.name);
        for (const auto& file : QDir(CHOSCORDB_APPROVED_PICTURES).entryList({"*.png"}))
            QVERIFY2(expected.contains(file), qPrintable("No screen uses the picture " + file));
    }

  private:
    static QString outputFolder() {
        return qEnvironmentVariable("CHOSCORDB_SCREEN_PICTURES", "screen-pictures");
    }
    static void addRows(const QList<choscordb::test::Screen>& screens) {
        QTest::addColumn<int>("index");
        for (qsizetype index = 0; index < screens.size(); ++index)
            QTest::newRow(qPrintable(screens.at(index).name)) << int(index);
    }
    static void compare(const QString& theme) {
        const QDir output(QDir(outputFolder()).absolutePath());
        const QString name = QTest::currentDataTag();
        const auto screens = choscordb::test::allScreens();
        const auto screen = std::ranges::find(screens, name, &choscordb::test::Screen::name);
        choscordb::test::ScreenStage stage(theme);
        QCOMPARE(stage.prepare(), QString());
        QCOMPARE(screen->open(stage), QString());
        const auto actual = stage.picture();
        QVERIFY2(!actual.isNull(), "The screen did not come to rest");
        const auto file = QString("%1-%2.png").arg(theme, name);
        QVERIFY(actual.save(output.filePath(file)));
        const QImage approved(QDir(CHOSCORDB_APPROVED_PICTURES).filePath(file));
        const auto help = QString("Look at %1. If the change is correct, run "
                                  "python3 scripts/dev/screen_pictures.py approve %2")
                              .arg(output.filePath(file), file.chopped(4));
        QVERIFY2(!approved.isNull(), qPrintable("No approved picture exists. " + help));
        const auto difference = choscordb::test::comparePictures(approved, actual);
        const auto marked = output.filePath(file.chopped(4) + ".changes.png");
        if (difference.matches) {
            QFile::remove(marked);
            return;
        }
        QVERIFY(difference.marked.save(marked));
        if (approved.size() != actual.size())
            QFAIL(qPrintable(QString("The size of the screen changed from %1x%2 to %3x%4. %5")
                                 .arg(approved.width())
                                 .arg(approved.height())
                                 .arg(actual.width())
                                 .arg(actual.height())
                                 .arg(help)));
        const auto area = difference.area;
        QFAIL(qPrintable(QString("The screen changed: %1 pixels in the area %2,%3 %4x%5. %6")
                             .arg(difference.changedPixels)
                             .arg(area.x())
                             .arg(area.y())
                             .arg(area.width())
                             .arg(area.height())
                             .arg(help)));
    }
};

int main(int argc, char** argv) {
    qputenv("FONTCONFIG_FILE", CHOSCORDB_SCREEN_FONTS);
    return runShardedTests<ScreenPicturesTest>(argc, argv);
}

#include "screen_pictures_test.moc"
