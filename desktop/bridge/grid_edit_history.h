#pragma once
#include "bridge/grid_edit_types.h"
#include "bridge/rust_text.h"
#include <QString>
#include <vector>

namespace choscordb {
struct GridHistoryRecord {
    quint64 id = 0;
    std::vector<quint64> dropped;
};

class GridEditHistory final {
  public:
    GridEditHistory() : history_(grid_history_new()) {}

    GridHistoryRecord record(GridHistoryAction action, quint64 bytes) {
        const auto dto =
            grid_history_record(*history_, static_cast<GridHistoryActionDto>(action), bytes);
        return {dto.id, {dto.dropped.begin(), dto.dropped.end()}};
    }
    quint64 undo() { return grid_history_undo(*history_); }
    quint64 redo() { return grid_history_redo(*history_); }
    QString undoLabel() const {
        return bridge_detail::fromRust(grid_history_labels(*history_).undo);
    }
    QString redoLabel() const {
        return bridge_detail::fromRust(grid_history_labels(*history_).redo);
    }
    void clear() { grid_history_clear(*history_); }

  private:
    rust::Box<RustGridHistory> history_;
};
}
