#include "bridge/query_parameters.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
namespace choscordb {
using bridge_detail::fromRust;
using bridge_detail::toRust;
using bridge_detail::utf8View;
QList<QueryParameterKind> QueryParameters::kinds() {
    QList<QueryParameterKind> result;
    for (const auto& kind : sql_parameter_kinds())
        result.append({fromRust(kind.code), fromRust(kind.label), kind.takes_value});
    return result;
}
QList<QueryParameter> QueryParameters::find(const QString& sql, const QString& driver,
                                            const QString& sqlMode) {
    QList<QueryParameter> result;
    const auto bytes = sql.toUtf8();
    for (const auto& parameter : sql_parameters(utf8View(bytes), toRust(driver), toRust(sqlMode)))
        result.append(QueryParameter{fromRust(parameter.name), fromRust(parameter.kind), {}});
    return result;
}
ParameterizedSql QueryParameters::apply(const QString& sql, const QList<QueryParameter>& values,
                                        const QString& driver, const QString& sqlMode) {
    rust::Vec<SqlParameterDto> parameters;
    parameters.reserve(static_cast<size_t>(values.size()));
    for (const auto& value : values)
        parameters.push_back({toRust(value.name), toRust(value.kind), toRust(value.text)});
    const auto bytes = sql.toUtf8();
    const auto result = sql_apply_parameters(utf8View(bytes), std::move(parameters), toRust(driver),
                                             toRust(sqlMode));
    return {fromRust(result.sql), fromRust(result.parameter), fromRust(result.error)};
}
}
