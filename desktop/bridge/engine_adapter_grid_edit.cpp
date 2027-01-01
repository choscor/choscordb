#include "bridge/cell_transport.h"
#include "bridge/engine_adapter_p.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <memory>
#include <utility>

namespace choscordb {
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
GridUndoRule EngineAdapter::gridUndoRule(const AppliedChanges& applied) {
    const auto rule = grid_undo_rule({applied.shown, applied.connected, applied.busy,
                                      applied.staged, applied.transactionActive});
    return {rule.offered, fromRust(rule.refusal)};
}
AppliedReport EngineAdapter::appliedReport(bool undone, const BridgeEvent& applied,
                                           const QString& undoError) {
    const auto report = grid_applied_report(
        undone, {applied.edit_affected_rows.data(), applied.edit_affected_rows.size()},
        toRust(undoError));
    return {fromRust(report.title), fromRust(report.text)};
}
}
