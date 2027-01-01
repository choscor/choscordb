#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "screens/keyboard_walk.h"
#include "screens/screen_catalog.h"
#include "sharded_test_main.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractButton>

class KeyboardWalkTest final : public QObject {
    Q_OBJECT

  private slots:
    void mainScreensAreNamedAndReachable_data() { addRows(choscordb::test::mainScreens()); }
    void mainScreensAreNamedAndReachable() { walk(); }
    void firstDialogsAreNamedAndReachable_data() { addRows(choscordb::test::firstDialogScreens()); }
    void firstDialogsAreNamedAndReachable() { walk(); }
    void lastDialogsAreNamedAndReachable_data() { addRows(choscordb::test::lastDialogScreens()); }
    void lastDialogsAreNamedAndReachable() { walk(); }

  private:
    static void pressEscape(choscordb::test::ScreenStage& stage) {
        QTimer discard;
        connect(&discard, &QTimer::timeout, [&stage] {
            const auto* question = qobject_cast<choscordb::ConfirmationDialog*>(
                choscordb::design::DialogPresentation::activeDialog(&stage.window()));
            if (question && question->isVisible())
                for (auto* button : question->buttons())
                    if (question->buttonRole(button) == QMessageBox::AcceptRole)
                        button->click();
        });
        discard.start(10);
        QTest::keyClick(QApplication::focusWidget(), Qt::Key_Escape);
    }
    static void addRows(const QList<choscordb::test::Screen>& screens) {
        QTest::addColumn<int>("index");
        for (qsizetype index = 0; index < screens.size(); ++index)
            QTest::newRow(qPrintable(screens.at(index).name)) << int(index);
    }
    static void walk() {
        const QString name = QTest::currentDataTag();
        const auto screens = choscordb::test::allScreens();
        const auto screen = std::ranges::find(screens, name, &choscordb::test::Screen::name);
        choscordb::test::ScreenStage stage("light");
        QCOMPARE(stage.prepare(), QString());
        const QPointer<QWidget> before = stage.editor();
        before->setFocus();
        QTRY_VERIFY(before->hasFocus());
        QCOMPARE(screen->open(stage), QString());
        stage.settle();
        auto problems = choscordb::test::unnamedControls(stage.surface());
        problems << choscordb::test::unevenRows(stage.surface());
        problems << choscordb::test::keyboardProblems(stage.surface());
        problems << choscordb::test::repeatedFailures(stage.window());
        if (!choscordb::test::comesToRest(stage.surface()))
            problems << "The screen repeats its layout and keeps the processor busy";
        if (stage.dialog()) {
            const QPointer<QDialog> dialog = stage.dialog();
            const bool separateWindow = dialog->isWindow();
            pressEscape(stage);
            if (dialog && dialog->isVisible())
                problems << "Escape does not close the dialog";
            stage.closeDialog();
            if (separateWindow)
                stage.window().activateWindow();
            QCoreApplication::processEvents();
            if (QApplication::focusWidget() != before)
                problems << "The focus did not return to the editor when the dialog closed";
        }
        QVERIFY2(problems.isEmpty(), qPrintable("\n  " + problems.join("\n  ")));
    }
};

int main(int argc, char** argv) {
    return runShardedTests<KeyboardWalkTest>(argc, argv);
}

#include "keyboard_walk_test.moc"
