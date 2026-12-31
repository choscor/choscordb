#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "confirmation_checks.h"
#include "design_system/tabs/tabs_style.h"
#include "design_system/theme.h"
#include "toast_checks.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QDialog>
#include <QFile>
#include <QFrame>
#include <QHelpEvent>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QtTest>

class ConnectionSafetyTest : public QObject {
    Q_OBJECT
    static choscordb::SqlEditor* connect(choscordb::MainWindow& window,
                                         const choscordb::SavedProfile& profile) {
        window.show();
        if (!QTest::qWaitFor([&] {
                return window.findChild<choscordb::AppearanceController*>()->isReady() &&
                       window.findChild<QAction*>("newQuery")->isEnabled();
            }))
            return nullptr;
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        if (!window.findChild<choscordb::QueryWorkspace*>()->connectSavedProfile(profile))
            return nullptr;
        auto* run = window.findChild<QAction*>("runStatement");
        return QTest::qWaitFor([run] { return run->isEnabled(); }) ? editor : nullptr;
    }
    static choscordb::SavedProfile profile(const QString& environment, const QString& safety) {
        choscordb::SavedProfile value;
        value.id = "tagged-" + safety;
        value.name = "Tagged";
        value.driver = "sqlite";
        value.path = ":memory:";
        value.environment = environment;
        value.safety = safety;
        value.tone = environment == "production" ? "danger" : "success";
        value.tagLabel = environment == "production" ? "Production" : "Development";
        return value;
    }
    static choscordb::SavedProfile normalized(const choscordb::SavedProfile& value) {
        return choscordb::EngineAdapter::normalizeProfileDraft(value, value, {});
    }

  private slots:
    void assistantQuestionDefaultsToNotRunningAndClosesWithItsCaller() {
        choscordb::MainWindow window;
        window.show();
        auto* adapter = window.findChild<choscordb::QueryWorkspace*>()->adapter();
        const auto open = [&window] {
            return window.findChild<QPushButton*>("assistantQuestionApply");
        };
        const choscordb::AssistantQuestion question{
            7, "Let the assistant change Shop?", "Environment: Production.", "DELETE FROM orders"};
        emit adapter->assistantAsked(question);
        QTRY_VERIFY(open() && open()->isVisible());
        auto* stop = window.findChild<QPushButton*>("assistantQuestionCancel");
        QVERIFY(stop && stop->isDefault());
        QTRY_VERIFY(stop->hasFocus());
        auto* review = window.findChild<QWidget*>("assistantQuestionReview");
        QVERIFY(review->property("plainText").toString().contains("DELETE FROM orders"));
        review->setFocus();
        QSignalSpy approved(open(), &QPushButton::clicked);
        QTest::keyClick(review, Qt::Key_Return);
        QTRY_VERIFY(!open());
        QCOMPARE(approved.count(), 0);
        emit adapter->assistantAsked(question);
        QTRY_VERIFY(open() && open()->isVisible());
        emit adapter->assistantQuestionClosed(6);
        QCoreApplication::processEvents();
        QVERIFY(open() && open()->isVisible());
        emit adapter->assistantQuestionClosed(7);
        QTRY_VERIFY(!open());
        QCOMPARE(toastMessage(&window),
                 QString("Warning. The assistant's question closed. The statement did not run."));
    }
    void readOnlyRejectsWritesAndShowsTheTag() {
        choscordb::MainWindow window;
        auto* editor = connect(window, normalized(profile("production", "read_only")));
        QVERIFY(editor);
        auto* tag = window.findChild<QLabel*>("connectionTag");
        QVERIFY(tag && tag->isVisible());
        QCOMPARE(tag->text(), QString("Production"));
        QCOMPARE(tag->property("variant").toString(), QString("error"));
        auto* footer = window.findChild<QWidget*>("sqlResultFooter");
        QVERIFY(footer && footer->isAncestorOf(tag));
        QCOMPARE(footer->mapTo(footer->parentWidget(), QPoint()).x(), 0);
        QTRY_VERIFY(tag->width() >= tag->sizeHint().width());
        for (auto* label : footer->findChildren<QLabel*>(Qt::FindDirectChildrenOnly))
            QVERIFY(label == tag || !label->isVisible() ||
                    !label->geometry().intersects(tag->geometry()));
        auto* safety = window.findChild<QMenu*>("safetyLevelMenu");
        QVERIFY(safety && !safety->menuAction()->isEnabled());
        QCOMPARE(safety->title(), QString("Safety level: Read-only"));
        editor->setText("CREATE TABLE t (a int)");
        window.findChild<QAction*>("runStatement")->trigger();
        QVERIFY(toastMessage(&window).contains("read-only"));
        editor->setText("SELECT 42");
        window.findChild<QAction*>("runStatement")->trigger();
        auto* grid = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        QTemporaryDir files;
        QFile script(files.filePath("load.sql"));
        QVERIFY(script.open(QIODevice::WriteOnly));
        script.write("CREATE TABLE t (a INTEGER);\n");
        script.close();
        window.findChild<QAction*>("runSqlFile")->trigger();
        auto* dialog = window.findChild<QDialog*>("sqlFileDialog");
        QVERIFY(dialog);
        QTRY_VERIFY(dialog->isVisible());
        dialog->findChild<QLineEdit*>("sqlFilePath")->setText(script.fileName());
        dialog->findChild<QPushButton*>("sqlFileStart")->click();
        QString fieldError;
        for (auto* label : dialog->findChildren<QLabel*>())
            if (label->property("designRole").toString() == "fieldError" && label->isVisible())
                fieldError = label->text();
        QVERIFY2(fieldError.contains("read-only"), qPrintable(fieldError));
    }
    void sqlTabsShowTheToneOfTheirConnection() {
        choscordb::MainWindow window;
        auto* editor = connect(window, normalized(profile("production", "read_only")));
        QVERIFY(editor);
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* bar = dynamic_cast<choscordb::design::DocumentTabBar*>(tabs->tabBar());
        QVERIFY(bar);
        const int index = tabs->indexOf(editor);
        QTRY_COMPARE(bar->tabTone(index), std::optional(choscordb::design::StatusTone::Danger));
        QCOMPARE(bar->tabTagLabel(index), QString("Production"));
        const auto center = bar->tabRect(index).center();
        QHelpEvent help(QEvent::ToolTip, center, bar->mapToGlobal(center));
        QCoreApplication::sendEvent(bar, &help);
        QCOMPARE(bar->tabToolTip(index), tabs->tabText(index) + " · Production");
        const auto connection =
            window.findChild<choscordb::QueryWorkspace*>()->selectedConnection();
        QVERIFY(connection);
        emit window.objectContextSelected(*connection, R"(["main","sqlite_schema"])",
                                          "sqlite_schema", "table");
        QTRY_COMPARE(tabs->count(), 2);
        QTRY_COMPARE(bar->tabTone(tabs->currentIndex()),
                     std::optional(choscordb::design::StatusTone::Danger));
        editor->setConnectionTarget(std::nullopt);
        QTRY_VERIFY(!bar->tabTone(tabs->indexOf(editor)));
        QVERIFY(bar->tabTagLabel(tabs->indexOf(editor)).isEmpty());
    }
    void aColorOnlyConnectionShowsItsNameInTheTag() {
        choscordb::MainWindow window;
        auto colored = profile("development", "silent");
        colored.environment.clear();
        colored.color = "green";
        QVERIFY(connect(window, normalized(colored)));
        auto* tag = window.findChild<QLabel*>("connectionTag");
        QVERIFY(tag && tag->isVisible());
        QCOMPARE(tag->text(), QString("Tagged"));
        QCOMPARE(tag->property("variant").toString(), QString("success"));
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        auto* line = window.findChild<QFrame*>("connectionToneLine");
        QVERIFY(line);
        QTRY_VERIFY(line->isVisible());
        QVERIFY(line->height() > 0);
        QVERIFY(line->width() > tag->width());
        const auto success = choscordb::design::statusToneColor(
            choscordb::design::resolvedThemeForWidget(*line).colors,
            choscordb::design::StatusTone::Success);
        QCOMPARE(line->grab().toImage().pixelColor(line->width() / 2, 0).rgb(), success.rgb());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* untagged = qobject_cast<choscordb::SqlEditor*>(
            window.findChild<QTabWidget*>("editorTabs")->currentWidget());
        QVERIFY(untagged);
        untagged->setConnectionTarget(std::nullopt);
        QTRY_VERIFY(!line->isVisible());
    }
    void aSavedProfileEditUpdatesTheTagOfItsLiveConnection() {
        choscordb::MainWindow window;
        auto* editor = connect(window, normalized(profile("development", "silent")));
        QVERIFY(editor);
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* bar = dynamic_cast<choscordb::design::DocumentTabBar*>(tabs->tabBar());
        QTRY_COMPARE(bar->tabTone(tabs->indexOf(editor)),
                     std::optional(choscordb::design::StatusTone::Success));
        auto edited = profile("production", "silent");
        edited.id = "tagged-silent";
        emit window.findChild<choscordb::QueryWorkspace*>()->adapter()->profileSaved(
            0, normalized(edited), {});
        QTRY_COMPARE(bar->tabTone(tabs->indexOf(editor)),
                     std::optional(choscordb::design::StatusTone::Danger));
        QCOMPARE(bar->tabTagLabel(tabs->indexOf(editor)), QString("Production"));
        auto* tag = window.findChild<QLabel*>("connectionTag");
        QCOMPARE(tag->text(), QString("Production"));
        QCOMPARE(tag->property("variant").toString(), QString("error"));
        QCOMPARE(window.findChild<QFrame*>("connectionToneLine")->property("variant").toString(),
                 QString("danger"));
    }
    void confirmAllAsksBeforeEachStatementUntilTheSessionIsSilent() {
        choscordb::MainWindow window;
        auto* editor = connect(window, normalized(profile("development", "confirm_all")));
        QVERIFY(editor);
        QCOMPARE(window.findChild<QLabel*>("connectionTag")->property("variant").toString(),
                 QString("success"));
        editor->setText("SELECT 7");
        {
            const auto prompt = confirmNextPrompt();
            window.findChild<QAction*>("runStatement")->trigger();
            QCOMPARE(prompt.text(),
                     QString("This connection asks for confirmation before each statement."));
        }
        auto* grid = window.findChild<QTableView*>("queryResults");
        QTRY_COMPARE(grid->model()->rowCount(), 1);
        auto* menu = window.findChild<QMenu*>("safetyLevelMenu");
        QVERIFY(menu->menuAction()->isEnabled());
        QVERIFY(
            window.findChild<QMenu*>("queryOptionsMenu")->actions().contains(menu->menuAction()));
        for (auto* level : menu->actions())
            if (level->data() == "read_only")
                QVERIFY2(!level->isEnabled(),
                         "Read-only needs a read-only session from the connection profile");
        for (auto* level : menu->actions())
            if (level->data() == "silent")
                level->trigger();
        QCOMPARE(menu->title(), QString("Safety level: Silent"));
        editor->setText("DROP TABLE IF EXISTS missing");
        window.findChild<QAction*>("runStatement")->trigger();
        QTRY_VERIFY(window.findChild<QPlainTextEdit*>("queryMessages")
                        ->toPlainText()
                        .contains("Completed"));
    }
};

QTEST_MAIN(ConnectionSafetyTest)
#include "connection_safety_test.moc"
