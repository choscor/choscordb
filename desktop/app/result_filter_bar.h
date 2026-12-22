#pragma once
#include "bridge/engine_adapter.h"
#include "models/result_table_model.h"
#include <QWidget>
#include <vector>

class QPushButton;

namespace choscordb::design {
class FieldValidation;
}

namespace choscordb {
class FilterField;
class ResultFilterBar final : public QWidget {
    Q_OBJECT
  public:
    explicit ResultFilterBar(QWidget* parent = nullptr);
    void setColumns(const std::vector<ResultColumn>& columns);
    QList<ResultFilterCondition> conditions() const;
    bool draftMatches(const QList<ResultFilterCondition>& conditions) const;
    void setBusy(bool busy);
    void setExpression(const QString& expression);
    void reset();
    void markApplied(const QList<ResultFilterCondition>& conditions);
    void restoreApplied();
    void showValidationError(const QString& error);
    bool inUse() const;
    void focusExpression();

  signals:
    void applyRequested(const QList<choscordb::ResultFilterCondition>& conditions);
    void clearRequested();

  private:
    void submit();
    void loadDraft(const QList<ResultFilterCondition>& conditions);
    void refreshActions();
    FilterField* sql_;
    QPushButton* clear_;
    design::FieldValidation* validation_;
    bool busy_ = false;
    bool hasColumns_ = false;
    QList<ResultFilterCondition> applied_;
};
}
