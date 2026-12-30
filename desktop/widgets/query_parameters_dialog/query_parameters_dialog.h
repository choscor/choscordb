#pragma once
#include "bridge/query_parameters.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include <functional>

class QComboBox;
class QFormLayout;
class QLineEdit;
class QScrollArea;
namespace choscordb {
namespace design {
class DialogSections;
class FieldValidation;
}
class QueryParametersDialog final : public DialogShell {
    Q_OBJECT
  public:
    using Apply = std::function<ParameterizedSql(const QList<QueryParameter>&)>;
    QueryParametersDialog(const QList<QueryParameter>& parameters, const QString& accept,
                          Apply apply, QWidget* parent = nullptr);
    QList<QueryParameter> values() const;
    QString sql() const { return sql_; }

  private:
    struct Row {
        QString name;
        QLineEdit* field = nullptr;
        QComboBox* kind = nullptr;
        design::FieldValidation* validation = nullptr;
    };
    void addRow(design::DialogSections& sections, const QueryParameter& parameter);
    void orderFocus();
    void fitRows();
    void syncKind(const Row& row);
    void submit();
    Apply apply_;
    QList<QueryParameterKind> kinds_;
    QList<Row> rows_;
    QScrollArea* scroll_ = nullptr;
    QFormLayout* form_ = nullptr;
    QString sql_;
};
}
