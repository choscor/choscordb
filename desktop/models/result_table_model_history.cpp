#include "bridge/grid_edit_history.h"
#include "models/result_table_model.h"
#include "models/result_table_model_p.h"
#include <algorithm>
#include <limits>
#include <ranges>
#include <utility>

namespace choscordb {
using result_model_detail::AllocationCounter;

QString ResultTableModel::undoLabel() const {
    return history_->undoLabel();
}
QString ResultTableModel::redoLabel() const {
    return history_->redoLabel();
}
void ResultTableModel::clearHistory() {
    history_->clear();
    steps_.clear();
}
ResultTableModel::EditStep& ResultTableModel::startStep() {
    return recording_.emplace();
}
void ResultTableModel::finishStep(GridHistoryAction action) {
    auto step = std::exchange(recording_, std::nullopt);
    if (!step || step->changes.empty())
        return;
    const auto recorded = history_->record(action, step->bytes);
    for (const auto id : recorded.dropped)
        steps_.erase(id);
    if (recorded.id)
        steps_.emplace(recorded.id, std::move(step->changes));
}
void ResultTableModel::recordCell(int row, int column, const Cell& next) {
    if (!recording_)
        return;
    const auto* current = edit(row, column);
    AllocationCounter bytes{std::numeric_limits<std::size_t>::max()};
    bytes.add(sizeof(EditChange) + 2 * sizeof(Cell));
    result_model_detail::countCell(bytes, rows_[row][column]);
    result_model_detail::countCell(bytes, next);
    if (current)
        bytes.add(current->bytes);
    recording_->bytes += bytes.bytes;
    recording_->changes.emplace_back(std::in_place_type<CellChange>, row, column,
                                     rows_[row][column],
                                     current ? std::optional(*current) : std::nullopt);
}
std::size_t ResultTableModel::rowBytes(int row) const {
    AllocationCounter bytes{std::numeric_limits<std::size_t>::max()};
    bytes.add(result_model_detail::insertedRowBytes(columns_.size()));
    for (std::size_t column = 0; column < columns_.size(); ++column) {
        result_model_detail::countCell(bytes, rows_[row][column]);
        bytes.add(editBytes(row, static_cast<int>(column)));
    }
    return bytes.bytes;
}
void ResultTableModel::recordAddedRow() {
    if (!recording_)
        return;
    recording_->bytes += sizeof(EditChange) + rowBytes(rowCount() - 1);
    recording_->changes.emplace_back(std::in_place_type<RowChange>, rowCount() - 1, true);
}
void ResultTableModel::exchangeCell(CellChange& change) {
    std::swap(rows_[change.row][change.column], change.value);
    const auto key = cellKey(change.row, change.column);
    std::optional<CellEdit> current;
    if (auto held = edits_.extract(key)) {
        stagedBytes_ -= held.mapped().bytes;
        current = std::move(held.mapped());
    }
    if (change.edit) {
        stagedBytes_ += change.edit->bytes;
        edits_.emplace(key, std::move(*change.edit));
    }
    change.edit = std::move(current);
}
void ResultTableModel::shiftEdits(std::size_t from, bool down) {
    const auto move = [this](std::size_t source, std::size_t target) {
        for (std::size_t column = 0; column < columns_.size(); ++column)
            if (auto moved = edits_.extract(cellKey(source, column))) {
                moved.key() = cellKey(target, column);
                edits_.insert(std::move(moved));
            }
    };
    if (down)
        for (auto row = rows_.size(); row > from; --row)
            move(row - 1, row);
    else
        for (auto row = from + 1; row < rows_.size(); ++row)
            move(row, row - 1);
}
void ResultTableModel::exchangeRow(RowChange& change) {
    const auto row = static_cast<std::size_t>(change.row);
    if (change.present) {
        beginRemoveRows({}, change.row, change.row);
        stagedBytes_ -= result_model_detail::insertedRowBytes(columns_.size());
        for (std::size_t column = 0; column < columns_.size(); ++column)
            if (auto held = edits_.extract(cellKey(row, column))) {
                stagedBytes_ -= held.mapped().bytes;
                change.edits.emplace_back(column, std::move(held.mapped()));
            }
        shiftEdits(row, false);
        --insertedCount_;
        change.cells = std::move(rows_[row]);
        rows_.erase(rows_.begin() + change.row);
        inserted_.erase(inserted_.begin() + change.row);
        deleted_.erase(deleted_.begin() + change.row);
        change.present = false;
        endRemoveRows();
        return;
    }
    beginInsertRows({}, change.row, change.row);
    stagedBytes_ += result_model_detail::insertedRowBytes(columns_.size());
    shiftEdits(row, true);
    for (auto& [column, held] : change.edits) {
        stagedBytes_ += held.bytes;
        edits_.emplace(cellKey(row, column), std::move(held));
    }
    change.edits.clear();
    ++insertedCount_;
    rows_.insert(rows_.begin() + change.row, std::exchange(change.cells, {}));
    inserted_.insert(inserted_.begin() + change.row, true);
    deleted_.insert(deleted_.begin() + change.row, false);
    change.present = true;
    endInsertRows();
}
void ResultTableModel::exchangeDeleted(int row) {
    deleted_[row] ? --deletedCount_ : ++deletedCount_;
    deleted_[row] = !deleted_[row];
    if (columnCount())
        emit dataChanged(index(row, 0), index(row, columnCount() - 1));
}
void ResultTableModel::exchangeStaged(StagedChange& change) {
    beginResetModel();
    if (change.discarded)
        std::swap(editedOriginals_, change.changedRows);
    for (auto& [row, cells] : editedOriginals_)
        std::swap(rows_[row], cells);
    if (!change.discarded)
        std::swap(editedOriginals_, change.changedRows);
    std::vector<Row> added(
        std::make_move_iterator(rows_.begin() + std::ptrdiff_t(originalRowCount_)),
        std::make_move_iterator(rows_.end()));
    rows_.resize(originalRowCount_);
    std::ranges::move(change.addedRows, std::back_inserter(rows_));
    change.addedRows = std::move(added);
    std::swap(edits_, change.edits);
    std::swap(stagedBytes_, change.stagedBytes);
    std::swap(insertedCount_, change.insertedCount);
    std::swap(deletedCount_, change.deletedCount);
    change.deleted.resize(rows_.size(), false);
    std::swap(deleted_, change.deleted);
    inserted_.assign(rows_.size(), false);
    std::fill(inserted_.begin() + std::ptrdiff_t(originalRowCount_), inserted_.end(), true);
    change.discarded = !change.discarded;
    endResetModel();
}
void ResultTableModel::discardEdits() {
    auto& step = startStep();
    if (hasPendingEdits()) {
        StagedChange change;
        step.bytes = stagedBytes_ + sizeof(EditChange) + deleted_.size() / 8 +
                     editedOriginals_.size() * (sizeof(Row) + columns_.size() * sizeof(Cell));
        exchangeStaged(change);
        step.changes.emplace_back(std::in_place_type<StagedChange>, std::move(change));
    }
    finishStep(GridHistoryAction::Discard);
    emit pendingEditsChanged(false);
}
void ResultTableModel::clearAppliedEdits() {
    StagedChange applied;
    exchangeStaged(applied);
    clearHistory();
    emit pendingEditsChanged(false);
}
QModelIndex ResultTableModel::undoEdit() {
    return replayStep(history_->undo(), true);
}
QModelIndex ResultTableModel::redoEdit() {
    return replayStep(history_->redo(), false);
}
QModelIndex ResultTableModel::replayStep(quint64 id, bool backward) {
    const auto found = steps_.find(id);
    if (found == steps_.end())
        return {};
    const auto target = replayChanges(found->second, backward);
    emit pendingEditsChanged(hasPendingEdits());
    return target;
}
QModelIndex ResultTableModel::replayChanges(std::vector<EditChange>& changes, bool backward) {
    int top = std::numeric_limits<int>::max(), left = top, bottom = -1, right = -1;
    QPersistentModelIndex target;
    const auto replay = [&](EditChange& change) {
        if (auto* cell = std::get_if<CellChange>(&change)) {
            exchangeCell(*cell);
            top = std::min(top, cell->row);
            bottom = std::max(bottom, cell->row);
            left = std::min(left, cell->column);
            right = std::max(right, cell->column);
        } else if (auto* row = std::get_if<RowChange>(&change)) {
            exchangeRow(*row);
            if (row->present)
                target = index(row->row, 0);
        } else if (const auto* deleted = std::get_if<DeletedChange>(&change)) {
            exchangeDeleted(deleted->row);
            target = index(deleted->row, 0);
        } else {
            exchangeStaged(std::get<StagedChange>(change));
        }
    };
    if (backward)
        for (auto& change : changes | std::views::reverse)
            replay(change);
    else
        for (auto& change : changes)
            replay(change);
    if (bottom < 0)
        return target;
    emit dataChanged(index(top, left), index(bottom, right));
    return index(top, left);
}
}
