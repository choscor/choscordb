#pragma once

#include <QByteArray>
#include <QString>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <variant>
namespace choscordb {
struct DeferredValue {
    quint64 handle;
    quint64 bytes;
    QString type;
    bool fallback = false;
};
struct FallbackText {
    QString text;
    QString databaseType;
};
struct UnavailableValue {
    QString databaseType;
    QString reason;
};
struct DecimalValue {
    QString text;
};
using Cell = std::variant<std::monostate, bool, qint64, double, DecimalValue, QString, QByteArray,
                          DeferredValue, FallbackText, UnavailableValue>;
struct ResultColumn {
    QString name;
    QString databaseType;
    std::optional<quint32> precision;
    std::optional<qint32> scale;
    QString timezone;
    std::optional<bool> nullable;
};
enum class GridCell : uint8_t { Value, Binary, Deferred, FallbackText, Unavailable };
inline constexpr std::size_t GridCellKinds = std::size_t(GridCell::Unavailable) + 1;
struct GridCellPolicy {
    bool inlineEditable = false, blocksRowDelete = false, blocksRowDuplicate = false,
         duplicateRequiresLoad = false;
};
}
