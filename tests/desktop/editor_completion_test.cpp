#include "app/main_window.h"
#include "app/object_kind_icon.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/theme_manager.h"
#include "models/navigator_model.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemView>
#include <QAction>
#include <QComboBox>
#include <QCompleter>
#include <QIcon>
#include <QTabWidget>
#include <QTimer>
#include <QVBoxLayout>
#include <QtTest>
#include <memory>
class EditorCompletionTest : public QObject {
    Q_OBJECT
  private slots:
    void modifiedReturnRunsItsActionWithoutInsertingSuggestion_data() {
        QTest::addColumn<bool>("enabled");
        QTest::newRow("enabled run") << true;
        QTest::newRow("disabled run") << false;
    }
    void modifiedReturnRunsItsActionWithoutInsertingSuggestion() {
        QFETCH(bool, enabled);
        choscordb::SqlEditor editor;
        QAction run(&editor);
        run.setShortcut(QKeySequence("Ctrl+Return"));
        run.setEnabled(enabled);
        editor.addAction(&run);
        QSignalSpy triggered(&run, &QAction::triggered);
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        editor.setText("sel");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 3);
        QCoreApplication::processEvents();
        controller.requestCompletion();
        auto* popup = controller.findChild<QCompleter*>()->popup();
        QTRY_VERIFY(popup->isVisible());
        QTest::keyClick(popup, Qt::Key_Return, Qt::ControlModifier);
        if (enabled) {
            QTRY_COMPARE(triggered.count(), 1);
            QCOMPARE(editor.text(), QString("sel"));
        } else {
            QTRY_VERIFY(!popup->isVisible());
            QCoreApplication::processEvents();
            QVERIFY(!editor.text().contains("SELECT"));
        }
    }
    void typingTriggersCompletionWithoutAnExplicitRequest() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(
            choscordb::CompletionService({{"users", R"("main"."users")", "table"}}));
        QTest::keyClicks(&editor, "us");
        auto* popup = controller.findChild<QCompleter*>()->popup();
        QTRY_VERIFY(popup->isVisible());
        QVERIFY2(!popup->isWindow(), "SQL suggestions must be part of the editor window");
        QCOMPARE(popup->window(), editor.window());
        QCOMPARE(popup->model()->index(0, 0).data(Qt::UserRole).toString(), QString("main.users"));
        QTest::keyClick(popup, Qt::Key_Escape);
        QCOMPARE(editor.text(), QString("us"));
    }
    void embeddedSuggestionsKeepTypingFocusAndFollowOwnerLifetime() {
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        auto* completer = controller.findChild<QCompleter*>();
        QPointer<QAbstractItemView> popup = completer->popup();
        auto owner = std::make_unique<QWidget>();
        owner->resize(640, 480);
        auto* layout = new QVBoxLayout(owner.get());
        auto* editor = new choscordb::SqlEditor(owner.get());
        layout->addWidget(editor);
        owner->show();
        owner->activateWindow();
        controller.setEditor(editor);
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        QTest::keyClicks(editor, "se");
        QTRY_VERIFY(popup->isVisible());
        QVERIFY(!popup->isWindow());
        QVERIFY(editor->hasFocus());
        QVERIFY(owner->rect().contains(QRect(popup->mapTo(owner.get(), QPoint()), popup->size())));
        QTest::keyClick(owner->windowHandle(), Qt::Key_L);
        QCOMPARE(editor->text(), QString("sel"));
        QTRY_VERIFY(popup->isVisible());
        QTest::keyClick(owner->windowHandle(), Qt::Key_Return);
        QTRY_COMPARE(editor->text(), QString("SELECT"));
        editor->undo();
        QCOMPARE(editor->text(), QString("sel"));
        editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, editor->length());
        owner->activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        QCoreApplication::processEvents();
        controller.requestCompletion();
        QTRY_VERIFY2(
            popup->isVisible(),
            qPrintable(QString("focus=%1 editorVisible=%2 target=%3 cursor=%4 anchor=%5 rows=%6")
                           .arg(editor->hasFocus())
                           .arg(editor->isVisible())
                           .arg(completer->widget() == editor)
                           .arg(editor->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS))
                           .arg(editor->SendScintilla(QsciScintilla::SCI_GETANCHOR))
                           .arg(popup->model()->rowCount())));
        owner->resize(500, 300);
        QVERIFY(!popup->isVisible());
        controller.requestCompletion();
        QTRY_VERIFY(popup->isVisible());
        auto second = std::make_unique<choscordb::SqlEditor>();
        second->resize(600, 400);
        second->show();
        second->activateWindow();
        controller.setEditor(second.get());
        second->setFocus();
        QTRY_VERIFY(second->hasFocus());
        QTest::keyClicks(second.get(), "sel");
        QTRY_VERIFY(popup->isVisible());
        QCOMPARE(popup.data(), completer->popup());
        QCOMPARE(popup->window(), second->window());
        owner.reset();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        QVERIFY(popup);
        QVERIFY(popup->isVisible());
        QCOMPARE(popup->window(), second->window());
        second.reset();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        QVERIFY(popup);
        QVERIFY(!popup->isVisible());
        QVERIFY(!popup->parentWidget());
        controller.setEditor(nullptr);
    }
    void embeddedSuggestionsNavigateWithoutMovingEditorCursor() {
        choscordb::SqlEditor editor;
        editor.resize(600, 400);
        editor.show();
        editor.activateWindow();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(choscordb::CompletionService(
            {{"zxalpha", "zxalpha", "table"}, {"zxalpine", "zxalpine", "table"}}));
        QTest::keyClicks(&editor, "zxa");
        auto* popup = controller.findChild<QCompleter*>()->popup();
        QTRY_VERIFY(popup->isVisible());
        QCOMPARE(popup->model()->rowCount(), 2);
        QTest::keyClick(editor.windowHandle(), Qt::Key_Down);
        QVERIFY(popup->isVisible());
        QCOMPARE(popup->currentIndex().row(), 1);
        QCOMPARE(editor.SendScintilla(QsciScintilla::SCI_GETCURRENTPOS), 3L);
        QTest::keyClick(editor.windowHandle(), Qt::Key_Return);
        QTRY_COMPARE(editor.text(), QString("zxalpine"));
    }
    void duplicateNamesShowTheirDistinctQualifiedPaths() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(choscordb::CompletionService(
            {{"users", R"("public"."users")", "table"}, {"users", R"("audit"."users")", "table"}}));
        editor.setText("us");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 2);
        QCoreApplication::processEvents();
        controller.requestCompletion();
        auto* completer = controller.findChild<QCompleter*>();
        QTRY_VERIFY(completer->popup()->isVisible());
        const auto first = completer->completionModel()->index(0, 0).data().toString();
        const auto second = completer->completionModel()->index(1, 0).data().toString();
        QVERIFY(first != second);
        QVERIFY(first.contains("audit") || second.contains("audit"));
        QVERIFY(first.contains("public") || second.contains("public"));
        auto* popup = completer->popup();
        QVERIFY(popup->viewport()->height() >= 2 * popup->sizeHintForRow(0));
    }
    void suggestionsFollowAThemeChange() {
        choscordb::SqlEditor editor;
        editor.show();
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(choscordb::CompletionService({{"users", "users", "table"}}));
        editor.setText("us");
        auto* popup = controller.findChild<QCompleter*>()->popup();
        const auto open = [&] {
            editor.setFocus();
            QTRY_VERIFY(editor.hasFocus());
            editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 2);
            QCoreApplication::processEvents();
            controller.requestCompletion();
            QTRY_VERIFY(popup->isVisible());
        };
        choscordb::design::ThemeManager theme;
        theme.installOn(qApp);
        theme.setMode(choscordb::design::ThemeMode::Light);
        open();
        const auto light = popup->palette().color(QPalette::Base);
        QTest::keyClick(popup, Qt::Key_Escape);
        theme.setMode(choscordb::design::ThemeMode::Dark);
        open();
        const auto dark = popup->palette().color(QPalette::Base);
        QVERIFY(dark.lightnessF() < light.lightnessF());
        theme.setMode(choscordb::design::ThemeMode::Light);
    }
    void suggestionsShowKindIconsInTheSharedPopoverLook() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(
            choscordb::CompletionService({{"users", R"("public"."users")", "table"}}));
        editor.setText("us");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 2);
        QCoreApplication::processEvents();
        controller.requestCompletion();
        auto* completer = controller.findChild<QCompleter*>();
        QTRY_VERIFY(completer->popup()->isVisible());
        const auto icon =
            completer->completionModel()->index(0, 0).data(Qt::DecorationRole).value<QIcon>();
        QVERIFY(!icon.isNull());
        QVERIFY(completer->popup()->graphicsEffect());
        QVERIFY(completer->popup()->styleSheet().contains("border-radius"));
    }
    void mainWindowUsesActiveNavigatorMetadata() {
        choscordb::MainWindow window;
        window.show();
        auto* action = window.findChild<QAction*>("completeSql");
        QVERIFY(action);
        auto* workspace = window.findChild<choscordb::QueryWorkspace*>();
        QSignalSpy connected(workspace, &choscordb::QueryWorkspace::connectionReady);
        workspace->connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 1);
        const auto id = connected.first().at(0).toULongLong();
        auto* adapter = workspace->adapter();
        int completed = 0, metadataRequests = 0;
        connect(
            adapter, &choscordb::EngineAdapter::eventReady, &window,
            [&](const choscordb::BridgeEvent& event) {
                const auto kind =
                    QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size()));
                if (kind == "query_finished")
                    ++completed;
                if (kind == "metadata")
                    ++metadataRequests;
            },
            Qt::DirectConnection);
        auto query = adapter->execute(id, "CREATE TABLE users (name TEXT)");
        QVERIFY(query);
        adapter->fetchPage(*query);
        QTRY_COMPARE(completed, 1);
        adapter->releaseQuery(*query);
        auto* model = window.findChild<choscordb::NavigatorModel*>();
        QVERIFY(model);
        auto root = model->index(0, 0);
        model->fetchMore(root);
        QTRY_COMPARE(model->index(0, 0, root).data(choscordb::NavigatorModel::KindRole).toString(),
                     QString("database"));
        auto schema = model->index(0, 0, root);
        model->fetchMore(schema);
        QTRY_COMPARE(
            model->index(0, 0, schema).data(choscordb::NavigatorModel::KindRole).toString(),
            QString("group"));
        auto tables = model->index(0, 0, schema);
        model->fetchMore(tables);
        QTRY_COMPARE(
            model->index(0, 0, tables).data(choscordb::NavigatorModel::KindRole).toString(),
            QString("table"));
        auto table = model->index(0, 0, tables);
        model->fetchMore(table);
        QTRY_COMPARE(model->index(0, 0, table).data(choscordb::NavigatorModel::KindRole).toString(),
                     QString("column"));
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        QCOMPARE(editor->connectionTarget(), std::optional<quint64>(id));
        editor->setText("ma");
        editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 2);
        QCoreApplication::processEvents();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        auto* controller = window.findChild<choscordb::EditorCompletionController*>();
        QVERIFY(controller);
        action->trigger();
        auto* completer = controller->findChild<QCompleter*>();
        QTRY_VERIFY(completer->popup()->isVisible());
        QCOMPARE(completer->completionModel()->rowCount(), 1);
        QVERIFY(completer->completionModel()->index(0, 0).data().toString().startsWith("main"));
        editor->setConnectionTarget(std::nullopt, {});
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        action->trigger();
        QTRY_COMPARE(completer->completionModel()->rowCount(), 0);
        QVERIFY(!completer->popup()->isVisible());
        QVERIFY(workspace->changeDocumentConnection(editor, id));
        const int beforeTyping = metadataRequests;
        editor->setText("SELECT users.na");
        editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 15);
        QCoreApplication::processEvents();
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        action->trigger();
        QTRY_VERIFY(completer->popup()->isVisible());
        QCOMPARE(completer->completionModel()->rowCount(), 1);
        QCOMPARE(completer->completionModel()->index(0, 0).data(Qt::UserRole).toString(),
                 QString("main.users.name"));
        QCOMPARE(metadataRequests, beforeTyping);
        workspace->connectSqlite(":memory:");
        QTRY_COMPARE(connected.count(), 2);
        QCOMPARE(editor->connectionTarget(), std::optional<quint64>(id));
        QVERIFY(workspace->changeDocumentConnection(editor, connected.last().at(0).toULongLong()));
        editor->setText("us");
        editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 2);
        QCoreApplication::processEvents();
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        action->trigger();
        QTRY_COMPARE(completer->completionModel()->rowCount(), 0);
        QVERIFY(!completer->popup()->isVisible());
        QVERIFY(workspace->changeDocumentConnection(editor, id));
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        action->trigger();
        QTRY_VERIFY(completer->popup()->isVisible());
        QVERIFY(completer->completionModel()->index(0, 0).data().toString().startsWith("users"));
        QVERIFY(window.grab().save("native-completion.png"));
        QVERIFY(completer->popup()->grab().save("native-completion-popup.png"));
        model->refresh(root);
        QVERIFY(!completer->popup()->isVisible());
        adapter->disconnectConnection(id);
        QTRY_COMPARE(model->rowCount(), 1);
    }
    void quotedCompletionReplacesQualifiedPrefixAndUndoesOnce() {
        choscordb::SqlEditor editor;
        editor.resize(700, 400);
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(
            choscordb::CompletionService({{"é name", "\"main\".\"é name\"", "table"}}));
        editor.setText("SELECT * FROM main.é");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS,
                             editor.SendScintilla(QsciScintilla::SCI_GETLENGTH));
        QCoreApplication::processEvents();
        controller.requestCompletion();
        auto* completer = controller.findChild<QCompleter*>();
        QTRY_VERIFY_WITH_TIMEOUT(completer->popup()->isVisible(), 2000);
        QCOMPARE(completer->completionModel()->rowCount(), 1);
        completer->popup()->setCurrentIndex(completer->completionModel()->index(0, 0));
        QTest::keyClick(completer->popup(), Qt::Key_Return);
        QTRY_COMPARE(editor.text(), QString("SELECT * FROM main.\"é name\""));
        editor.undo();
        QCOMPARE(editor.text(), QString("SELECT * FROM main.é"));
    }
    void missingColumnsLoadAndThenAppear() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        QSignalSpy loads(&controller, &choscordb::EditorCompletionController::loadsNeeded);
        choscordb::CompletionStructure structure;
        structure.relations = {{0, "users-id", false, {}}};
        QList<choscordb::CompletionCandidate> items = {{"users", R"("main"."users")", "table"}};
        controller.setCatalog(choscordb::CompletionService(items, false, structure));
        QTest::keyClicks(&editor, "UPDATE users u SET u.");
        QTRY_VERIFY(!loads.isEmpty());
        QTRY_COMPARE(loads.last().first().toStringList(), QStringList("users-id"));
        auto* popup = controller.findChild<QCompleter*>()->popup();
        structure.relations.first().loaded = true;
        items.append({"name", R"("main"."users"."name")", "column"});
        controller.setCatalog(choscordb::CompletionService(items, false, structure));
        QTRY_VERIFY(popup->isVisible());
        QCOMPARE(popup->model()->index(0, 0).data(Qt::UserRole).toString(), QString("u.name"));
        QTest::keyClick(&editor, Qt::Key_Escape);
        controller.setCatalog(choscordb::CompletionService(items, false, structure));
        QTest::qWait(150);
        QVERIFY(!popup->isVisible());
    }
    void severalCursorsDoNotOpenSuggestions() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        editor.setText("a\nb");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
        editor.addCursors(choscordb::SqlEditor::CursorCommand::Below);
        QTest::keyClicks(&editor, "sel");
        QTest::qWait(150);
        QVERIFY(!controller.findChild<QCompleter*>()->popup()->isVisible());
        QCOMPARE(editor.text(), QString("sela\nselb"));
    }
    void catalogRefreshKeepsTheRequestedCompletion() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        editor.setText("pick");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 4L);
        QCoreApplication::processEvents();
        controller.requestCompletion();
        controller.setCatalog(choscordb::CompletionService({{"pick_a", "SELECT 'a';", "snippet"}}));
        auto* completer = controller.findChild<QCompleter*>();
        QTRY_VERIFY(completer->popup()->isVisible());
        QVERIFY(completer->completionModel()->index(0, 0).data().toString().startsWith("pick_a"));
        controller.setCatalog(choscordb::CompletionService({{"pick_b", "SELECT 'b';", "snippet"}}));
        QTRY_VERIFY(
            completer->popup()->isVisible() &&
            completer->completionModel()->index(0, 0).data().toString().startsWith("pick_b"));
    }
    void lateCaretNotificationKeepsTheRequestedCompletion() {
        choscordb::SqlEditor editor;
        editor.show();
        editor.setFocus();
        QTRY_VERIFY(editor.hasFocus());
        choscordb::EditorCompletionController controller(choscordb::objectKindIcon);
        controller.setEditor(&editor);
        controller.setCatalog(choscordb::CompletionService({{"pick_a", "SELECT 'a';", "snippet"}}));
        editor.setText("pick");
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 4L);
        QCoreApplication::processEvents();
        auto* launch = controller.findChild<QTimer*>();
        QVERIFY(launch);
        connect(launch, &QTimer::timeout, &editor,
                [&editor] { emit editor.cursorPositionChanged(0, 4); });
        controller.requestCompletion();
        auto* completer = controller.findChild<QCompleter*>();
        QTRY_VERIFY(completer->popup()->isVisible());
        editor.SendScintilla(QsciScintilla::SCI_GOTOPOS, 2L);
        QTRY_VERIFY(!completer->popup()->isVisible());
    }
};
QTEST_MAIN(EditorCompletionTest)
#include "editor_completion_test.moc"
