#include "bridge/engine_adapter_p.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::profileDto;
using engine_adapter_detail::savedProfile;
using engine_adapter_detail::utf8View;

bool EngineAdapter::connectionUrlDetected(const QString& text) {
    const auto bytes = text.toUtf8();
    return profile_url_detected(utf8View(bytes));
}

ConnectionUrlFill EngineAdapter::fillFromConnectionUrl(const SavedProfile& current,
                                                       const QString& url) {
    const auto bytes = url.toUtf8();
    const auto filled = profile_draft_from_url(profileDto(current), utf8View(bytes));
    return {savedProfile(filled.profile), fromRust(filled.password), fromRust(filled.ssh_secret),
            fromRust(filled.notes), fromRust(filled.error)};
}
}
