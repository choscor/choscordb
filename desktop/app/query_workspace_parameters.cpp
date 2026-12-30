#include "app/query_workspace.h"
#include "bridge/query_parameters.h"
#include "widgets/query_parameters_dialog/query_parameters_dialog.h"

namespace choscordb {
std::optional<QString> QueryWorkspace::withParameterValues(const QString& sql, quint64 connection,
                                                           const QString& accept) {
    const auto driver = driverForConnection(connection);
    const auto mode = sqlModeForConnection(connection);
    auto parameters = QueryParameters::find(sql, driver, mode);
    if (parameters.isEmpty())
        return sql;
    for (auto& parameter : parameters)
        if (const auto last = parameterValues_.constFind(parameter.name);
            last != parameterValues_.cend())
            parameter = *last;
    QueryParametersDialog dialog(
        parameters, accept,
        [sql, driver, mode](const QList<QueryParameter>& values) {
            return QueryParameters::apply(sql, values, driver, mode);
        },
        widgets_.dialogParent);
    if (dialog.exec() != QDialog::Accepted)
        return std::nullopt;
    for (const auto& value : dialog.values())
        parameterValues_.insert(value.name, value);
    return dialog.sql();
}
bool QueryWorkspace::askForParameters(QString& sql, SqlSelection& range, quint64 connection) {
    const auto bytes = sql.toUtf8();
    const auto start = qsizetype(range.start), end = qsizetype(range.end);
    const auto statement = QString::fromUtf8(bytes.mid(start, end - start));
    const auto filled = withParameterValues(statement, connection, tr("Run"));
    if (!filled)
        return false;
    if (*filled == statement)
        return true;
    const auto text = filled->toUtf8();
    sql = QString::fromUtf8(bytes.first(start) + text + bytes.sliced(end));
    range = EngineAdapter::executionRange(
        sql, range.start, range.start, range.start + quint64(text.size()), RunScope::Current,
        driverForConnection(connection), sqlModeForConnection(connection));
    return range.valid;
}
}
