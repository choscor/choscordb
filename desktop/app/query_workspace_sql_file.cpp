#include "app/query_workspace.h"
#include "widgets/backup_dialog/backup_dialog.h"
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
         source ? source->name : driverForConnection(*connection), restore},
        widgets_.dialogParent);
    connect(dialog, &BackupDialog::restoreEnded, this, &QueryWorkspace::databaseRestored);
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
