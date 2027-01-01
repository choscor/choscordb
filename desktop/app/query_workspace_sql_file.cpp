#include "app/query_workspace.h"
#include "widgets/backup_dialog/backup_dialog.h"
#include "widgets/migration_dialog/migration_dialog.h"
#include "widgets/sql_file_dialog/sql_file_dialog.h"
#include <QPushButton>

namespace choscordb {
void QueryWorkspace::runSqlFile(std::optional<quint64> connection) {
    if (!connection || !connectionAvailable(*connection)) {
        reportBlocked(tr("Connect to a database to run a SQL file."));
        return;
    }
    const auto source = connectionSource(*connection);
    auto* dialog = new SqlFileDialog(adapter_,
                                     {*connection, driverForConnection(*connection),
                                      connectionSqlModes_.value(*connection),
                                      connectionTags_.value(*connection).safety,
                                      source ? source->name : driverForConnection(*connection)},
                                     widgets_.dialogParent);
    connect(dialog, &SqlFileDialog::sqlFileEnded, this, &QueryWorkspace::objectsChanged);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->open();
}
void QueryWorkspace::backupDatabase(std::optional<quint64> connection, bool restore) {
    if (!connection || !connectionAvailable(*connection)) {
        reportBlocked(restore ? tr("Connect to a database to restore a backup.")
                              : tr("Connect to a database to back it up."));
        return;
    }
    const auto source = connectionSource(*connection);
    auto* dialog = new BackupDialog(
        adapter_,
        {*connection, driverForConnection(*connection), connectionTags_.value(*connection).safety,
         source ? source->name : driverForConnection(*connection), restore, backupToolFolder_},
        widgets_.dialogParent);
    connect(dialog, &BackupDialog::toolFolderChosen, this,
            [this](const QString& folder) { backupToolFolder_ = folder; });
    connect(dialog, &BackupDialog::restoreEnded, this, &QueryWorkspace::objectsChanged);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->open();
}
void QueryWorkspace::copyTables(quint64 connection, const QList<TableExportObject>& tables) {
    if (tables.isEmpty()) {
        reportBlocked(tr("The sidebar shows nothing to copy here. Expand the list first."));
        return;
    }
    QList<MigrationTarget> targets;
    for (const auto& live : liveConnections_)
        if (live.id != connection && connectionAvailable(live.id))
            targets.append({live.id, live.label, driverForConnection(live.id),
                            connectionTags_.value(live.id).safety});
    if (targets.isEmpty()) {
        reportBlocked(tr("Connect to a second database to copy data into it."));
        return;
    }
    auto* dialog =
        new MigrationDialog(adapter_,
                            {connection, liveConnectionLabel(connection).value_or(QString{}),
                             driverForConnection(connection), tables},
                            targets, widgets_.dialogParent);
    connect(dialog, &MigrationDialog::tablesCopied, this, &QueryWorkspace::objectsChanged);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->open();
}
void QueryWorkspace::stepResultPage(bool next) {
    if (auto* button = next ? widgets_.nextPage : widgets_.previousPage)
        button->click();
}
bool QueryWorkspace::canStepPage(bool next) const {
    const auto* button = next ? widgets_.nextPage : widgets_.previousPage;
    return button && button->isEnabled();
}
bool QueryWorkspace::canExport() const {
    return widgets_.exportResult && widgets_.exportResult->isEnabled();
}
void QueryWorkspace::exportResult() {
    if (widgets_.exportResult)
        widgets_.exportResult->click();
}
}
