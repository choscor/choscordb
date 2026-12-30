#pragma once
#include <QList>
#include <QString>
namespace choscordb {
struct QueryParameterKind {
    QString code, label;
    bool takesValue = true;
};
struct QueryParameter {
    QString name, kind, text;
};
struct ParameterizedSql {
    QString sql, parameter, error;
    bool valid() const { return error.isEmpty(); }
};
class QueryParameters final {
  public:
    static QList<QueryParameterKind> kinds();
    static QList<QueryParameter> find(const QString& sql, const QString& driver,
                                      const QString& sqlMode);
    static ParameterizedSql apply(const QString& sql, const QList<QueryParameter>& values,
                                  const QString& driver, const QString& sqlMode);
};
}
