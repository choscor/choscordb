#include "bridge/cell_transport.h"
#include "bridge/engine_adapter_p.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QHash>
#include <QMutex>
#include <algorithm>
#include <array>
#include <limits>
#include <memory>
#include <utility>

namespace choscordb {
using engine_adapter_detail::fromDto;
using engine_adapter_detail::fromRust;
using engine_adapter_detail::toRust;
using engine_adapter_detail::utf8View;
namespace {
GridEditRequestDto gridRequestDto(const GridEditRequest& request, bool eligibilityOnly) {
    GridEditRequestDto dto;
    dto.driver = toRust(request.driver);
    dto.qualified_name = toRust(request.qualifiedName);
    dto.parameter_style = toRust(request.parameterStyle);
    dto.reason = toRust(request.reason);
    dto.object_read_only = request.objectReadOnly;
    for (const auto& column : request.columns) {
        GridEditColumnDto entry;
        entry.name = toRust(column.name);
        entry.result_name = toRust(column.resultName);
        entry.database_type = toRust(column.databaseType);
        entry.key = column.key;
        entry.generated = column.generated;
        entry.enum_source_column = toRust(column.enumSourceColumn);
        for (const auto& choice : column.enumChoices)
            entry.enum_choices.push_back(toRust(choice));
        dto.columns.push_back(std::move(entry));
    }
    for (const auto& row : request.rows) {
        GridEditRowDto entry;
        for (const auto& cell : row.current)
            entry.current.push_back(bridge_detail::cellDto(cell, eligibilityOnly));
        for (const auto& cell : row.original)
            entry.original.push_back(bridge_detail::cellDto(cell, eligibilityOnly));
        for (bool touched : row.touched)
            entry.touched.push_back(touched ? 1 : 0);
        for (const auto& expression : row.expressions)
            entry.expressions.push_back(toRust(expression));
        entry.inserted = row.inserted;
        entry.deleted = row.deleted;
        dto.rows.push_back(std::move(entry));
    }
    return dto;
}
Cell gridCell(const CellDto& value) {
    switch (value.kind) {
    case CellKindDto::Null:
        return std::monostate{};
    case CellKindDto::Boolean:
        return value.boolean;
    case CellKindDto::Integer:
        return value.integer;
    case CellKindDto::Real:
        return value.real;
    case CellKindDto::Decimal:
        return DecimalValue{fromRust(value.text)};
    case CellKindDto::Binary: {
        QByteArray bytes;
        bytes.reserve(static_cast<qsizetype>(value.bytes.size()));
        for (auto byte : value.bytes)
            bytes.append(static_cast<char>(byte));
        return bytes;
    }
    default:
        return fromRust(value.text);
    }
}
}
QString EngineAdapter::applyReviewedEdits(const GridEditReview& review, quint64 connection,
                                          quint64 revision, const QString& profileId,
                                          quint64 token) {
    const auto profileBytes = profileId.toUtf8();
    const auto reply = apply_reviewed_edits(*d_->engine, **review.edits, connection, revision,
                                            utf8View(profileBytes), token);
    return reply.accepted ? QString() : fromRust(reply.error);
}
GridEditEligibility EngineAdapter::gridEditability(const GridEditRequest& request) {
    const auto source = grid_editability_policy(gridRequestDto(request, true));
    GridEditEligibility result;
    for (auto value : source.editable)
        result.editable.push_back(value != 0);
    for (auto value : source.insert_editable)
        result.insertEditable.push_back(value != 0);
    for (auto value : source.key_columns)
        result.keyColumns.push_back(value != 0);
    result.canInsert = source.can_insert;
    result.canDelete = source.can_delete;
    result.reason = fromRust(source.reason);
    return result;
}
static GridEditReview gridEditReview(rust::Box<RustReviewedEdits> reviewed) {
    auto edits = std::make_shared<rust::Box<RustReviewedEdits>>(std::move(reviewed));
    const auto review = grid_edit_review(**edits);
    return {std::move(edits), fromRust(review.text), fromRust(review.note), fromRust(review.error)};
}
GridEditReview EngineAdapter::reviewGridEdits(const GridEditRequest& request, quint64 connection,
                                              quint64 revision) {
    return gridEditReview(review_grid_edits(gridRequestDto(request, false), connection, revision));
}
GridEditReview EngineAdapter::reviewGridUndo(const GridEditRequest& request, quint64 connection,
                                             quint64 revision) {
    return gridEditReview(review_grid_undo(gridRequestDto(request, false), connection, revision));
}
QList<CellFilterOption> EngineAdapter::quickFilterOptions(const QString& column,
                                                          const Cell& value) {
    const auto bytes = column.toUtf8();
    QList<CellFilterOption> result;
    auto dto = bridge_detail::cellDto(value);
    if (!column.isValidUtf16())
        dto.kind = CellKindDto::InvalidUnicode;
    for (const auto& item : quick_filter_options_policy(utf8View(bytes), std::move(dto)))
        result.append({static_cast<CellFilterOperator>(item.operation), fromRust(item.label),
                       item.enabled, fromRust(item.reason)});
    return result;
}
CellFilterComposition EngineAdapter::composeQuickFilter(const QStringList& columns,
                                                        const QString& draft, const QString& column,
                                                        const Cell& value,
                                                        CellFilterOperator operation) {
    rust::Vec<rust::String> names;
    for (const auto& name : columns)
        names.push_back(toRust(name));
    const auto draftBytes = draft.toUtf8();
    const auto columnBytes = column.toUtf8();
    auto dto = bridge_detail::cellDto(value);
    if (!column.isValidUtf16() || !draft.isValidUtf16())
        dto.kind = CellKindDto::InvalidUnicode;
    const auto result =
        quick_filter_compose_policy(std::move(names), utf8View(draftBytes), utf8View(columnBytes),
                                    std::move(dto), static_cast<QuickFilterOperator>(operation));
    return {fromRust(result.expression), fromRust(result.validation_error), fromRust(result.error)};
}
bool EngineAdapter::foreignKeyValueFilterable(const Cell& value) {
    auto dto = bridge_detail::cellDto(value, true);
    if (const auto* decimal = std::get_if<DecimalValue>(&value))
        dto.text = toRust(decimal->text);
    return foreign_key_value_filterable_policy(std::move(dto));
}
std::optional<QString> EngineAdapter::foreignKeyPredicate(const QString& targetColumn,
                                                          const Cell& value) {
    const auto bytes = targetColumn.toUtf8();
    const auto result =
        foreign_key_predicate_policy(utf8View(bytes), bridge_detail::cellDto(value, false));
    return result.valid ? std::optional<QString>{fromRust(result.expression)} : std::nullopt;
}
const GridCellPolicy& EngineAdapter::gridCellPolicy(GridCell kind) {
    static const auto policies = [] {
        std::array<GridCellPolicy, GridCellKinds> result{};
        for (const auto& dto : grid_cell_kind_policies()) {
            const auto index = static_cast<std::size_t>(dto.kind);
            if (index < result.size())
                result[index] = {dto.inline_editable, dto.blocks_row_delete,
                                 dto.blocks_row_duplicate, dto.duplicate_requires_load};
        }
        return result;
    }();
    return policies[static_cast<std::size_t>(kind)];
}
QString EngineAdapter::gridRowInsertError(qsizetype rows) {
    return fromRust(grid_row_insert_error_policy(
        static_cast<quint32>(std::clamp<qsizetype>(rows, 0, std::numeric_limits<quint32>::max()))));
}
QString EngineAdapter::gridRowDuplicateError(const GridRowDuplicate& facts) {
    return fromRust(grid_row_duplicate_error_policy({facts.canInsert, facts.rows,
                                                     facts.hasPartialValue, facts.hasUnloadedValue,
                                                     facts.neededBytes, facts.freeBytes}));
}
CHOSCORDB_SAME_ENUMERATOR(GridEditRefusal, GridEditRefusalDto, CellClosed);
CHOSCORDB_SAME_ENUMERATOR(GridEditRefusal, GridEditRefusalDto, ResultChanged);
CHOSCORDB_SAME_ENUMERATOR(GridEditRefusal, GridEditRefusalDto, ValueTooLarge);
CHOSCORDB_SAME_ENUMERATOR(GridEditRefusal, GridEditRefusalDto, ValuesTooLarge);
CHOSCORDB_SAME_ENUMERATOR(GridEditRefusal, GridEditRefusalDto, OutOfMemory);
QString EngineAdapter::gridEditRefusal(GridEditRefusal refusal) {
    return fromRust(grid_edit_refusal_text(static_cast<GridEditRefusalDto>(refusal)));
}
QString EngineAdapter::gridCellLockedError(int row, const QString& column) {
    return fromRust(
        grid_cell_locked_error(static_cast<quint64>(std::max(0, row)), utf8View(column.toUtf8())));
}
ObjectActionRefusal EngineAdapter::objectActionRefusal(const ObjectActionGate& gate) {
    const auto refusal =
        object_action_gate({gate.anotherActionActive, gate.connectionAvailable, gate.objectCurrent,
                            gate.databaseWorkActive, gate.inspectionActive, gate.objectDataActive});
    return {fromRust(refusal.message), refusal.failed};
}
SqlFileReport EngineAdapter::sqlFileReport(const BridgeEvent& event) {
    const auto report = sql_file_report(event);
    return {report.failed, fromRust(report.message)};
}
QString EngineAdapter::realText(double value) {
    return fromRust(real_text(value));
}
QString EngineAdapter::pageShapeError(const BridgeEvent& event, std::size_t columns) {
    return fromRust(page_shape_error(event, columns));
}
ResultFilterDraft EngineAdapter::resultFilterDraft(const QString& expression) {
    const auto bytes = expression.toUtf8();
    const auto draft = result_filter_draft(utf8View(bytes));
    if (!draft.valid)
        return {std::nullopt, fromRust(draft.error)};
    return {ResultFilterCondition{draft.condition.column, fromRust(draft.condition.operation),
                                  fromRust(draft.condition.value_kind),
                                  fromRust(draft.condition.value)},
            {}};
}
quint32 EngineAdapter::savedObjectPane(quint32 pane) {
    return saved_object_pane(pane);
}
QString EngineAdapter::cloneObjectName(const QString& source) {
    const auto bytes = source.toUtf8();
    return fromRust(clone_object_name(utf8View(bytes)));
}
std::optional<Cell> EngineAdapter::parseGridEditValue(const QString& driver,
                                                      const QString& databaseType,
                                                      const QString& text, QString* error) {
    const auto driverBytes = driver.toUtf8(), typeBytes = databaseType.toUtf8();
    const auto textBytes = text.toUtf8();
    const auto parsed = parse_grid_edit_value_policy(utf8View(driverBytes), utf8View(typeBytes),
                                                     utf8View(textBytes));
    if (error)
        *error = fromRust(parsed.error);
    return parsed.valid ? std::optional<Cell>{gridCell(parsed.cell)} : std::nullopt;
}
QString EngineAdapter::objectKindLabel(const QString& kind) {
    const auto bytes = kind.toUtf8();
    return fromRust(object_kind_label_policy(utf8View(bytes)));
}
ObjectKindTraits EngineAdapter::objectKindTraits(const QString& kind) {
    static QMutex mutex;
    static QHash<QString, ObjectKindTraits> cache;
    const QMutexLocker lock(&mutex);
    if (const auto found = cache.constFind(kind); found != cache.cend())
        return *found;
    const auto bytes = kind.toUtf8();
    const auto dto = object_kind_traits_policy(utf8View(bytes));
    ObjectKindTraits traits{dto.opens_object_tab,
                            dto.ddl,
                            dto.relation,
                            dto.container,
                            dto.pinnable,
                            dto.navigation_anchor,
                            dto.search_descends,
                            dto.completion_candidate,
                            dto.has_detail_pane ? int(dto.detail_pane) : -1,
                            dto.connection,
                            dto.column,
                            dto.diagram,
                            dto.has_initial_pane ? int(dto.initial_pane) : -1,
                            dto.repeats_across_parents,
                            dto.object_actions,
                            dto.schema_diagram,
                            dto.group,
                            dto.foreign_key};
    cache.insert(kind, traits);
    return traits;
}
QString EngineAdapter::relationPhrase(const QString& driver, const QString& kind,
                                      const QString& subtype) {
    const auto driverBytes = driver.toUtf8(), kindBytes = kind.toUtf8(),
               subtypeBytes = subtype.toUtf8();
    return fromRust(
        relation_phrase(utf8View(driverBytes), utf8View(kindBytes), utf8View(subtypeBytes)));
}
DriverWorkflow EngineAdapter::driverWorkflow(const QString& driver) {
    const auto bytes = driver.toUtf8();
    const auto dto = driver_workflow_policy(utf8View(bytes));
    return {dto.inspect_after_result, dto.sql_mode_before_execution, fromRust(dto.columns_label),
            dto.has_keys, dto.has_diagram};
}
const TransactionGuard& EngineAdapter::transactionGuard(bool transactionActive) {
    static const auto guard = [](bool active) {
        const auto dto = transaction_guard_policy(active);
        return TransactionGuard{fromRust(dto.apply_edits)};
    };
    static const TransactionGuard idle = guard(false), open = guard(true);
    return transactionActive ? open : idle;
}
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Null);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Boolean);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Integer);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Real);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Decimal);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Text);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Date);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Time);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Timestamp);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Uuid);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Json);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Binary);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, FallbackText);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, DeferredFallback);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Unavailable);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, Deferred);
CHOSCORDB_SAME_ENUMERATOR(CellKind, CellKindDto, InvalidUnicode);
CHOSCORDB_SAME_ENUMERATOR(RowStatusKind, RowStatusKindDto, None);
CHOSCORDB_SAME_ENUMERATOR(RowStatusKind, RowStatusKindDto, Loading);
CHOSCORDB_SAME_ENUMERATOR(RowStatusKind, RowStatusKindDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(RowStatusKind, RowStatusKindDto, Unavailable);
CHOSCORDB_SAME_ENUMERATOR(RowRetry, RowRetryDto, None);
CHOSCORDB_SAME_ENUMERATOR(RowRetry, RowRetryDto, Refresh);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, Connecting);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, ChildrenLoading);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, ChildrenFailed);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, ConnectionFailed);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, ConnectionUnavailable);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, ConnectionDeselected);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, RevealFailed);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, ObjectUnavailable);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, Connected);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, Hidden);
CHOSCORDB_SAME_ENUMERATOR(RowStatusCause, RowStatusCauseDto, Disconnected);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, Retry);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryQuery);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RefineOrRetry);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, Refresh);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ActivatePin);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryFromNavigator);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryFromHistory);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, OpenPreferences);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryOrResetAppearance);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryAppearanceBeforeSave);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RestoreConnection);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RefreshNavigator);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckConnection);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ReconnectAndRefresh);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryRecovery);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryConnection);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, InspectSshServer);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, UseApprovedKey);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, RetryApproval);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ReconnectManually);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ReconnectAndRefreshNavigator);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckFile);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckValue);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckCredentials);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckSsl);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckNetwork);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ChooseSupported);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ReduceWork);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CorrectQuery);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckDataFirst);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CheckProfile);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CorrectChanges);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CorrectImport);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, CorrectSqlFile);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ReconnectThenRetry);
CHOSCORDB_SAME_ENUMERATOR(RecoveryHint, RecoveryHintDto, ReportFault);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, EditCell);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, SetNull);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, Paste);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, AddRow);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, DuplicateRow);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, DeleteRows);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, RestoreRows);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, Discard);
CHOSCORDB_SAME_ENUMERATOR(GridHistoryAction, GridHistoryActionDto, ChangeStructure);
CHOSCORDB_SAME_ENUMERATOR(Tone, ToneDto, Neutral);
CHOSCORDB_SAME_ENUMERATOR(Tone, ToneDto, Success);
CHOSCORDB_SAME_ENUMERATOR(Tone, ToneDto, Error);
CHOSCORDB_SAME_ENUMERATOR(Tone, ToneDto, Warning);
CHOSCORDB_SAME_ENUMERATOR(PanelBody, BodyDto, Content);
CHOSCORDB_SAME_ENUMERATOR(PanelBody, BodyDto, Empty);
CHOSCORDB_SAME_ENUMERATOR(PanelBody, BodyDto, NoMatch);
CHOSCORDB_SAME_ENUMERATOR(PanelBody, BodyDto, FailedPlaceholder);
CHOSCORDB_SAME_ENUMERATOR(PanelBody, BodyDto, None);
CHOSCORDB_SAME_ENUMERATOR(ResultPane, PaneDto, Grid);
CHOSCORDB_SAME_ENUMERATOR(ResultPane, PaneDto, Messages);
CHOSCORDB_SAME_ENUMERATOR(ResultPane, PaneDto, Unchanged);
CHOSCORDB_SAME_ENUMERATOR(ObjectInspectionPane, StructurePaneDto, Columns);
CHOSCORDB_SAME_ENUMERATOR(ObjectInspectionPane, StructurePaneDto, Indexes);
CHOSCORDB_SAME_ENUMERATOR(ObjectInspectionPane, StructurePaneDto, Keys);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Idle);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Connecting);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Queued);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Running);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Cancelling);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, CompletedRows);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, CompletedEmpty);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Cancelled);
CHOSCORDB_SAME_ENUMERATOR(QueryState, QueryStateDto, Disconnected);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Connect);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, SessionReady);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, ConnectFailed);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Submit);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Start);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Fetch);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Cancel);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, TimedOut);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, FinishRows);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, FinishEmpty);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Fail);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, CancelSettled);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Disconnect);
CHOSCORDB_SAME_ENUMERATOR(QueryEvent, QueryEventDto, Reset);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, SavedSql);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, History);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, Pins);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, Objects);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, ObjectDetails);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, Diagram);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, QuickSearch);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, Connections);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, Welcome);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, ObjectSelection);
CHOSCORDB_SAME_ENUMERATOR(PanelKind, PanelKindDto, RelatedRows);
CHOSCORDB_SAME_ENUMERATOR(PanelWork, PanelWorkDto, None);
CHOSCORDB_SAME_ENUMERATOR(PanelWork, PanelWorkDto, Loading);
CHOSCORDB_SAME_ENUMERATOR(PanelWork, PanelWorkDto, Clearing);
CHOSCORDB_SAME_ENUMERATOR(PanelWork, PanelWorkDto, Saving);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Idle);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Loading);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Ready);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Empty);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, NoMatch);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Disconnected);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Incomplete);
CHOSCORDB_SAME_ENUMERATOR(PanelState, PanelStateDto, Unsupported);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, Load);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, LoadedRows);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, LoadedNone);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, LoadedPartial);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, LoadUnsupported);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, LoadFailed);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, FilterMatched);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, FilterMissed);
CHOSCORDB_SAME_ENUMERATOR(PanelEvent, PanelEventDto, Disconnect);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Idle);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Submitting);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Running);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Cancelling);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Succeeded);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Cancelled);
CHOSCORDB_SAME_ENUMERATOR(ExportState, ExportStateDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, Submit);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, Start);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, Cancel);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, Finish);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, Fail);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, CancelSettled);
CHOSCORDB_SAME_ENUMERATOR(ExportEvent, ExportEventDto, Reset);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Idle);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Checking);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, UpToDate);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Available);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Downloading);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, ReadyToInstall);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Installing);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Cancelling);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Cancelled);
CHOSCORDB_SAME_ENUMERATOR(UpdaterState, UpdaterStateDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, Test);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, Passed);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, TestFailed);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, HostKeyUnknown);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, Approve);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, Approved);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, ApprovalFailed);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, Reject);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestEvent, ProfileTestEventDto, Edit);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Clean);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Pending);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Planning);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Reviewing);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Applying);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(EditPhase, EditPhaseDto, Unknown);
CHOSCORDB_SAME_ENUMERATOR(TransactionPhase, TransactionPhaseDto, Inactive);
CHOSCORDB_SAME_ENUMERATOR(TransactionPhase, TransactionPhaseDto, Active);
CHOSCORDB_SAME_ENUMERATOR(TransactionPhase, TransactionPhaseDto, Ending);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Edit);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Plan);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Planned);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, PlanFailed);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Decline);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Apply);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Applied);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, ApplyFailed);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, ApplyUnknown);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Discard);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Undo);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Begin);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Commit);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Rollback);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Ended);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, EndFailed);
CHOSCORDB_SAME_ENUMERATOR(GridEditEvent, GridEditEventDto, Disconnect);
CHOSCORDB_SAME_ENUMERATOR(PinState, PinStateDto, Idle);
CHOSCORDB_SAME_ENUMERATOR(PinState, PinStateDto, Connecting);
CHOSCORDB_SAME_ENUMERATOR(PinState, PinStateDto, Locating);
CHOSCORDB_SAME_ENUMERATOR(PinState, PinStateDto, Shown);
CHOSCORDB_SAME_ENUMERATOR(PinState, PinStateDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, Open);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, NavigatorReady);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, Found);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, ObjectMissing);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, LookupFailed);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, ConnectionLost);
CHOSCORDB_SAME_ENUMERATOR(PinEvent, PinEventDto, Close);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, Ready);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, Loading);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, Changing);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, ChangingToConnect);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, LoadingToConnect);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, Testing);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormState, ProfileFormStateDto, Connecting);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Load);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Change);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, ChangeToConnect);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Test);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Connect);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Stored);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Listed);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Finished);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(ProfileFormEvent, ProfileFormEventDto, Close);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, Idle);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, Testing);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, Succeeded);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, AwaitingTrust);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, Trusting);
CHOSCORDB_SAME_ENUMERATOR(ProfileTestState, ProfileTestStateDto, Trusted);
#undef CHOSCORDB_SAME_ENUMERATOR
namespace {
template <typename State, std::size_t Count, typename Load>
const Presentation& cachedPresentation(State state, Load load) {
    static const auto cache = [load] {
        std::array<Presentation, Count> loaded;
        for (std::size_t i = 0; i < Count; ++i)
            loaded[i] = load(static_cast<State>(i));
        return loaded;
    }();
    return cache.at(std::size_t(state));
}
}
Presentation EngineAdapter::queryPresentation(QueryState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(query_presentation(static_cast<QueryStateDto>(state), utf8View(bytes)));
}
const Presentation& EngineAdapter::queryPresentation(QueryState state) {
    return cachedPresentation<QueryState, std::size_t(QueryState::Disconnected) + 1>(
        state, [](QueryState each) { return queryPresentation(each, {}); });
}
QueryState EngineAdapter::queryResultState(bool hasColumns, quint64 rows) {
    return static_cast<QueryState>(query_result_state(hasColumns, rows));
}
Transition<QueryState> EngineAdapter::queryTransition(QueryState state, QueryEvent event) {
    return fromDto<QueryState>(
        query_transition(static_cast<QueryStateDto>(state), static_cast<QueryEventDto>(event)));
}
Presentation EngineAdapter::panelPresentation(PanelKind kind, PanelState state,
                                              const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(panel_presentation(static_cast<PanelKindDto>(kind),
                                      static_cast<PanelStateDto>(state), utf8View(bytes)));
}
PanelObservation EngineAdapter::panelObservation(PanelKind kind, const PanelFacts& facts,
                                                 const QString& error) {
    const auto bytes = error.toUtf8();
    const PanelFactsDto dto{facts.failed,      static_cast<PanelWorkDto>(facts.work),
                            facts.loaded,      facts.hasRows,
                            facts.filtered,    facts.paged,
                            facts.disconnected};
    const auto observed = panel_observation(static_cast<PanelKindDto>(kind), dto, utf8View(bytes));
    return {static_cast<PanelState>(observed.state), fromDto(observed.presentation)};
}
const Presentation& EngineAdapter::panelPresentation(PanelKind kind, PanelState state) {
    constexpr auto states = std::size_t(PanelState::Unsupported) + 1;
    constexpr auto kinds = std::size_t(PanelKind::RelatedRows) + 1;
    static const auto cache = [] {
        std::array<Presentation, states * kinds> loaded;
        for (std::size_t i = 0; i < loaded.size(); ++i)
            loaded[i] = panelPresentation(static_cast<PanelKind>(i / states),
                                          static_cast<PanelState>(i % states), {});
        return loaded;
    }();
    return cache.at(std::size_t(kind) * states + std::size_t(state));
}
Transition<PanelState> EngineAdapter::panelTransition(PanelState state, PanelEvent event) {
    return fromDto<PanelState>(
        panel_transition(static_cast<PanelStateDto>(state), static_cast<PanelEventDto>(event)));
}
Presentation EngineAdapter::exportPresentation(ExportState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(export_presentation(static_cast<ExportStateDto>(state), utf8View(bytes)));
}
Presentation EngineAdapter::importPresentation(ExportState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(import_presentation(static_cast<ExportStateDto>(state), utf8View(bytes)));
}
Presentation EngineAdapter::sqlFilePresentation(ExportState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(sql_file_presentation(static_cast<ExportStateDto>(state), utf8View(bytes)));
}
Presentation EngineAdapter::migrationPresentation(ExportState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(migration_presentation(static_cast<ExportStateDto>(state), utf8View(bytes)));
}
Presentation EngineAdapter::backupPresentation(ExportState state, bool restore,
                                               const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(
        backup_presentation(static_cast<ExportStateDto>(state), utf8View(bytes), restore));
}
Transition<ExportState> EngineAdapter::exportTransition(ExportState state, ExportEvent event) {
    return fromDto<ExportState>(
        export_transition(static_cast<ExportStateDto>(state), static_cast<ExportEventDto>(event)));
}
namespace {
GridEditStateDto toDto(GridEditState state) {
    return {static_cast<EditPhaseDto>(state.edits),
            static_cast<TransactionPhaseDto>(state.transaction)};
}
}
Presentation EngineAdapter::updaterPresentation(UpdaterState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(updater_presentation(static_cast<UpdaterStateDto>(state), utf8View(bytes)));
}
Presentation EngineAdapter::gridEditPresentation(GridEditState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(grid_edit_presentation(toDto(state), utf8View(bytes)));
}
Transition<GridEditState> EngineAdapter::gridEditTransition(GridEditState state,
                                                            GridEditEvent event) {
    const auto next = grid_edit_transition(toDto(state), static_cast<GridEditEventDto>(event));
    return {next.allowed,
            {static_cast<EditPhase>(next.state.edits),
             static_cast<TransactionPhase>(next.state.transaction)},
            fromRust(next.error)};
}
Presentation EngineAdapter::pinPresentation(PinState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(pin_presentation(static_cast<PinStateDto>(state), utf8View(bytes)));
}
Transition<PinState> EngineAdapter::pinTransition(PinState state, PinEvent event) {
    return fromDto<PinState>(
        pin_transition(static_cast<PinStateDto>(state), static_cast<PinEventDto>(event)));
}
Transition<ProfileFormState> EngineAdapter::profileFormTransition(ProfileFormState state,
                                                                  ProfileFormEvent event) {
    return fromDto<ProfileFormState>(profile_form_transition(
        static_cast<ProfileFormStateDto>(state), static_cast<ProfileFormEventDto>(event)));
}
Transition<ProfileTestState> EngineAdapter::profileTestTransition(ProfileTestState state,
                                                                  ProfileTestEvent event) {
    return fromDto<ProfileTestState>(profile_test_transition(
        static_cast<ProfileTestStateDto>(state), static_cast<ProfileTestEventDto>(event)));
}
Presentation EngineAdapter::profileTestPresentation(ProfileTestState state, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(
        profile_test_presentation(static_cast<ProfileTestStateDto>(state), utf8View(bytes)));
}
RowStatus EngineAdapter::rowStatus(RowStatusCause cause, const QString& detail) {
    const auto load = [cause, &detail] {
        const auto bytes = detail.toUtf8();
        const auto dto = row_status_policy(static_cast<RowStatusCauseDto>(cause), utf8View(bytes));
        return RowStatus{static_cast<RowStatusKind>(dto.kind), static_cast<RowRetry>(dto.retry),
                         fromRust(dto.message)};
    };
    if (!detail.isEmpty())
        return load();
    static QMutex mutex;
    static QHash<RowStatusCause, RowStatus> cache;
    const QMutexLocker lock(&mutex);
    if (const auto found = cache.constFind(cause); found != cache.cend())
        return *found;
    return *cache.insert(cause, load());
}
GridUndoRule EngineAdapter::gridUndoRule(const AppliedChanges& applied) {
    const auto rule = grid_undo_rule({applied.shown, applied.connected, applied.busy,
                                      applied.staged, applied.transactionActive});
    return {rule.offered, fromRust(rule.refusal)};
}
QString EngineAdapter::gridEditNote(GridEditNote note) {
    return fromRust(grid_edit_note(static_cast<GridEditNoteDto>(note)));
}
QString EngineAdapter::objectDisplayName(const QString& qualifiedName) {
    const auto name = qualifiedName.toUtf8();
    return fromRust(object_display_name(bridge_detail::utf8View(name)));
}

QString EngineAdapter::counted(quint64 count, const QString& one) {
    const auto noun = one.toUtf8();
    return fromRust(counted_text(count, bridge_detail::utf8View(noun)));
}
QString EngineAdapter::changeCountText(quint64 count) {
    return fromRust(change_count_text(count));
}
QString EngineAdapter::pendingChangesText(quint64 edited, quint64 added, quint64 deleted) {
    return fromRust(pending_changes_text(edited, added, deleted));
}
Presentation EngineAdapter::profileOperationPresentation(ProfileOperation operation,
                                                         const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(profile_operation_presentation(static_cast<ProfileOperationDto>(operation),
                                                  utf8View(bytes)));
}
QString EngineAdapter::sshTrustNote(SshTrustNote note) {
    return fromRust(ssh_trust_note(static_cast<SshTrustNoteDto>(note)));
}
const QString& EngineAdapter::recoveryHint(RecoveryHint hint) {
    static const auto texts = [] {
        std::array<QString, std::size_t(RecoveryHint::ReportFault) + 1> loaded;
        for (std::size_t i = 0; i < loaded.size(); ++i)
            loaded[i] = fromRust(recovery_hint_text(static_cast<RecoveryHintDto>(i)));
        return loaded;
    }();
    return texts.at(std::size_t(hint));
}
RecoveryHint EngineAdapter::failureHint(const BridgeEvent& event, RecoveryHint action) {
    return static_cast<RecoveryHint>(
        failure_next_step(rust::Str(event.error_kind), static_cast<RecoveryHintDto>(action)));
}
QString EngineAdapter::connectionFailure(const BridgeEvent& event) {
    auto reason = fromRust(event.error);
    if (!event.vendor_code.empty())
        reason += tr(" [Code: %1]").arg(fromRust(event.vendor_code));
    return failureMessage(reason, {}, failureHint(event, RecoveryHint::CheckProfile));
}
QString EngineAdapter::failureMessage(const QString& failure, const QString& detail,
                                      RecoveryHint hint) {
    const auto what = failure.toUtf8(), why = detail.toUtf8();
    return fromRust(
        failure_text(utf8View(what), utf8View(why), static_cast<RecoveryHintDto>(hint)));
}
int EngineAdapter::panelNoticeMs() {
    static const int milliseconds = int(panel_notice_milliseconds());
    return milliseconds;
}
int EngineAdapter::filterDelayMs() {
    static const int milliseconds = int(filter_delay_milliseconds());
    return milliseconds;
}
int EngineAdapter::savedSqlDragExpandMs() {
    static const int milliseconds = int(saved_sql_drag_expand_milliseconds());
    return milliseconds;
}
int EngineAdapter::layoutSaveDelayMs() {
    static const int milliseconds = int(layout_save_delay_milliseconds());
    return milliseconds;
}
int EngineAdapter::tabCountSampleMs() {
    static const int milliseconds = int(tab_count_sample_milliseconds());
    return milliseconds;
}
int EngineAdapter::recoverySaveDelayMs() {
    static const int milliseconds = int(recovery_save_delay_milliseconds());
    return milliseconds;
}
int EngineAdapter::completionDelayMs() {
    static const int milliseconds = int(completion_delay_milliseconds());
    return milliseconds;
}
int EngineAdapter::jsonMenuRetryMs() {
    static const int milliseconds = int(json_menu_retry_milliseconds());
    return milliseconds;
}
int EngineAdapter::trustValidityPollMs() {
    static const int milliseconds = int(trust_validity_poll_milliseconds());
    return milliseconds;
}
int EngineAdapter::signalCoalesceMs() {
    static const int milliseconds = int(signal_coalesce_milliseconds());
    return milliseconds;
}

int EngineAdapter::runClockMs() {
    static const int milliseconds = int(run_clock_milliseconds());
    return milliseconds;
}
StartScreen EngineAdapter::startScreen(bool connected) {
    const auto shown = start_screen(connected);
    return {fromRust(shown.message), fromRust(shown.action), fromRust(shown.status),
            shown.new_query};
}
int EngineAdapter::startupPollMs() {
    static const int milliseconds = int(startup_poll_milliseconds());
    return milliseconds;
}
ApplicationDataDirectory EngineAdapter::applicationDataDirectory(const QString& platformDefault) {
    const auto dto = application_data_directory(toRust(platformDefault));
    return {fromRust(dto.path), dto.overridden, fromRust(dto.error)};
}
QString EngineAdapter::diagnosticCategoryLabel(const QString& category) {
    const auto bytes = category.toUtf8();
    return fromRust(diagnostic_category_label(utf8View(bytes)));
}
HistorySqlPreview EngineAdapter::historySqlPreview(const QString& sql, quint32 maxChars) {
    const auto bytes = sql.toUtf8();
    const auto preview = history_sql_preview(utf8View(bytes), maxChars);
    return {fromRust(preview.text), preview.truncated};
}
ValuePreviewRows valuePreviewRows(const QByteArray& bytes, bool binary, bool moreFollows) {
    const auto rows = value_preview_rows(bridge_detail::byteView(bytes), binary, moreFollows);
    return {{rows.boundaries.begin(), rows.boundaries.end()}, static_cast<qsizetype>(rows.end)};
}
QString valuePreviewRowText(QByteArrayView bytes, bool binary) {
    return fromRust(value_preview_row_text(
        {reinterpret_cast<const uint8_t*>(bytes.data()), static_cast<size_t>(bytes.size())},
        binary));
}
quint32 EngineAdapter::recentHistoryRows() {
    static const quint32 rows = recent_history_rows();
    return rows;
}
const QList<CodeLabel>& EngineAdapter::copyFormats() {
    static const QList<CodeLabel> formats = [] {
        QList<CodeLabel> output;
        for (const auto& option : copy_format_options())
            output.append({fromRust(option.code), fromRust(option.label)});
        return output;
    }();
    return formats;
}
QList<CodeLabel> EngineAdapter::setValueKinds(const QString& driver) {
    const auto bytes = driver.toUtf8();
    QList<CodeLabel> output;
    for (const auto& option : set_value_kinds(utf8View(bytes)))
        output.append({fromRust(option.code), fromRust(option.label)});
    return output;
}
bool EngineAdapter::gridBinaryColumn(const QString& databaseType) {
    const auto bytes = databaseType.toUtf8();
    return grid_binary_column_policy(utf8View(bytes));
}
QString EngineAdapter::gridTemporalKind(const QString& driver, const QString& databaseType) {
    const auto driverBytes = driver.toUtf8(), typeBytes = databaseType.toUtf8();
    return fromRust(grid_temporal_kind_policy(utf8View(driverBytes), utf8View(typeBytes)));
}
std::optional<QDateTime> EngineAdapter::gridTemporalStart(const QString& kind,
                                                          const QString& text) {
    const auto kindBytes = kind.toUtf8(), textBytes = text.toUtf8();
    const auto start = grid_temporal_start_policy(utf8View(kindBytes), utf8View(textBytes));
    const auto& picked = start.picked;
    QDateTime value(QDate(picked.year, int(picked.month), int(picked.day)),
                    QTime(int(picked.hour), int(picked.minute), int(picked.second)));
    if (!start.known || !value.isValid())
        return std::nullopt;
    return value;
}
GridTemporalText EngineAdapter::gridTemporalText(const QString& kind, const QDateTime& picked) {
    const auto bytes = kind.toUtf8();
    const auto date = picked.date();
    const auto time = picked.time();
    const GridDateTimeDto parts{date.year(),
                                static_cast<uint32_t>(date.month()),
                                static_cast<uint32_t>(date.day()),
                                static_cast<uint32_t>(time.hour()),
                                static_cast<uint32_t>(time.minute()),
                                static_cast<uint32_t>(time.second())};
    const auto dto = grid_temporal_text_policy(utf8View(bytes), parts);
    return {fromRust(dto.text), fromRust(dto.error)};
}
GridPastePlan EngineAdapter::gridPastePlan(const QString& text, int top, int left, int rows,
                                           int columns, int gridRows, int gridColumns) {
    const auto unsignedValue = [](int value) { return static_cast<uint32_t>(std::max(0, value)); };
    const auto dto = grid_paste_plan(toRust(text), unsignedValue(top), unsignedValue(left),
                                     unsignedValue(rows), unsignedValue(columns),
                                     unsignedValue(gridRows), unsignedValue(gridColumns));
    GridPastePlan plan{fromRust(dto.error), {}};
    plan.cells.reserve(static_cast<qsizetype>(dto.texts.size()));
    for (std::size_t i = 0; i < dto.texts.size(); ++i)
        plan.cells.push_back({static_cast<int>(dto.rows[i]), static_cast<int>(dto.columns[i]),
                              fromRust(dto.texts[i])});
    return plan;
}
GridSetValue EngineAdapter::gridSetValue(const QString& kind, const QString& driver,
                                         const QString& databaseType, bool inserted,
                                         std::optional<bool> nullable) {
    GridSetValueRequestDto request;
    request.kind = toRust(kind);
    request.driver = toRust(driver);
    request.database_type = toRust(databaseType);
    request.inserted = inserted;
    request.nullable_known = nullable.has_value();
    request.nullable = nullable.value_or(false);
    const auto dto = grid_set_value_policy(std::move(request));
    return {fromRust(dto.outcome), fromRust(dto.text), fromRust(dto.expression),
            fromRust(dto.error)};
}
const ProfileTagOptions& EngineAdapter::profileTagOptions() {
    static const ProfileTagOptions options = [] {
        const auto dto = profile_tag_options();
        auto choices = [](const auto& values) {
            QList<CodeLabel> output;
            for (const auto& value : values)
                output.append({fromRust(value.code), fromRust(value.label)});
            return output;
        };
        QHash<QString, QString> sessionSafety;
        QSet<QString> sessionLocking;
        for (const auto& rule : dto.session_safety) {
            sessionSafety.insert(fromRust(rule.code), fromRust(rule.unavailable));
            if (rule.locks_session)
                sessionLocking.insert(fromRust(rule.code));
        }
        return ProfileTagOptions{choices(dto.environments),
                                 choices(dto.colors),
                                 choices(dto.safety_levels),
                                 choices(dto.safety_names),
                                 choices(dto.assistant_access),
                                 fromRust(dto.labelled_environment),
                                 sessionSafety,
                                 sessionLocking,
                                 int(dto.max_environment_label_bytes)};
    }();
    return options;
}
bool EngineAdapter::sidebarChildVisible(const QString& parentKind, const QString& kind) {
    static QMutex mutex;
    static QHash<std::pair<QString, QString>, bool> cache;
    const QMutexLocker lock(&mutex);
    const auto key = std::pair{parentKind, kind};
    if (const auto found = cache.constFind(key); found != cache.cend())
        return *found;
    const auto parentBytes = parentKind.toUtf8();
    const auto kindBytes = kind.toUtf8();
    const bool visible = sidebar_child_visible_policy(utf8View(parentBytes), utf8View(kindBytes));
    cache.insert(key, visible);
    return visible;
}
bool EngineAdapter::relationSubtypeHasHistory(const QString& subtype) {
    static QMutex mutex;
    static QHash<QString, bool> cache;
    const QMutexLocker lock(&mutex);
    if (const auto found = cache.constFind(subtype); found != cache.cend())
        return *found;
    const auto bytes = subtype.toUtf8();
    const bool history = relation_subtype_history_policy(utf8View(bytes));
    cache.insert(subtype, history);
    return history;
}
bool EngineAdapter::navigatorObjectVisible(const QString& driver, bool showSystemSchemas,
                                           const QString& qualifiedName) {
    const auto driverBytes = driver.toUtf8();
    const auto nameBytes = qualifiedName.toUtf8();
    return navigator_object_visible_policy(utf8View(driverBytes), showSystemSchemas,
                                           utf8View(nameBytes));
}
bool EngineAdapter::systemSchemaNode(const QString& kind, const QString& name) {
    const auto kindBytes = kind.toUtf8(), nameBytes = name.toUtf8();
    return system_schema_node_policy(utf8View(kindBytes), utf8View(nameBytes));
}
bool EngineAdapter::systemSchemasHidden(const QString& driver, bool showSystemSchemas) {
    const auto bytes = driver.toUtf8();
    return system_schemas_hidden_policy(utf8View(bytes), showSystemSchemas);
}
bool EngineAdapter::appearanceThemeValid(const QString& theme) {
    const auto bytes = theme.toUtf8();
    return appearance_theme_valid(utf8View(bytes));
}
StatementPlan EngineAdapter::statementPlan(const QString& sql, quint64 start, quint64 end,
                                           const QString& driver, const QString& sqlMode) {
    const auto bytes = sql.toUtf8(), driverBytes = driver.toUtf8(), modeBytes = sqlMode.toUtf8();
    const auto dto =
        sql_statement_plan(utf8View(bytes), start, end, utf8View(driverBytes), utf8View(modeBytes));
    StatementPlan plan{dto.valid, fromRust(dto.error), {}};
    plan.statements.reserve(static_cast<qsizetype>(dto.statements.size()));
    for (const auto& statement : dto.statements)
        plan.statements.push_back({statement.start, statement.end, fromRust(statement.label)});
    return plan;
}
ValuePreview EngineAdapter::valuePreview(const QByteArray& bytes, bool binary,
                                         const QString& type) {
    const auto source = value_preview(bridge_detail::byteView(bytes), binary, toRust(type));
    ValuePreview preview{fromRust(source.kind),
                         fromRust(source.summary),
                         fromRust(source.pretty),
                         fromRust(source.minified),
                         fromRust(source.image_format),
                         {},
                         {},
                         0};
    preview.nodes.reserve(static_cast<qsizetype>(source.nodes.size()));
    for (const auto& node : source.nodes)
        preview.nodes.append({static_cast<qsizetype>(node.parent), fromRust(node.key),
                              fromRust(node.value), fromRust(node.kind)});
    preview.pageImage = QByteArray(reinterpret_cast<const char*>(source.page_image.data()),
                                   static_cast<qsizetype>(source.page_image.size()));
    preview.pdfPages = static_cast<int>(source.pdf_pages);
    return preview;
}
PdfPage EngineAdapter::pdfPage(const QByteArray& bytes, int number) {
    const auto page =
        pdf_page_image(bridge_detail::byteView(bytes), static_cast<size_t>(qMax(0, number)));
    return {QByteArray(reinterpret_cast<const char*>(page.png.data()),
                       static_cast<qsizetype>(page.png.size())),
            fromRust(page.error)};
}
QString EngineAdapter::saveValueToFile(quint64 query, quint64 handle, const QString& path) {
    const auto bytes = path.toUtf8();
    auto reply = save_value_to_file(*d_->engine, query, handle, utf8View(bytes));
    return reply.accepted ? QString() : fromRust(reply.error);
}
}
