#pragma once
#include "models/result_table_model.h"
#include <QArrayData>
#include <QByteArray>
#include <QString>
#include <algorithm>
#include <cstddef>

namespace choscordb::result_model_detail {
constexpr std::size_t QtHeaderBytes = sizeof(QArrayData) + alignof(std::max_align_t);
struct AllocationCounter {
    std::size_t limit = 0;
    std::size_t bytes = 0;
    bool add(std::size_t count, std::size_t width = 1) {
        if (width == 0)
            return true;
        if (count > (limit - bytes) / width)
            return false;
        bytes += count * width;
        return true;
    }
    bool string(const QString& text) {
        return text.isNull() || (add(QtHeaderBytes) &&
                                 add(std::max(text.capacity(), text.size()) + 1, sizeof(QChar)));
    }
    bool binary(const QByteArray& value) {
        return value.isNull() ||
               (add(QtHeaderBytes) && add(std::max(value.capacity(), value.size()) + 1));
    }
};
inline void countCell(AllocationCounter& count, const Cell& cell) {
    std::visit(
        [&count](const auto& value) {
            using T = std::decay_t<decltype(value)>;
            if constexpr (std::is_same_v<T, QString>)
                count.string(value);
            else if constexpr (std::is_same_v<T, DecimalValue>)
                count.string(value.text);
            else if constexpr (std::is_same_v<T, QByteArray>)
                count.binary(value);
            else if constexpr (std::is_same_v<T, DeferredValue>)
                count.string(value.type);
            else if constexpr (std::is_same_v<T, FallbackText>) {
                count.string(value.text);
                count.string(value.databaseType);
            } else if constexpr (std::is_same_v<T, UnavailableValue>) {
                count.string(value.databaseType);
                count.string(value.reason);
            }
        },
        cell);
}
inline std::size_t insertedRowBytes(std::size_t columns) {
    return columns * sizeof(Cell) + sizeof(ResultTableModel::Row) + 2;
}
}
