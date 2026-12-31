#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "screens/screen_catalog.h"
#include "widgets/backup_dialog/backup_dialog.h"
#include "widgets/connection_import_dialog/connection_import_dialog.h"
#include "widgets/database_action_dialog/database_action_dialog.h"
#include "widgets/migration_dialog/migration_dialog.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/profile_dialog/ssh_host_key_dialog.h"
#include "widgets/query_parameters_dialog/query_parameters_dialog.h"
#include "widgets/sql_file_dialog/sql_file_dialog.h"
#include "widgets/structure_editor_dialog/structure_editor_dialog.h"
#include "widgets/table_export_dialog/table_export_dialog.h"
#include "widgets/table_import_dialog/table_import_dialog.h"
#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include "widgets/value_detail_dialog/value_detail_dialog.h"
#include <QCheckBox>
#include <QDir>
#include <QFile>
#include <QLineEdit>
#include <QMessageBox>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>

namespace choscordb::test {
namespace {
QString openByCommand(ScreenStage& stage, const QString& command) {
    if (auto error = stage.trigger(command); !error.isEmpty())
        return error;
    return stage.adoptDialog();
}

Screen settings(const QString& name, int page) {
    return {name, [page](ScreenStage& stage) -> QString {
                if (auto error = openByCommand(stage, "preferences"); !error.isEmpty())
                    return error;
                auto* apply = stage.find<QPushButton>("preferencesApply");
                if (!waitUntil([apply] { return apply->isEnabled(); }))
                    return "The settings did not load";
                auto* command = stage.find<QLineEdit>("assistantCommand");
                command->setText("claude mcp add --scope user choscordb -- choscordb --assistant");
                command->setCursorPosition(0);
                stage.find<QTabWidget>("preferencesSections")->setCurrentIndex(page);
                return {};
            }};
}

QString openConnection(ScreenStage& stage, const QString& driver, const QString& tab) {
    if (auto error = openByCommand(stage, "newConnection"); !error.isEmpty())
        return error;
    for (const auto& button : {driver, tab})
        if (auto error = stage.press(button); !error.isEmpty())
            return error;
    return {};
}

Screen connection(const QString& name, const QString& driver, const QString& tab) {
    return {name, [driver, tab](ScreenStage& stage) { return openConnection(stage, driver, tab); }};
}

QString openTableImport(ScreenStage& stage) {
    QFile file("customers.csv");
    if (!file.open(QIODevice::WriteOnly) ||
        file.write("id,name,email\n6,Ada Byron,ada@acme.test\n7,Alan Turing,\n") < 0)
        return "The sample file was not written";
    file.close();
    TableImportRequest request;
    request.driver = "sqlite";
    request.objectId = R"(["main","customers"])";
    if (auto error =
            stage.showDialog(new TableImportDialog(stage.workspace().adapter(), stage.connection(),
                                                   request, "main.customers", &stage.window()));
        !error.isEmpty())
        return error;
    stage.find<QLineEdit>("tableImportPath")->setText("customers.csv");
    auto* preview = stage.find<QTableView>("tableImportPreview");
    return waitUntil([preview] { return preview->model()->rowCount() == 2; })
               ? QString()
               : QString("The file preview did not load");
}

QString openConnectionImport(ScreenStage& stage) {
    QFile file("data-sources.json");
    if (!file.open(QIODevice::WriteOnly) || file.write(R"({"connections": {
        "a": {"provider": "postgresql", "driver": "postgres-jdbc", "name": "Orders",
          "folder": "Shop", "configuration": {"host": "db.acme.test", "port": "5432",
          "database": "orders", "user": "ada", "password": "example"}},
        "b": {"provider": "mysql", "driver": "mysql8", "name": "Billing",
          "configuration": {"host": "billing.acme.test", "port": "3306", "user": "ada"}},
        "c": {"provider": "snowflake", "driver": "snowflake_jdbc", "name": "Warehouse"}}})") < 0)
        return "The sample file was not written";
    file.close();
    const auto home = qgetenv("HOME");
    qputenv("HOME", QDir::currentPath().toUtf8());
    auto* dialog = new ConnectionImportDialog(stage.workspace().adapter(), &stage.window());
    qputenv("HOME", home);
    if (auto error = stage.showDialog(dialog); !error.isEmpty())
        return error;
    stage.find<QLineEdit>("connectionImportPath")->setText("data-sources.json");
    auto* rows = stage.find<QTableView>("connectionImportRows");
    return waitUntil([rows] { return rows->model()->rowCount() == 3; })
               ? QString()
               : QString("The connections did not load");
}

QString openStructureEditor(ScreenStage& stage) {
    StructureTable table;
    table.driver = "sqlite";
    table.existing = false;
    table.parentKind = "schema";
    table.parentQualified = "main";
    return stage.showDialog(new StructureEditorDialog(
        stage.workspace().adapter(), stage.connection(), table, "main", &stage.window()));
}

QString openDataSearch(ScreenStage& stage) {
    if (auto error = openByCommand(stage, "searchData"); !error.isEmpty())
        return error;
    stage.find<QLineEdit>("dataSearchText")->setText("acme.test");
    if (auto error = stage.press("dataSearchStart"); !error.isEmpty())
        return error;
    auto* start = stage.find<QPushButton>("dataSearchStart");
    if (!waitUntil([start] { return start->isEnabled(); }))
        return "The search did not end";
    stage.find<QTableView>("dataSearchMatches")->selectRow(0);
    return {};
}

QString openHostKeys(ScreenStage& stage) {
    SshHostKeyCandidate candidate;
    candidate.originalHost = "jump.example";
    candidate.hostname = "192.0.2.7";
    candidate.port = 2207;
    candidate.keyType = "ssh-ed25519";
    candidate.sha256 = "SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDE01";
    return stage.showDialog(
        new SshHostKeyDialog({candidate}, "/home/ada/.ssh/known_hosts", &stage.window()));
}

QString openValueDetail(ScreenStage& stage) {
    auto* dialog = new ValueDetailDialog(stage.workspace().adapter(), &stage.window());
    if (auto error = dialog->openInlineValue(R"({"plan":"Pro","seats":12})", "json", false);
        !error.isEmpty())
        return error;
    dialog->show();
    return stage.showDialog(dialog);
}

QString openPrompt(ScreenStage& stage) {
    return stage.showDialog(new TextPromptDialog(
        {"savedKeywordPrompt", "Set keyword", "Type the keyword in the editor to insert the query.",
         "Keyword", "newest", "Set keyword"},
        [](const QString&) { return QString(); }, &stage.window()));
}

QString openQueryParameters(ScreenStage& stage) {
    return stage.showDialog(new QueryParametersDialog(
        {{"city", "text", "Da Nang"}, {"rows", "number", "10"}, {"note", "null", {}}}, "Run",
        [](const QList<QueryParameter>&) { return ParameterizedSql{}; }, &stage.window()));
}

QString openConfirmation(ScreenStage& stage) {
    auto* dialog = new ConfirmationDialog(QMessageBox::Warning, "Discard changes?",
                                          "The changes in this dialog are not saved.",
                                          QMessageBox::Cancel, &stage.window());
    dialog->addActionButton("Discard changes", ConfirmationDialog::Consequence::Destructive);
    return stage.showDialog(dialog);
}
}

const QList<Screen>& dialogScreens() {
    static const QList<Screen> screens{
        {"quick-search", [](ScreenStage& stage) { return openByCommand(stage, "quickSwitch"); }},
        {"switch-connection",
         [](ScreenStage& stage) { return openByCommand(stage, "command_switch_connection"); }},
        settings("settings-appearance", 0),
        settings("settings-editor", 1),
        settings("settings-results", 2),
        settings("settings-connections", 3),
        settings("settings-history", 4),
        settings("settings-keyboard", 5),
        connection("connection-sqlite", "profileDriverSqlite", "profileTabGeneral"),
        connection("connection-server", "profileDriverPostgres", "profileTabGeneral"),
        {"connection-ssl",
         [](ScreenStage& stage) -> QString {
             if (auto error = openConnection(stage, "profileDriverPostgres", "profileTabSsl");
                 !error.isEmpty())
                 return error;
             stage.find<QCheckBox>("profileTlsEnabled")->setChecked(true);
             return {};
         }},
        {"connection-ssh",
         [](ScreenStage& stage) -> QString {
             if (auto error = openConnection(stage, "profileDriverPostgres", "profileTabSsh");
                 !error.isEmpty())
                 return error;
             stage.find<QCheckBox>("profileSshEnabled")->setChecked(true);
             return {};
         }},
        connection("connection-labels", "profileDriverPostgres", "profileTabLabels"),
        {"ssh-host-key", openHostKeys},
        {"export-result",
         [](ScreenStage& stage) -> QString {
             if (auto error = stage.runSql("SELECT id, name FROM customers"); !error.isEmpty())
                 return error;
             if (auto error = stage.press("exportResult"); !error.isEmpty())
                 return error;
             return stage.adoptDialog();
         }},
        {"export-tables",
         [](ScreenStage& stage) {
             TableExportRequest request;
             request.driver = "sqlite";
             request.objects = {{R"(["main","customers"])", "main.customers", "table", {}},
                                {R"(["main","orders"])", "main.orders", "table", {}}};
             return stage.showDialog(new TableExportDialog(
                 stage.workspace().adapter(), stage.connection(), request, &stage.window()));
         }},
        {"import-connections", openConnectionImport},
        {"import-table", openTableImport},
        {"new-table", openStructureEditor},
        {"manage-databases",
         [](ScreenStage& stage) {
             DatabaseList databases;
             databases.choices = {{"shop", "shop"}, {"archive", "archive"}};
             databases.current = "shop";
             return stage.showDialog(new DatabaseActionDialog(stage.workspace().adapter(),
                                                              stage.connection(), "postgres",
                                                              databases, &stage.window()));
         }},
        {"search-data", openDataSearch},
        {"run-sql-file", [](ScreenStage& stage) { return openByCommand(stage, "runSqlFile"); }},
        {"back-up",
         [](ScreenStage& stage) {
             return stage.showDialog(new BackupDialog(
                 stage.workspace().adapter(), {stage.connection(), "postgres", {}, "shop", false},
                 &stage.window()));
         }},
        {"restore",
         [](ScreenStage& stage) {
             return stage.showDialog(new BackupDialog(
                 stage.workspace().adapter(), {stage.connection(), "mysql", {}, "shop", true},
                 &stage.window()));
         }},
        {"back-up-server-script",
         [](ScreenStage& stage) {
             return stage.showDialog(new BackupDialog(
                 stage.workspace().adapter(), {stage.connection(), "sqlserver", {}, "shop", false},
                 &stage.window()));
         }},
        {"restore-server-script",
         [](ScreenStage& stage) {
             return stage.showDialog(new BackupDialog(
                 stage.workspace().adapter(), {stage.connection(), "clickhouse", {}, "shop", true},
                 &stage.window()));
         }},
        {"assistant-question",
         [](ScreenStage& stage) {
             emit stage.workspace().adapter()->assistantAsked(
                 {1, "Let the assistant change Shop?",
                  "Environment: Production. The statement can change data. The changes are saved "
                  "when it completes, and you cannot undo them here.",
                  "UPDATE orders\nSET status = 'shipped'\nWHERE status = 'paid'"});
             return stage.adoptDialog();
         }},
        {"copy-tables",
         [](ScreenStage& stage) {
             const MigrationSource source{stage.connection(),
                                          "Shop",
                                          "sqlite",
                                          {{"customers", R"("main"."customers")", "table", {}},
                                           {"orders", R"("main"."orders")", "table", {}}}};
             const QList<MigrationTarget> targets{{stage.connection(), "Warehouse", "sqlite", {}}};
             return stage.showDialog(new MigrationDialog(stage.workspace().adapter(), source,
                                                         targets, &stage.window()));
         }},
        {"copy-collections",
         [](ScreenStage& stage) {
             const MigrationSource source{
                 stage.connection(), "Shop", "mongodb", {{"orders", "orders", "table", {}}}};
             const QList<MigrationTarget> targets{
                 {stage.connection(), "Search", "elasticsearch", {}}};
             return stage.showDialog(new MigrationDialog(stage.workspace().adapter(), source,
                                                         targets, &stage.window()));
         }},
        {"value-detail", openValueDetail},
        {"text-prompt", openPrompt},
        {"query-parameters", openQueryParameters},
        {"confirmation", openConfirmation},
        {"diagnostics",
         [](ScreenStage& stage) -> QString {
             if (auto error = openByCommand(stage, "exportDiagnostics"); !error.isEmpty())
                 return error;
             return waitUntil([&stage] {
                 const auto buttons = stage.surface().findChildren<QAbstractButton*>();
                 return std::ranges::all_of(buttons,
                                            [](auto* button) { return button->isEnabled(); });
             })
                        ? QString()
                        : QString("The diagnostics did not load");
         }},
        {"about", [](ScreenStage& stage) { return openByCommand(stage, "aboutChoscorDB"); }},
    };
    return screens;
}
}
