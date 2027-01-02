#include "app/main_window.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "confirmation_checks.h"
#include "menu_actions.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include <QContextMenuEvent>
#include <QDropEvent>
#include <QLineEdit>
#include <QMimeData>
#include <QPushButton>
#include <QSemaphore>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <memory>

using namespace choscordb;

namespace {
struct Desk {
    explicit Desk(const QString& path) : window(nullptr, path) {
        window.show();
        adapter = window.findChild<QueryWorkspace*>()->adapter();
        tree = window.findChild<ConnectionTree*>("savedConnections");
    }
    void save(const QString& name) const {
        SavedProfile profile;
        profile.id = name.toLower();
        profile.name = name;
        profile.path = ":memory:";
        adapter->saveProfile(profile, 7000);
    }
    QTreeWidgetItem* folder(const QString& name) const {
        const auto found = tree->findItems(name, Qt::MatchExactly);
        return found.isEmpty() ? nullptr : found.first();
    }
    QMenu* menuFor(const QTreeWidgetItem* item, const char* name) const {
        const auto position = tree->visualItemRect(item).center();
        QContextMenuEvent event(QContextMenuEvent::Mouse, position,
                                tree->viewport()->mapToGlobal(position));
        QApplication::sendEvent(tree->viewport(), &event);
        return window.findChild<QMenu*>(name);
    }
    TextPromptDialog* answer(const QString& name) const {
        auto* dialog = window.findChild<TextPromptDialog*>("connectionFolderPrompt");
        if (dialog) {
            auto* field = dialog->findChild<QLineEdit*>();
            field->setText(name);
            QTest::keyClick(field, Qt::Key_Return);
        }
        return dialog;
    }
    void drop(const QString& profile, const QPointF& position) const {
        QMimeData mime;
        mime.setData("application/x-choscordb-connection", profile.toUtf8());
        const auto actions = Qt::MoveAction | Qt::CopyAction;
        QDragEnterEvent enter(position, actions, &mime, Qt::LeftButton, Qt::NoModifier);
        QApplication::sendEvent(tree->viewport(), &enter);
        QDragMoveEvent move(position, actions, &mime, Qt::LeftButton, Qt::NoModifier);
        QApplication::sendEvent(tree->viewport(), &move);
        QDropEvent dropped(position, actions, &mime, Qt::LeftButton, Qt::NoModifier);
        QApplication::sendEvent(tree->viewport(), &dropped);
    }
    MainWindow window;
    EngineAdapter* adapter = nullptr;
    ConnectionTree* tree = nullptr;
};
}

class ConnectionFoldersTest final : public QObject {
    Q_OBJECT
    std::unique_ptr<QTemporaryDir> storage_;
    QString path() const { return storage_->filePath("settings.sqlite"); }

  private slots:
    void init() { storage_ = std::make_unique<QTemporaryDir>(); }

    void aConnectionMovesIntoANewFolderFromItsMenu() {
        Desk desk(path());
        desk.save("Alpha");
        desk.save("Beta");
        QTRY_COMPARE(desk.tree->count(), 2);
        auto* menu = desk.menuFor(desk.tree->connectionItem("beta"), "savedConnectionMenu");
        QVERIFY(menu);
        auto* create = menuAction(menu, "moveToNewFolder");
        QVERIFY(create);
        create->trigger();
        menu->close();
        QVERIFY(desk.answer("Work"));
        QTRY_VERIFY(desk.folder("Work"));
        QCOMPARE(desk.tree->connectionItem("beta")->parent(), desk.folder("Work"));
        QCOMPARE(desk.tree->connectionItem("alpha")->parent(), nullptr);
        QCOMPARE(desk.tree->connectionItem(0)->text(0), QString("Beta"));
    }

    void aFolderNameMustBeUnique() {
        Desk desk(path());
        desk.adapter->saveProfileFolder({}, "Work", {}, 7100);
        QTRY_COMPARE(desk.tree->topLevelItemCount(), 0);
        desk.save("Alpha");
        QTRY_VERIFY(desk.folder("Work"));
        desk.window.findChild<QAction*>("newFolder")->trigger();
        const QPointer<TextPromptDialog> dialog = desk.answer("work");
        QVERIFY(dialog);
        QTRY_VERIFY(!dialog->findChild<QLineEdit*>()->accessibleDescription().isEmpty());
        QVERIFY(dialog->isVisible());
        QVERIFY(desk.answer("Home"));
        QTRY_VERIFY(desk.folder("Home"));
        QTRY_VERIFY(!dialog);
    }

    void aPromptThatSavesCannotBeEditedOrDismissed() {
        QSemaphore saving;
        TextPromptDialog prompt(
            {"busyPrompt", "New folder", "Name the folder.", "Name", "Work", "Create"},
            [&saving](const QString&) {
                saving.acquire();
                return QStringLiteral("This name is in use.");
            });
        prompt.show();
        auto* field = prompt.findChild<QLineEdit*>();
        auto* cancel = prompt.findChild<QPushButton*>("busyPromptCancel");
        QTest::keyClick(field, Qt::Key_Return);
        const bool locked = !field->isEnabled() && !cancel->isEnabled();
        QTest::keyClick(&prompt, Qt::Key_Escape);
        prompt.close();
        const bool stayed = prompt.isVisible();
        saving.release();
        QTRY_VERIFY(!field->accessibleDescription().isEmpty());
        QVERIFY(locked);
        QVERIFY(stayed);
        QVERIFY(field->isEnabled() && cancel->isEnabled());
        QTRY_COMPARE(prompt.focusWidget(), field);
        QTest::keyClick(&prompt, Qt::Key_Escape);
        QVERIFY(!prompt.isVisible());
    }

    void draggingMovesAConnectionInAndOut() {
        Desk desk(path());
        desk.save("Alpha");
        desk.save("Beta");
        desk.window.findChild<QAction*>("newFolder")->trigger();
        QVERIFY(desk.answer("Work"));
        QTRY_VERIFY(desk.folder("Work"));
        QTRY_COMPARE(desk.tree->count(), 2);
        desk.drop("alpha", desk.tree->visualItemRect(desk.folder("Work")).center());
        QTRY_VERIFY(desk.tree->connectionItem("alpha")->parent());
        desk.drop("alpha", desk.tree->visualItemRect(desk.tree->connectionItem("beta")).center());
        QTRY_VERIFY(!desk.tree->connectionItem("alpha")->parent());
    }

    void aCollapsedFolderStaysCollapsedAfterARestart() {
        {
            Desk desk(path());
            desk.save("Alpha");
            QTRY_COMPARE(desk.tree->count(), 1);
            desk.adapter->saveProfileFolder({}, "Work", "alpha", 7200);
            QTRY_VERIFY(desk.folder("Work"));
            const auto expanded = desk.tree->height();
            QVERIFY(desk.folder("Work")->isExpanded());
            desk.tree->setFocus();
            desk.tree->setCurrentItem(desk.folder("Work"), 0, QItemSelectionModel::NoUpdate);
            QTest::keyClick(desk.tree, Qt::Key_Space);
            QVERIFY(!desk.folder("Work")->isExpanded());
            QTRY_VERIFY(desk.tree->height() < expanded);
        }
        Desk desk(path());
        QTRY_VERIFY(desk.folder("Work"));
        QVERIFY(!desk.folder("Work")->isExpanded());
        QCOMPARE(desk.tree->count(), 1);
    }

    void deletingAFolderKeepsItsConnections() {
        Desk desk(path());
        desk.save("Alpha");
        QTRY_COMPARE(desk.tree->count(), 1);
        desk.adapter->saveProfileFolder({}, "Work", "alpha", 7300);
        QTRY_VERIFY(desk.folder("Work"));
        auto* menu = desk.menuFor(desk.folder("Work"), "connectionFolderMenu");
        QVERIFY(menu);
        const auto prompt = confirmNextPrompt();
        menuAction(menu, "deleteConnectionFolder")->trigger();
        menu->close();
        QVERIFY(prompt.text().contains("Work"));
        QTRY_VERIFY(!desk.folder("Work"));
        QCOMPARE(desk.tree->count(), 1);
        QVERIFY(!desk.tree->connectionItem("alpha")->parent());
        auto* undo = desk.window.findChild<QPushButton*>("toastAction");
        QTRY_VERIFY(undo->isVisible());
        undo->click();
        QTRY_VERIFY(desk.folder("Work"));
        QTRY_COMPARE(desk.tree->connectionItem("alpha")->parent(), desk.folder("Work"));
    }

    void aDoubleClickConnectsOnce() {
        Desk desk(path());
        desk.save("Alpha");
        QTRY_COMPARE(desk.tree->count(), 1);
        auto* workspace = desk.window.findChild<QueryWorkspace*>();
        QSignalSpy connected(workspace, &QueryWorkspace::connectionReady);
        auto* start = desk.window.findChild<QPushButton*>("startAction");
        QVERIFY(start && start->isVisible());
        QCOMPARE(start->text(), QString("New connection…"));
        const auto place = desk.tree->visualItemRect(desk.tree->connectionItem("alpha")).center();
        QTest::mouseClick(desk.tree->viewport(), Qt::LeftButton, {}, place);
        QTest::mouseDClick(desk.tree->viewport(), Qt::LeftButton, {}, place);
        QTRY_COMPARE(connected.count(), 1);
        QTRY_VERIFY(desk.tree->connectionItem("alpha")->isSelected());
        QCOMPARE(workspace->liveConnections().size(), 1);
        QCOMPARE(start->text(), QString("New query"));
    }
    void theSecondClickOfADoubleClickKeepsTheConnectionShown() {
        Desk desk(path());
        desk.save("Alpha");
        QTRY_COMPARE(desk.tree->count(), 1);
        auto* workspace = desk.window.findChild<QueryWorkspace*>();
        QSignalSpy connected(workspace, &QueryWorkspace::connectionReady);
        auto* target = desk.tree->viewport();
        const auto place = desk.tree->visualItemRect(desk.tree->connectionItem("alpha")).center();
        const auto send = [target, place](QEvent::Type type, Qt::MouseButtons held) {
            QMouseEvent event(type, place, target->mapToGlobal(place), Qt::LeftButton, held, {});
            QApplication::sendEvent(target, &event);
        };
        send(QEvent::MouseButtonPress, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, {});
        send(QEvent::MouseButtonDblClick, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, {});
        QTRY_COMPARE(connected.count(), 1);
        QVERIFY(desk.tree->connectionItem("alpha")->isSelected());
        QEvent left(QEvent::Leave);
        QApplication::sendEvent(desk.tree, &left);
        send(QEvent::MouseButtonDblClick, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, {});
        QTRY_VERIFY(!desk.tree->connectionItem("alpha")->isSelected());
    }
};

QTEST_MAIN(ConnectionFoldersTest)
#include "connection_folders_test.moc"
