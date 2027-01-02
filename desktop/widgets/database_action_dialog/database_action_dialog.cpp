#include "widgets/database_action_dialog/database_action_dialog.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "design_system/text/text.h"
#include "design_system/text_area/text_area_style.h"
#include <QComboBox>
#include <QFormLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
}
DatabaseActionDialog::DatabaseActionDialog(EngineAdapter* adapter, quint64 connection,
                                           const QString& connectionName, const QString& driver,
                                           const DatabaseList& databases, QWidget* parent)
    : DialogShell(parent), adapter_(adapter), connection_(connection),
      connectionName_(connectionName), driver_(driver), current_(databases.current),
      kinds_(EngineAdapter::databaseActionKinds(driver)) {
    setObjectName("databaseActionDialog");
    setWindowTitle(tr("Manage databases"));
    setAppModal();
    resize(design::dialogInitialSize(design::DialogSize::Form));
    auto* sections = createSections();
    sections->addHeader(windowTitle(), tr("Close database actions"));
    auto* bodyLayout = sections->bodyLayout();
    auto* body = bodyLayout->parentWidget();

    kind_ = new QComboBox(this);
    kind_->setObjectName("databaseActionKind");
    for (const auto& kind : kinds_)
        kind_->addItem(kind.label, kind.code);
    target_ = new QComboBox(this);
    target_->setObjectName("databaseActionTarget");
    for (const auto& choice : databases.choices)
        if (choice.code != databases.current)
            target_->addItem(choice.label, choice.code);
    const auto lineEdit = [this](const char* name) {
        auto* edit = new QLineEdit(this);
        edit->setObjectName(name);
        connect(edit, &QLineEdit::textChanged, this, &DatabaseActionDialog::edited);
        return edit;
    };
    name_ = lineEdit("databaseActionName");
    newName_ = lineEdit("databaseActionNewName");
    encoding_ = lineEdit("databaseActionEncoding");
    collation_ = lineEdit("databaseActionCollation");
    confirmation_ = lineEdit("databaseActionConfirm");
    form_ = sections->addForm();
    const auto row = [this, sections](const QString& label, QWidget* field,
                                      design::FieldNeed need = design::FieldNeed::Required) {
        auto* validation = new design::FieldValidation(field, this);
        validations_.insert(field, validation);
        sections->addFormRow(form_, label, validation, need);
    };
    row(tr("Action"), kind_);
    row(tr("Database"), target_);
    row(tr("Name"), name_);
    row(tr("New name"), newName_);
    row(tr("Encoding"), encoding_, design::FieldNeed::Optional);
    row(tr("Collation"), collation_, design::FieldNeed::Optional);
    row(tr("Type the name"), confirmation_);
    warning_ = createDescription({}, body);
    warning_->setObjectName("databaseActionWarning");
    bodyLayout->addWidget(warning_);
    addSqlPreview(*bodyLayout);

    statusLine_ = sections->addStatusLine();
    statusLine_->setObjectName("databaseActionStatusLine");
    cancel_ = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    cancel_->setObjectName("databaseActionCancel");
    apply_ = sections->addAction(design::DialogActionRole::Primary, tr("Apply"));
    apply_->setObjectName("databaseActionApply");
    connect(cancel_, &QPushButton::clicked, this, &DatabaseActionDialog::reject);
    connect(apply_, &QPushButton::clicked, this, &DatabaseActionDialog::apply);
    connect(kind_, &QComboBox::currentIndexChanged, this, &DatabaseActionDialog::updateFields);
    connect(target_, &QComboBox::currentIndexChanged, this, &DatabaseActionDialog::edited);
    connect(adapter, &EngineAdapter::eventReady, this, &DatabaseActionDialog::handleEvent);
    updateFields();
}
void DatabaseActionDialog::addSqlPreview(QVBoxLayout& layout) {
    auto* body = layout.parentWidget();
    layout.addWidget(createDescription(tr("SQL to execute"), body));
    sqlPreview_ = new QPlainTextEdit(body);
    sqlPreview_->setObjectName("databaseActionSql");
    sqlPreview_->setAccessibleName(tr("SQL preview"));
    design::configureCodePreview(*sqlPreview_);
    sqlPreview_->setPlaceholderText(tr("Complete the fields to see the SQL."));
    layout.addWidget(sqlPreview_);
}
DatabaseActionKindInfo DatabaseActionDialog::kind() const {
    const auto index = kind_->currentIndex();
    return index >= 0 && index < kinds_.size() ? kinds_.at(index) : DatabaseActionKindInfo{};
}
DatabaseAction DatabaseActionDialog::action() const {
    const auto selected = kind();
    return {driver_,
            selected.code,
            current_,
            selected.existing ? target_->currentData().toString() : name_->text(),
            newName_->text(),
            encoding_->text(),
            collation_->text(),
            confirmation_->text()};
}
void DatabaseActionDialog::showRow(QWidget* field, bool visible) {
    form_->setRowVisible(validations_.value(field), visible);
}
QWidget* DatabaseActionDialog::fieldFor(DatabaseActionField field) const {
    switch (field) {
    case DatabaseActionField::Name:
        return kind().existing ? static_cast<QWidget*>(target_) : name_;
    case DatabaseActionField::NewName:
        return newName_;
    case DatabaseActionField::Encoding:
        return encoding_;
    case DatabaseActionField::Collation:
        return collation_;
    case DatabaseActionField::Confirmation:
        return confirmation_;
    case DatabaseActionField::Action:
        break;
    }
    return kind_;
}
void DatabaseActionDialog::updateFields() {
    const auto selected = kind();
    showRow(target_, selected.existing);
    showRow(name_, !selected.existing);
    showRow(newName_, selected.newName);
    showRow(encoding_, selected.encoding);
    showRow(collation_, selected.collation);
    showRow(confirmation_, selected.confirmation);
    edited();
}
void DatabaseActionDialog::edited() {
    showStatus({}, false, false);
    updateReview();
}
void DatabaseActionDialog::updateReview() {
    const auto plan = EngineAdapter::databaseActionPlan(action(), connectionName_);
    warning_->setText(plan.warning);
    warning_->setVisible(!plan.warning.isEmpty());
    design::showCodePreview(*sqlPreview_, plan.sql);
    auto* field = fieldFor(plan.field);
    for (auto [control, validation] : validations_.asKeyValueRange()) {
        validation->setEnabled(!isApplying());
        validation->setError(control == field && !plan.missing ? plan.error : QString());
    }
    if (auto* line = qobject_cast<QLineEdit*>(field); line && plan.missing)
        line->setPlaceholderText(plan.error);
    apply_->setEnabled(!isApplying() && !plan.sql.isEmpty());
    cancel_->setEnabled(!isApplying());
}
void DatabaseActionDialog::apply() {
    if (!adapter_ || isApplying())
        return;
    applyToken_ = nextRequestToken();
    QString error;
    if (!adapter_->applyDatabaseAction(connection_, action(), applyToken_, &error)) {
        applyToken_ = 0;
        showStatus(error, true, false);
        updateReview();
        return;
    }
    showStatus(tr("Applying the database change…"), false, true);
    updateReview();
}
void DatabaseActionDialog::handleEvent(const BridgeEvent& value) {
    if (value.id != connection_ || !isApplying())
        return;
    const auto kindName = fromRust(value.kind);
    if (kindName == "disconnected") {
        applyToken_ = 0;
        showStatus(tr("The connection closed before the change completed. Its outcome is "
                      "unknown."),
                   true, false);
        updateReview();
        return;
    }
    if (value.request_token != applyToken_ ||
        (kindName != "edit_applied" && kindName != "edit_failed"))
        return;
    applyToken_ = 0;
    if (kindName == "edit_failed") {
        showStatus(fromRust(value.error), true, false);
        updateReview();
        return;
    }
    const auto plan = EngineAdapter::databaseActionPlan(action(), connectionName_);
    emit applied(connection_, kind().label);
    closeWithSuccess(plan.doneTitle, plan.doneMessage);
}
void DatabaseActionDialog::showStatus(const QString& message, bool error, bool busy) {
    statusLine_->setBusy(busy);
    statusLine_->setState(error ? design::StatusLine::State::Error
                                : design::StatusLine::State::Neutral);
    statusLine_->setMessage(message);
    statusLine_->setVisible(!message.isEmpty());
}
void DatabaseActionDialog::reject() {
    if (!isApplying())
        DialogShell::reject();
}
}
