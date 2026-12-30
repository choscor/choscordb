#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QActionGroup>
#include <QMenu>

namespace choscordb {
namespace {
quint64 position(SqlEditor* editor, int message) {
    return static_cast<quint64>(editor->SendScintilla(message));
}
}

void QueryWorkspace::applySqlEdit(SqlEditor* editor, const SqlTextEdit& edit) {
    if (!edit.valid) {
        reportBlocked(edit.error);
        return;
    }
    const auto bytes = edit.text.toUtf8();
    const auto end = edit.start + static_cast<quint64>(bytes.size());
    editor->SendScintilla(QsciScintilla::SCI_BEGINUNDOACTION);
    editor->SendScintilla(QsciScintilla::SCI_SETTARGETRANGE, static_cast<uintptr_t>(edit.start),
                          static_cast<long>(edit.end));
    editor->SendScintilla(QsciScintilla::SCI_REPLACETARGET, static_cast<long>(bytes.size()),
                          bytes.constData());
    editor->SendScintilla(QsciScintilla::SCI_ENDUNDOACTION);
    editor->SendScintilla(QsciScintilla::SCI_SETSEL, static_cast<uintptr_t>(edit.start),
                          static_cast<long>(end));
}

void QueryWorkspace::formatSql(bool minify, quint8 indent, bool uppercaseKeywords) {
    auto* editor = widgets_.currentEditor();
    if (!editor || editor->isReadOnly())
        return;
    const auto connection = selectedConnection().value_or(0);
    applySqlEdit(editor, EngineAdapter::formatSql(
                             editor->text(), position(editor, QsciScintilla::SCI_GETCURRENTPOS),
                             position(editor, QsciScintilla::SCI_GETSELECTIONSTART),
                             position(editor, QsciScintilla::SCI_GETSELECTIONEND),
                             driverForConnection(connection), connectionSqlModes_.value(connection),
                             indent, uppercaseKeywords, minify));
}

void QueryWorkspace::setupRowLimit() {
    if (!widgets_.rowLimit)
        return;
    auto* limits = new QActionGroup(widgets_.rowLimit);
    for (const auto choice : EngineAdapter::rowLimitChoices()) {
        auto* action =
            widgets_.rowLimit->addAction(choice == 0 ? tr("No limit") : tr("%L1 rows").arg(choice));
        action->setData(choice);
        action->setCheckable(true);
        limits->addAction(action);
    }
    connect(limits, &QActionGroup::triggered, this, [this](const QAction* action) {
        const auto connection = selectedConnection();
        if (!connection)
            return;
        const auto limit = action->data().toUInt();
        connectionRowLimits_.insert(*connection, limit);
        syncRowLimit();
        const auto profile = connectionProfiles_.value(*connection);
        if (profile.isEmpty())
            return;
        rowLimitToken_ = nextRequestToken();
        adapter_->setProfileRowLimit(profile, limit, rowLimitToken_);
    });
    connect(adapter_, &EngineAdapter::profileFailed, this,
            [this](quint64 token, const QString& error) {
                if (token == rowLimitToken_)
                    reportFailure(tr("Could not save the row limit"), error, RecoveryHint::Retry);
            });
    syncRowLimit();
}

void QueryWorkspace::syncRowLimit() {
    if (!widgets_.rowLimit)
        return;
    const auto connection = selectedConnection();
    widgets_.rowLimit->menuAction()->setEnabled(connection.has_value());
    const auto limit = connection ? connectionRowLimits_.value(*connection) : quint32(0);
    for (auto* action : widgets_.rowLimit->actions())
        if (action->data().toUInt() == limit) {
            action->setChecked(true);
            widgets_.rowLimit->setTitle(tr("Row limit: %1").arg(action->text()));
        }
}

void QueryWorkspace::toggleSqlComment(bool block) {
    auto* editor = widgets_.currentEditor();
    if (!editor || editor->isReadOnly())
        return;
    applySqlEdit(editor, EngineAdapter::toggleSqlComment(
                             editor->text(), position(editor, QsciScintilla::SCI_GETSELECTIONSTART),
                             position(editor, QsciScintilla::SCI_GETSELECTIONEND), block,
                             driverForConnection(editor->connectionTarget().value_or(0))));
}
}
