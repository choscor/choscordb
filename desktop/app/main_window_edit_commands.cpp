#include "app/editor_preferences.h"
#include "app/main_window.h"
#include "app/object_explorer.h"
#include "app/object_structure_mode.h"
#include "app/query_workspace.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractButton>
#include <QAction>
#include <QApplication>
#include <QLineEdit>
#include <QMenu>
#include <QMenuBar>
#include <QTabWidget>
#include <QTableView>
#include <Qsci/qsciscintilla.h>

namespace choscordb {
namespace {
using GridCommand = QueryWorkspace::GridCommand;
QWidget* textWidget(QWidget* target, const char* method) {
    if (!target)
        return nullptr;
    if (target->metaObject()->indexOfMethod((QByteArray(method) + "()").constData()) >= 0)
        return target;
    return target->findChild<QLineEdit*>(QString(), Qt::FindDirectChildrenOnly);
}
bool readOnly(const QWidget* widget) {
    if (const auto* sql = qobject_cast<const QsciScintilla*>(widget))
        return sql->isReadOnly();
    return widget->property("readOnly").toBool();
}
}
QWidget* MainWindow::editTarget() const {
    QWidget* target = editTarget_;
    if (target && target->isVisible() && !qobject_cast<QAbstractButton*>(target))
        return target;
    if (auto* editor = currentEditor())
        return editor;
    const auto* results = documentTabShown() ? currentGridWorkspace() : nullptr;
    return results ? results->gridView() : nullptr;
}
QueryWorkspace* MainWindow::targetGrid(const QWidget* target) const {
    auto* results = documentTabShown() ? currentGridWorkspace() : nullptr;
    return results && target && target == results->gridView() ? results : nullptr;
}
ObjectStructureMode* MainWindow::targetStructure(const QWidget* target) const {
    const auto* object = documentTabShown() ? currentObject() : nullptr;
    auto* structure = object ? object->structureMode() : nullptr;
    return structure && structure->accepts(target) ? structure : nullptr;
}
void MainWindow::addEditCommands() {
    connect(qApp, &QApplication::focusChanged, this, [this](QWidget*, QWidget* now) {
        if (now && !qobject_cast<QMenuBar*>(now) && !qobject_cast<QMenu*>(now))
            editTarget_ = now;
    });
    struct EditCommand {
        const char* id;
        QString text;
        QKeySequence::StandardKey key;
        const char* method;
        bool changes;
        std::optional<GridCommand> grid;
    };
    const QList<EditCommand> commands = {
        {"undo", tr("Undo"), QKeySequence::Undo, "undo", true, GridCommand::Undo},
        {"redo", tr("Redo"), QKeySequence::Redo, "redo", true, GridCommand::Redo},
        {"cut", tr("Cut"), QKeySequence::Cut, "cut", true, {}},
        {"copy", tr("Copy"), QKeySequence::Copy, "copy", false, GridCommand::Copy},
        {"paste", tr("Paste"), QKeySequence::Paste, "paste", true, GridCommand::PasteCells},
        {"select_all", tr("Select all"), QKeySequence::SelectAll, "selectAll", false, {}},
    };
    for (const auto& command : commands) {
        auto* action = addCommand(command.id, command.text, command.key);
        const auto receiver = [this, command]() -> QWidget* {
            auto* widget = textWidget(editTarget(), command.method);
            return widget && widget->isEnabled() && !(command.changes && readOnly(widget))
                       ? widget
                       : nullptr;
        };
        editCommands_.append({action, [this, command, receiver] {
                                  const auto* grid = targetGrid(editTarget());
                                  if (grid && command.grid)
                                      return grid->gridCommandEnabled(*command.grid);
                                  if (receiver())
                                      return true;
                                  const auto* structure = targetStructure(editTarget());
                                  const bool redo = command.grid == GridCommand::Redo;
                                  return structure && (redo || command.grid == GridCommand::Undo) &&
                                         structure->canStep(redo);
                              }});
        connect(action, &QAction::triggered, this, [this, command, receiver] {
            if (auto* grid = targetGrid(editTarget()); grid && command.grid)
                grid->runGridCommand(*command.grid);
            else if (auto* widget = receiver())
                QMetaObject::invokeMethod(widget, command.method, Qt::DirectConnection);
            else if (auto* structure = targetStructure(editTarget());
                     structure &&
                     (command.grid == GridCommand::Undo || command.grid == GridCommand::Redo))
                structure->step(command.grid == GridCommand::Redo);
        });
    }
}
void MainWindow::addSearchCommands() {
    const auto add = [this](const QString& id, const QString& text, const QKeySequence& shortcut,
                            auto method) {
        auto* action = addCommand(id, text, shortcut);
        connect(action, &QAction::triggered, this, [this, method] {
            if (editors_->isEnabled() && currentEditor())
                (search_->*method)();
        });
    };
    auto* find = addCommand("find", tr("Find…"), QKeySequence::Find);
    connect(find, &QAction::triggered, this, [this] {
        auto* results = documentTabShown() ? currentGridWorkspace() : nullptr;
        if (results && (!currentEditor() || targetGrid(editTarget())))
            results->focusFilter();
        else if (editors_->isEnabled() && currentEditor())
            search_->showFind();
    });
    add("replace", tr("Replace…"), replaceShortcut(), &SearchPanel::showReplace);
    add("find_next", tr("Find next"), QKeySequence::FindNext, &SearchPanel::findNext);
    add("find_previous", tr("Find previous"), QKeySequence::FindPrevious,
        &SearchPanel::findPrevious);
}
QKeySequence MainWindow::replaceShortcut() {
#ifdef Q_OS_MACOS
    return QKeySequence("Ctrl+Alt+F");
#else
    return QKeySequence("Ctrl+H");
#endif
}
}
