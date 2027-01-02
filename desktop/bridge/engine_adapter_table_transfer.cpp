#include "bridge/engine_adapter_p.h"
#include "bridge/object_action_dto.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::fromRustStrings;
using engine_adapter_detail::toRust;
using engine_adapter_detail::toRustStrings;
using engine_adapter_detail::utf8View;
namespace {
QList<CodeLabel> codeLabels(const rust::Vec<CodeLabelDto>& values) {
    QList<CodeLabel> result;
    result.reserve(static_cast<qsizetype>(values.size()));
    for (const auto& value : values)
        result.push_back({fromRust(value.code), fromRust(value.label)});
    return result;
}
TableExportObjectDto objectDto(const TableExportObject& object) {
    TableExportObjectDto dto;
    dto.object_id = toRust(object.objectId);
    dto.qualified_name = toRust(object.qualifiedName);
    dto.kind = toRust(object.kind);
    dto.relation_subtype = toRust(object.relationSubtype);
    return dto;
}
std::vector<TableExportObjectDto> objectDtos(const QList<TableExportObject>& objects) {
    std::vector<TableExportObjectDto> dtos;
    dtos.reserve(static_cast<std::size_t>(objects.size()));
    for (const auto& object : objects)
        dtos.push_back(objectDto(object));
    return dtos;
}
rust::Slice<const TableExportObjectDto> slice(const std::vector<TableExportObjectDto>& dtos) {
    return {dtos.data(), dtos.size()};
}
TableExportRequestDto requestDto(const TableExportRequest& request) {
    TableExportRequestDto dto;
    dto.driver = toRust(request.driver);
    for (const auto& object : request.objects)
        dto.objects.push_back(objectDto(object));
    dto.format = toRust(request.format);
    dto.delimiter = toRust(request.delimiter);
    dto.quote = toRust(request.quote);
    dto.line_break = toRust(request.lineBreak);
    dto.null_text = toRust(request.nullText);
    dto.header = request.header;
    dto.structure = request.structure;
    dto.drop = request.drop;
    dto.data = request.data;
    dto.folder = request.folder;
    dto.path = toRust(request.path);
    dto.pattern = toRust(request.pattern);
    return dto;
}
TableImportRequestDto importDto(const TableImportRequest& request) {
    TableImportRequestDto dto;
    dto.driver = toRust(request.driver);
    dto.path = toRust(request.path);
    dto.format = toRust(request.format);
    dto.delimiter = toRust(request.delimiter);
    dto.quote = toRust(request.quote);
    dto.header = request.header;
    dto.null_text = toRust(request.nullText);
    dto.encoding = toRust(request.encoding);
    dto.existing = request.existing;
    dto.object_id = toRust(request.objectId);
    dto.parent_kind = toRust(request.parentKind);
    dto.parent_qualified = toRust(request.parentQualified);
    dto.table_name = toRust(request.tableName);
    for (const auto& entry : request.mapping) {
        TableImportMappingDto mapping;
        mapping.target = toRust(entry.target);
        mapping.source = entry.source;
        dto.mapping.push_back(std::move(mapping));
    }
    dto.conflict = toRust(request.conflict);
    return dto;
}
StructureTableDto structureDto(const StructureTable& table) {
    StructureTableDto dto;
    dto.driver = toRust(table.driver);
    dto.existing = table.existing;
    dto.qualified_name = toRust(table.qualifiedName);
    dto.parent_kind = toRust(table.parentKind);
    dto.parent_qualified = toRust(table.parentQualified);
    dto.table_name = toRust(table.tableName);
    for (const auto& column : table.columns) {
        StructureColumnDto entry;
        entry.name = toRust(column.name);
        entry.data_type = toRust(column.dataType);
        entry.nullable = column.nullable;
        dto.columns.push_back(std::move(entry));
    }
    dto.indexes = toRustStrings(table.indexes);
    for (const auto& key : table.keys) {
        StructureKeyDto entry;
        entry.name = toRust(key.name);
        entry.kind = toRust(key.kind);
        dto.keys.push_back(std::move(entry));
    }
    return dto;
}
rust::Vec<StructureChangeDto> structureChangeDtos(const QList<StructureChange>& changes) {
    rust::Vec<StructureChangeDto> dtos;
    for (const auto& change : changes) {
        StructureChangeDto dto;
        dto.kind = toRust(change.kind);
        for (const auto& [key, value] : change.values) {
            dto.keys.push_back(toRust(key));
            dto.values.push_back(toRust(value));
        }
        dtos.push_back(std::move(dto));
    }
    return dtos;
}
QList<TableExportFormatChoice> formatChoices(const rust::Vec<TableExportFormatDto>& values) {
    QList<TableExportFormatChoice> result;
    for (const auto& format : values)
        result.push_back({fromRust(format.code), fromRust(format.label), fromRust(format.extension),
                          format.csv_options, format.sql_options});
    return result;
}
}
QList<TableExportFormatChoice> EngineAdapter::tableExportFormats() {
    return formatChoices(table_export_formats());
}
QList<TableExportFormatChoice> EngineAdapter::resultExportFormats() {
    return formatChoices(result_export_formats());
}
QList<CodeLabel> EngineAdapter::resultExportDialects() {
    return codeLabels(result_export_dialects());
}
QString EngineAdapter::resultExportDialect(quint64 query) const {
    return fromRust(result_export_dialect(*d_->engine, query));
}
ResultExportErrors EngineAdapter::resultExportErrors(const QString& path, const QString& format,
                                                     const QStringList& table,
                                                     const QString& dialect) {
    const auto destination = path.toUtf8(), encoding = format.toUtf8(),
               dialectBytes = dialect.toUtf8();
    const auto errors = result_export_errors(utf8View(destination), utf8View(encoding),
                                             toRustStrings(table), utf8View(dialectBytes));
    return {errors.found, fromRust(errors.destination), fromRust(errors.format),
            fromRust(errors.dialect), fromRust(errors.table)};
}
std::optional<quint64> EngineAdapter::startResultExport(quint64 query, const QString& path,
                                                        const QString& format,
                                                        const QStringList& table,
                                                        const QString& dialect) {
    const auto destination = path.toUtf8(), encoding = format.toUtf8(),
               dialectBytes = dialect.toUtf8();
    const auto reply =
        start_result_export(*d_->engine, query, utf8View(destination), utf8View(encoding),
                            toRustStrings(table), utf8View(dialectBytes));
    if (!reply.accepted) {
        emit exportSubmissionFailed(query, fromRust(reply.error));
        return std::nullopt;
    }
    return reply.id;
}
QList<CodeLabel> EngineAdapter::tableExportLineBreaks() {
    return codeLabels(table_export_line_breaks());
}
TableExportRequest EngineAdapter::tableExportDefaults() {
    const auto dto = table_export_defaults();
    TableExportRequest request;
    request.format = fromRust(dto.format);
    request.delimiter = fromRust(dto.delimiter);
    request.quote = fromRust(dto.quote);
    request.lineBreak = fromRust(dto.line_break);
    request.nullText = fromRust(dto.null_text);
    request.header = dto.header;
    request.structure = dto.structure;
    request.drop = dto.drop;
    request.data = dto.data;
    request.folder = dto.folder;
    request.pattern = fromRust(dto.pattern);
    return request;
}
TableExportProblem EngineAdapter::tableExportError(const TableExportRequest& request) {
    const auto error = table_export_error(requestDto(request));
    const auto field = [&error] {
        switch (error.field) {
        case TableExportFieldDto::Tables:
            return TableExportField::Tables;
        case TableExportFieldDto::Options:
            return TableExportField::Options;
        case TableExportFieldDto::Destination:
            return TableExportField::Destination;
        case TableExportFieldDto::None:
            break;
        }
        return TableExportField::None;
    }();
    return {field, fromRust(error.message)};
}
std::optional<quint64>
EngineAdapter::exportTables(quint64 connection, const TableExportRequest& request, QString* error) {
    const auto reply = export_tables(*d_->engine, connection, requestDto(request));
    if (!reply.accepted) {
        if (error)
            *error = fromRust(reply.error);
        return std::nullopt;
    }
    return reply.id;
}
QString EngineAdapter::tableImportUnavailableReason(const QString& driver, const QString& kind,
                                                    const QString& subtype) {
    return fromRust(table_import_unavailable_reason(toRust(driver), toRust(kind), toRust(subtype)));
}
QList<TableExportFormatChoice> EngineAdapter::tableImportFormats() {
    return formatChoices(table_import_formats());
}
QList<CodeLabel> EngineAdapter::tableImportEncodings() {
    return codeLabels(table_import_encodings());
}
QList<CodeLabel> EngineAdapter::tableImportConflicts(const QString& driver) {
    return codeLabels(table_import_conflicts(toRust(driver)));
}
TableImportRequest EngineAdapter::tableImportDefaults() {
    const auto dto = table_import_defaults();
    TableImportRequest request;
    request.format = fromRust(dto.format);
    request.delimiter = fromRust(dto.delimiter);
    request.quote = fromRust(dto.quote);
    request.header = dto.header;
    request.nullText = fromRust(dto.null_text);
    request.encoding = fromRust(dto.encoding);
    request.conflict = fromRust(dto.conflict);
    return request;
}
QList<int> EngineAdapter::tableImportDefaultMapping(const QStringList& tableColumns,
                                                    const QStringList& fileColumns) {
    QList<int> result;
    for (const auto source :
         table_import_default_mapping(toRustStrings(tableColumns), toRustStrings(fileColumns)))
        result.push_back(source);
    return result;
}
QString EngineAdapter::tableImportError(const TableImportRequest& request) {
    return fromRust(table_import_error(importDto(request)));
}
TableImportPreview EngineAdapter::tableImportPreview(const TableImportRequest& request) {
    const auto dto = table_import_preview(importDto(request));
    TableImportPreview preview;
    preview.valid = dto.valid;
    preview.error = fromRust(dto.error);
    preview.columns = fromRustStrings(dto.columns);
    preview.rowCount = static_cast<int>(dto.row_count);
    preview.cells = fromRustStrings(dto.cells);
    preview.nulls.reserve(static_cast<qsizetype>(dto.nulls.size()));
    for (const auto null : dto.nulls)
        preview.nulls.push_back(null);
    return preview;
}
TableImportReview EngineAdapter::tableImportReview(const TableImportRequest& request,
                                                   const QString& qualifiedName,
                                                   const QStringList& tableColumns,
                                                   const QStringList& keyColumns,
                                                   const QStringList& fileColumns) {
    const auto dto =
        table_import_review(importDto(request), toRust(qualifiedName), toRustStrings(tableColumns),
                            toRustStrings(keyColumns), toRustStrings(fileColumns));
    return {dto.valid, fromRust(dto.error), fromRust(dto.sql)};
}
std::optional<quint64>
EngineAdapter::importTable(quint64 connection, const TableImportRequest& request, QString* error) {
    const auto reply = import_table(*d_->engine, connection, importDto(request));
    if (!reply.accepted) {
        if (error)
            *error = fromRust(reply.error);
        return std::nullopt;
    }
    return reply.id;
}
QList<CodeLabel> EngineAdapter::sqlFileModes(const QString& driver) {
    return codeLabels(sql_file_modes(toRust(driver)));
}
QString EngineAdapter::sqlFilePathError(const QString& path) {
    return fromRust(sql_file_path_error(toRust(path)));
}
bool EngineAdapter::hasTriggers(const QString& driver) {
    return has_triggers(toRust(driver));
}
ClosingQuestion EngineAdapter::disconnectQuestion(const QString& driver, const QString& label,
                                                  bool transactionOpen, bool active) {
    const auto question =
        disconnect_question(toRust(driver), toRust(label), transactionOpen, active);
    return {fromRust(question.text), fromRust(question.action)};
}
ClosingQuestion EngineAdapter::closeConnectionsQuestion(const QStringList& drivers,
                                                        bool transactionOpen) {
    rust::Vec<rust::String> names;
    for (const auto& driver : drivers)
        names.push_back(toRust(driver));
    const auto question = close_connections_question(std::move(names), transactionOpen);
    return {fromRust(question.text), fromRust(question.action)};
}
QList<CodeLabel> EngineAdapter::savedSqlSorts() {
    return codeLabels(saved_sql_sorts());
}
const QList<CodeLabel>& EngineAdapter::historyStatuses() {
    static const auto statuses = codeLabels(history_statuses());
    return statuses;
}
QString EngineAdapter::historyStatusLabel(const QString& code) {
    for (const auto& status : historyStatuses())
        if (status.code == code)
            return status.label;
    return code;
}
QString EngineAdapter::savedSqlSetKeyword(const QString& root, const QString& path,
                                          const QString& keyword) {
    return fromRust(saved_sql_set_keyword(toRust(root), toRust(path), toRust(keyword)));
}
QString EngineAdapter::savedSqlCreateFolder(const QString& root, const QString& parent,
                                            const QString& name) {
    return fromRust(saved_sql_create_folder(toRust(root), toRust(parent), toRust(name)));
}
SavedSqlMove EngineAdapter::savedSqlMove(const QString& root, const QString& source,
                                         const QString& targetFolder,
                                         const QStringList& openPaths) {
    const auto dto = saved_sql_move(toRust(root), toRust(source), toRust(targetFolder),
                                    toRustStrings(openPaths));
    return {fromRust(dto.path), fromRustStrings(dto.open_paths), fromRust(dto.error)};
}
QString EngineAdapter::savedSqlImport(const QString& root, const QString& targetFolder,
                                      const QStringList& files) {
    return fromRust(saved_sql_import(toRust(root), toRust(targetFolder), toRustStrings(files)));
}
std::optional<quint64> EngineAdapter::runSqlFile(quint64 connection, const QString& path,
                                                 const QString& driver, const QString& sqlMode,
                                                 const QString& mode, QString* error) {
    const auto reply = run_sql_file(*d_->engine, connection, toRust(path), toRust(driver),
                                    toRust(sqlMode), toRust(mode));
    if (!reply.accepted) {
        if (error)
            *error = fromRust(reply.error);
        return std::nullopt;
    }
    return reply.id;
}
MigrationForm EngineAdapter::migrationForm(const QString& source) {
    const auto dto = migration_form(toRust(source));
    return {fromRust(dto.one), fromRust(dto.many), fromRust(dto.label),
            fromRustStrings(dto.limits)};
}
QString EngineAdapter::migrationBlocked(const QString& source, const QString& target) {
    return fromRust(migration_blocked(toRust(source), toRust(target)));
}
bool EngineAdapter::migrationCopies(const TableExportObject& object) {
    return migration_copies(objectDto(object));
}
QString EngineAdapter::migrationError(const QList<TableExportObject>& tables) {
    return fromRust(migration_error(slice(objectDtos(tables))));
}
std::optional<quint64> EngineAdapter::startMigration(quint64 source, quint64 target,
                                                     const QList<TableExportObject>& tables,
                                                     QString* error) {
    const auto reply = start_migration(*d_->engine, source, target, slice(objectDtos(tables)));
    if (!reply.accepted) {
        if (error)
            *error = fromRust(reply.error);
        return std::nullopt;
    }
    return reply.id;
}
BackupForm EngineAdapter::backupForm(const QString& driver, bool restore) {
    const auto bytes = driver.toUtf8();
    const auto dto = backup_form(utf8View(bytes), restore);
    BackupForm form;
    for (const auto& option : dto.options)
        form.options.append({fromRust(option.code), fromRust(option.label), option.default_on});
    form.unavailable = fromRust(dto.unavailable);
    form.usesTool = dto.uses_tool;
    form.onlyAdds = dto.only_adds;
    form.notes = fromRustStrings(dto.notes);
    return form;
}
namespace {
BackupRequestDto backupDto(const BackupRequest& request) {
    BackupRequestDto dto;
    dto.restore = request.restore;
    dto.file = toRust(request.file);
    dto.tool_folder = toRust(request.toolFolder);
    dto.options = toRustStrings(request.options);
    return dto;
}
}
QString EngineAdapter::backupExtension(const QString& driver, const QStringList& options) {
    const auto bytes = driver.toUtf8();
    return fromRust(backup_extension(utf8View(bytes), toRustStrings(options)));
}
BackupProblem EngineAdapter::backupProblem(const QString& driver, const BackupRequest& request) {
    const auto bytes = driver.toUtf8();
    const auto problem = backup_problem(utf8View(bytes), backupDto(request));
    return {fromRust(problem.file), fromRust(problem.tool_folder)};
}
std::optional<quint64> EngineAdapter::startBackup(quint64 connection, const BackupRequest& request,
                                                  QString* error) {
    const auto reply = start_backup(*d_->engine, connection, backupDto(request));
    if (!reply.accepted) {
        if (error)
            *error = fromRust(reply.error);
        return std::nullopt;
    }
    return reply.id;
}
QString EngineAdapter::structureUnavailableReason(const QString& driver, const QString& kind,
                                                  const QString& subtype) {
    return fromRust(structure_unavailable_reason(toRust(driver), toRust(kind), toRust(subtype)));
}
QList<StructureChangeKindInfo> EngineAdapter::structureChangeKinds(const QString& driver,
                                                                   bool newTable) {
    QList<StructureChangeKindInfo> result;
    for (const auto& kind : structure_change_kinds(toRust(driver), newTable)) {
        StructureChangeKindInfo info{fromRust(kind.code),
                                     fromRust(kind.label),
                                     fromRust(kind.unavailable),
                                     static_cast<ObjectInspectionPane>(kind.pane),
                                     {}};
        for (const auto& field : kind.fields)
            info.fields.push_back({fromRust(field.key), fromRust(field.label),
                                   fromRust(field.input), fromRust(field.names), field.required,
                                   fromRust(field.hint), codeLabels(field.choices)});
        result.push_back(std::move(info));
    }
    return result;
}
QStringList EngineAdapter::structureTypes(const QString& driver) {
    return fromRustStrings(structure_types(toRust(driver)));
}
StructurePlan EngineAdapter::structurePlan(const StructureTable& table,
                                           const QList<StructureChange>& changes) {
    const auto dto = structure_plan(structureDto(table), structureChangeDtos(changes));
    return {dto.valid,
            fromRust(dto.error),
            fromRustStrings(dto.summaries),
            fromRustStrings(dto.statements),
            fromRust(dto.note),
            dto.deletes_data};
}
namespace {
StructureGridRow gridRow(StructureGridRowDto row, const rust::String& column, std::size_t change) {
    return {row == StructureGridRowDto::Column  ? StructureGridRowKind::Column
            : row == StructureGridRowDto::Added ? StructureGridRowKind::Added
                                                : StructureGridRowKind::New,
            fromRust(column), static_cast<qsizetype>(change)};
}
std::optional<QString> present(bool has, const rust::String& value) {
    return has ? std::optional<QString>(fromRust(value)) : std::nullopt;
}
}
StructureGrid EngineAdapter::structureGrid(const StructureTable& table,
                                           const QList<StructureChange>& changes) {
    const auto dto = structure_grid(structureDto(table), structureChangeDtos(changes));
    StructureGrid grid;
    grid.error = fromRust(dto.error);
    for (const auto& field : dto.fields)
        grid.fields.push_back({fromRust(field.code), fromRust(field.property),
                               fromRust(field.input), codeLabels(field.choices)});
    for (const auto& line : dto.lines) {
        StructureGridLine entry;
        entry.row = gridRow(line.row, line.column, line.change);
        entry.state = static_cast<StructureGridState>(line.state);
        entry.dropUnavailable = fromRust(line.drop_unavailable);
        for (const auto& cell : line.cells)
            entry.cells.push_back({present(cell.has_pending, cell.pending),
                                   present(cell.has_value, cell.value),
                                   fromRust(cell.unavailable)});
        grid.lines.push_back(std::move(entry));
    }
    return grid;
}
std::optional<QList<StructureChange>>
EngineAdapter::editStructureGrid(const StructureTable& table, const QList<StructureChange>& changes,
                                 const StructureGridEdit& edit, QString* error) {
    StructureGridEditDto dto;
    dto.action = static_cast<StructureGridActionDto>(edit.action);
    dto.row = static_cast<StructureGridRowDto>(edit.row.kind);
    dto.column = toRust(edit.row.column);
    dto.change = static_cast<std::size_t>(edit.row.change);
    dto.field = toRust(edit.field);
    dto.value = toRust(edit.value);
    const auto result = edit_structure_grid(structureDto(table), structureChangeDtos(changes), dto);
    if (!result.error.empty()) {
        if (error)
            *error = fromRust(result.error);
        return std::nullopt;
    }
    QList<StructureChange> edited;
    for (const auto& change : result.changes) {
        StructureChange entry{fromRust(change.kind), {}};
        for (std::size_t index = 0; index < change.keys.size(); ++index)
            entry.values.push_back({fromRust(change.keys[index]), fromRust(change.values[index])});
        edited.push_back(std::move(entry));
    }
    return edited;
}
bool EngineAdapter::applyStructure(quint64 connection, const StructureTable& table,
                                   const QList<StructureChange>& changes, quint64 requestToken,
                                   QString* error) {
    const auto reply = apply_structure(*d_->engine, connection, structureDto(table),
                                       structureChangeDtos(changes), requestToken);
    if (!reply.accepted && error)
        *error = fromRust(reply.error);
    return reply.accepted;
}
namespace {
DatabaseActionDto databaseActionDto(const DatabaseAction& action) {
    DatabaseActionDto dto;
    dto.driver = toRust(action.driver);
    dto.kind = toRust(action.kind);
    dto.current = toRust(action.current);
    dto.name = toRust(action.name);
    dto.new_name = toRust(action.newName);
    dto.encoding = toRust(action.encoding);
    dto.collation = toRust(action.collation);
    dto.confirmation = toRust(action.confirmation);
    return dto;
}
}
QList<DatabaseActionKindInfo> EngineAdapter::databaseActionKinds(const QString& driver) {
    QList<DatabaseActionKindInfo> kinds;
    for (const auto& kind : database_action_kinds(toRust(driver)))
        kinds.append({fromRust(kind.code), fromRust(kind.label), kind.existing, kind.new_name,
                      kind.encoding, kind.collation, kind.confirmation});
    return kinds;
}
DatabaseActionPlan EngineAdapter::databaseActionPlan(const DatabaseAction& action,
                                                     const QString& connection) {
    const auto plan = database_action_plan(databaseActionDto(action), toRust(connection));
    return {fromRust(plan.sql),
            fromRust(plan.warning),
            fromRust(plan.done_title),
            fromRust(plan.done_message),
            fromRust(plan.error),
            DatabaseActionField(int(plan.field)),
            plan.missing};
}
QString EngineAdapter::databaseActionsUnavailable(const QString& driver) {
    return fromRust(database_actions_unavailable_reason(toRust(driver)));
}
bool EngineAdapter::applyDatabaseAction(quint64 connection, const DatabaseAction& action,
                                        quint64 token, QString* error) {
    const auto reply =
        apply_database_action(*d_->engine, connection, databaseActionDto(action), token);
    if (!reply.accepted && error)
        *error = fromRust(reply.error);
    return reply.accepted;
}
bool EngineAdapter::applyObjectAction(quint64 connection, const ObjectActionRequest& request,
                                      quint64 token, QString* error) {
    const auto reply =
        apply_object_action(*d_->engine, connection, objectActionDto(request), token);
    if (!reply.accepted && error)
        *error = fromRust(reply.error);
    return reply.accepted;
}
QList<TriggerScriptKind> EngineAdapter::triggerScriptKinds() {
    QList<TriggerScriptKind> kinds;
    for (const auto& kind : trigger_script_kinds())
        kinds.append({fromRust(kind.code), fromRust(kind.label), kind.needs_trigger});
    return kinds;
}
SqlPlan EngineAdapter::triggerScript(const TriggerScriptRequest& request) {
    TriggerScriptDto dto;
    dto.driver = toRust(request.driver);
    dto.kind = toRust(request.kind);
    dto.table_id = toRust(request.tableId);
    dto.table_name = toRust(request.tableName);
    dto.trigger = toRust(request.trigger);
    dto.definition = toRust(request.definition);
    const auto plan = trigger_script(dto);
    return {fromRust(plan.sql), fromRust(plan.error)};
}
}
