#pragma once

#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QCoreApplication>

namespace choscordb::query_workspace_detail {
inline constexpr auto nextEditRequestToken = &nextRequestToken;
inline constexpr auto text = &bridge_detail::fromRust;
inline QString failureText(const BridgeEvent& event) {
    return event.vendor_code.empty()
               ? text(event.error)
               : QCoreApplication::translate("choscordb::QueryWorkspace", "%1 [Code: %2]")
                     .arg(text(event.error), text(event.vendor_code));
}
}
