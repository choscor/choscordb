#include "app/editor_preferences.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QTabWidget>

namespace choscordb {
void MainWindow::addQueryCommands() {
    connect(addCommand("run_sql_file", tr("Run SQL file…"),
                       QKeySequence(Qt::CTRL | Qt::ALT | Qt::Key_O), "runSqlFile"),
            &QAction::triggered, this, [this] { workspace_->runSqlFile(currentConnection()); });
    const auto sqlCommand = [this](const QString& id, const QString& text,
                                   const QKeySequence& shortcut, auto handler) {
        connect(addCommand(id, text, shortcut), &QAction::triggered, this, [this, handler] {
            if (editors_->isEnabled() && currentEditor())
                handler();
        });
    };
#ifdef Q_OS_MACOS
    const QKeySequence completeKey(Qt::ALT | Qt::Key_Escape);
#else
    const QKeySequence completeKey(Qt::CTRL | Qt::Key_Space);
#endif
    connect(addCommand("complete", tr("Complete SQL"), completeKey, "completeSql", false),
            &QAction::triggered, this, [this] {
                if (editors_->isEnabled() && currentEditor())
                    completion_->requestCompletion();
            });
    const auto format = [this](bool minify) {
        const auto& value = preferences_->preferences();
        workspace_->formatSql(minify, value.formatIndent, value.formatUppercaseKeywords);
    };
    sqlCommand("format_sql", tr("Format SQL"), QKeySequence(Qt::CTRL | Qt::Key_I),
               [format] { format(false); });
    sqlCommand("minify_sql", tr("Minify SQL"), QKeySequence(Qt::CTRL | Qt::SHIFT | Qt::Key_I),
               [format] { format(true); });
    sqlCommand("toggle_line_comment", tr("Toggle line comment"),
               QKeySequence(Qt::CTRL | Qt::Key_Slash),
               [this] { workspace_->toggleSqlComment(false); });
    sqlCommand("toggle_block_comment", tr("Toggle block comment"),
               QKeySequence(Qt::CTRL | Qt::ALT | Qt::Key_Slash),
               [this] { workspace_->toggleSqlComment(true); });
    const auto cursorCommand = [this, sqlCommand](const QString& id, const QString& text,
                                                  const QKeySequence& shortcut,
                                                  SqlEditor::CursorCommand command) {
        sqlCommand(id, text, shortcut, [this, command] { currentEditor()->addCursors(command); });
    };
    cursorCommand("select_next_occurrence", tr("Select next occurrence"),
                  QKeySequence(Qt::CTRL | Qt::SHIFT | Qt::Key_D),
                  SqlEditor::CursorCommand::NextOccurrence);
    cursorCommand("select_all_occurrences", tr("Select all occurrences"),
                  QKeySequence(Qt::CTRL | Qt::SHIFT | Qt::Key_A),
                  SqlEditor::CursorCommand::AllOccurrences);
    cursorCommand("add_cursor_above", tr("Add cursor above"),
                  QKeySequence(Qt::CTRL | Qt::ALT | Qt::Key_Up), SqlEditor::CursorCommand::Above);
    cursorCommand("add_cursor_below", tr("Add cursor below"),
                  QKeySequence(Qt::CTRL | Qt::ALT | Qt::Key_Down), SqlEditor::CursorCommand::Below);
    sqlCommand("switch_database", tr("Switch database…"), QKeySequence(Qt::CTRL | Qt::Key_K),
               [this] { requestDatabases(false); });
}
void MainWindow::addDatabaseCommands() {
    connect(addMenuItem("editConnection", tr("Edit connection…")), &QAction::triggered, this,
            [this] {
                const auto connection = currentConnection();
                if (!connection || !allowDocumentChange())
                    return;
                if (const auto profile = workspace_->profileIdForConnection(*connection);
                    !profile.isEmpty())
                    workspace_->manageSavedProfile(profile, "edit");
            });
    connect(
        addMenuItem("disconnectConnection", tr("Disconnect")), &QAction::triggered, this, [this] {
            if (const auto connection = currentConnection(); connection && allowDocumentChange())
                workspace_->disconnectConnection(*connection);
        });
    connect(addCommand("search_data", tr("Search data…"),
                       QKeySequence(Qt::CTRL | Qt::SHIFT | Qt::Key_F), "searchData"),
            &QAction::triggered, this, [this] {
                if (const auto connection = currentConnection(); connection)
                    searchData(*connection, {});
                else
                    reportNotice(tr("Connect to a database to search its data."));
            });
    connect(addCommand("manage_databases", tr("Manage databases…")), &QAction::triggered, this,
            [this] { requestDatabases(true); });
    addCommand("refresh", tr("Refresh sidebar"), QKeySequence(Qt::Key_F5), "refreshSidebar");
    for (const bool restore : {false, true})
        connect(addCommand(restore ? "restore_database" : "backup_database",
                           restore ? tr("Restore database…") : tr("Back up database…"), {},
                           restore ? "restoreDatabase" : "backupDatabase"),
                &QAction::triggered, this,
                [this, restore] { workspace_->backupDatabase(currentConnection(), restore); });
}
}
