#include "app/result_filter_bar.h"
#include "design_system/field/field.h"
#include "widgets/filter_field/filter_field.h"
#include <QLabel>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
ResultFilterBar::ResultFilterBar(QWidget* parent) : QWidget(parent) {
    setObjectName("resultFilterBar");
    setAccessibleName(tr("Result filters"));
    auto* root = new QVBoxLayout(this);
    root->setContentsMargins(0, 0, 0, 0);
    sql_ = new FilterField(this, design::FieldSize::Small);
    sql_->setObjectName("resultFilterSql");
    sql_->setAccessibleName(tr("SQL filter expression"));
    sql_->setPlaceholderText(tr("Filter rows, for example total > 100…"));
    sql_->setToolTip(
        tr("A SQLite condition for the loaded results. Do not type WHERE. Return applies it."));
    clear_ = sql_->findChild<QPushButton*>();
    clear_->setObjectName("resultFilterClear");
    validation_ = new design::FieldValidation(sql_, this);
    auto* error = validation_->findChild<QLabel*>();
    error->setObjectName("resultFilterError");
    error->setAccessibleName(tr("Filter validation"));
    root->addWidget(validation_);
    connect(sql_, &QLineEdit::textChanged, this, [this] { showValidationError({}); });
    connect(sql_, &QLineEdit::returnPressed, this, &ResultFilterBar::submit);
    connect(sql_, &FilterField::cleared, this, [this] {
        loadDraft({});
        emit clearRequested();
    });
    refreshActions();
}

void ResultFilterBar::setColumns(const std::vector<ResultColumn>& columns) {
    hasColumns_ = !columns.empty();
    refreshActions();
}

QList<ResultFilterCondition> ResultFilterBar::conditions() const {
    const auto draft = EngineAdapter::resultFilterDraft(sql_->text());
    return draft.condition ? QList<ResultFilterCondition>{*draft.condition}
                           : QList<ResultFilterCondition>{};
}

void ResultFilterBar::submit() {
    if (busy_ || !hasColumns_)
        return;
    const auto error = EngineAdapter::resultFilterDraft(sql_->text()).error;
    showValidationError(error);
    if (!error.isEmpty())
        return;
    emit applyRequested(conditions());
}

void ResultFilterBar::refreshActions() {
    sql_->setReadOnly(busy_);
    sql_->setEnabled(hasColumns_);
    clear_->setEnabled(!busy_);
}

void ResultFilterBar::setBusy(bool busy) {
    busy_ = busy;
    refreshActions();
}

void ResultFilterBar::setExpression(const QString& expression) {
    sql_->setText(expression);
    showValidationError({});
}

bool ResultFilterBar::draftMatches(const QList<ResultFilterCondition>& filters) const {
    return conditions() == filters;
}

void ResultFilterBar::markApplied(const QList<ResultFilterCondition>& filters) {
    applied_ = filters;
    refreshActions();
}

void ResultFilterBar::loadDraft(const QList<ResultFilterCondition>& filters) {
    sql_->setText(!filters.isEmpty() && filters.first().operation == "sql" ? filters.first().value
                                                                           : QString{});
    showValidationError({});
    refreshActions();
}

void ResultFilterBar::reset() {
    applied_.clear();
    loadDraft({});
    setColumns({});
}

void ResultFilterBar::showValidationError(const QString& error) {
    validation_->setError(error);
}

bool ResultFilterBar::inUse() const {
    return hasColumns_ || !sql_->text().isEmpty() || !validation_->error().isEmpty();
}

void ResultFilterBar::focusExpression() {
    sql_->setFocus(Qt::ShortcutFocusReason);
    sql_->selectAll();
}

void ResultFilterBar::restoreApplied() {
    loadDraft(applied_);
}
}
