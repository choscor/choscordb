#pragma once

#include "bridge/rust_text.h"
#include <QString>
#include <optional>

namespace choscordb {
struct ObjectDisplayIdentity {
    QString name;
    std::optional<QString> schema;
};
inline ObjectDisplayIdentity objectDisplayIdentity(const QString& objectId,
                                                   const QString& qualifiedLabel) {
    const auto id = objectId.toUtf8();
    const auto label = qualifiedLabel.toUtf8();
    const auto display =
        object_display_identity_policy(bridge_detail::utf8View(id), bridge_detail::utf8View(label));
    ObjectDisplayIdentity result{bridge_detail::fromRust(display.name), {}};
    if (display.has_schema)
        result.schema = bridge_detail::fromRust(display.schema);
    return result;
}
inline QString objectTabTitle(const QString& objectId, const QString& qualifiedLabel) {
    return objectDisplayIdentity(objectId, qualifiedLabel).name;
}
}
