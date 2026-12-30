#include "bridge/engine_adapter_p.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::toRust;
namespace {
DataSearchRequestDto requestDto(const DataSearchRequest& request) {
    DataSearchRequestDto dto;
    dto.text = toRust(request.text);
    dto.mode = toRust(request.mode);
    dto.match_case = request.matchCase;
    dto.scope.schema = toRust(request.scope.schema);
    dto.scope.table = toRust(request.scope.table);
    dto.include_views = request.includeViews;
    dto.time_limit = toRust(request.timeLimit);
    return dto;
}
}
QList<DataSearchMode> EngineAdapter::dataSearchModes() {
    QList<DataSearchMode> modes;
    for (const auto& mode : data_search_modes())
        modes.append({fromRust(mode.code), fromRust(mode.label), mode.uses_case});
    return modes;
}
QList<CodeLabel> EngineAdapter::dataSearchTimeLimits() {
    QList<CodeLabel> limits;
    for (const auto& limit : data_search_time_limits())
        limits.append({fromRust(limit.code), fromRust(limit.label)});
    return limits;
}
QList<DataSearchScope> EngineAdapter::dataSearchScopes(const QList<DataSearchPathStep>& path) {
    rust::Vec<rust::String> kinds, names;
    for (const auto& step : path) {
        kinds.push_back(toRust(step.kind));
        names.push_back(toRust(step.name));
    }
    QList<DataSearchScope> scopes;
    for (const auto& scope : data_search_scopes(std::move(kinds), std::move(names)))
        scopes.append({fromRust(scope.label), fromRust(scope.schema), fromRust(scope.table)});
    return scopes;
}
QString EngineAdapter::dataSearchError(const DataSearchRequest& request) {
    return fromRust(data_search_error(requestDto(request)));
}
std::optional<quint64> EngineAdapter::startDataSearch(quint64 connection,
                                                      const DataSearchRequest& request,
                                                      QString* error) {
    const auto reply = start_data_search(*d_->engine, connection, requestDto(request));
    if (!reply.accepted) {
        if (error)
            *error = fromRust(reply.error);
        return std::nullopt;
    }
    return reply.id;
}
}
