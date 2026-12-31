#include "bridge/engine_adapter_p.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::savedProfile;
using engine_adapter_detail::utf8View;
DataFile EngineAdapter::dataFile(const QString& path) {
    const auto bytes = path.toUtf8();
    const auto file = data_file(utf8View(bytes));
    return {savedProfile(file.profile), fromRust(file.object), fromRust(file.label),
            fromRust(file.error)};
}
QString EngineAdapter::dataFilePath(const QString& profileId) {
    const auto bytes = profileId.toUtf8();
    return fromRust(data_file_path(utf8View(bytes)));
}
bool EngineAdapter::isDataFile(const QString& path) {
    const auto bytes = path.toUtf8();
    return data_file_supported(utf8View(bytes));
}
QString EngineAdapter::dataFilePatterns() {
    return fromRust(data_file_patterns());
}
QString EngineAdapter::unsavedProfileName(const QString& profileId) {
    const auto bytes = profileId.toUtf8();
    return fromRust(unsaved_profile_name(utf8View(bytes)));
}
}
