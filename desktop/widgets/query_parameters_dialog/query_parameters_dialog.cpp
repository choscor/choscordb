#include "widgets/query_parameters_dialog/query_parameters_dialog.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include <QComboBox>
#include <QFormLayout>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QVBoxLayout>
#include <algorithm>

namespace choscordb {
namespace {
constexpr int visibleRows = 6;
}
QueryParametersDialog::QueryParametersDialog(const QList<QueryParameter>& parameters,
                                             const QString& accept, Apply apply, QWidget* parent)
    : DialogShell(parent), apply_(std::move(apply)), kinds_(QueryParameters::kinds()) {
    setObjectName("queryParametersDialog");
    setWindowTitle(tr("Query parameters"));
    setAppModal();
    auto* sections = createSections();
    auto* heading = new design::Text(windowTitle(), sections->headerLayout()->parentWidget());
    heading->setTextStyle(design::TextStyle::Headline);
    sections->headerLayout()->addWidget(heading);
    auto* dismiss = sections->addDismissButton(tr("Close query parameters"));
    connect(dismiss, &QPushButton::clicked, this, &QDialog::reject);
    auto* bodyLayout = sections->bodyLayout();
    auto* content = new QWidget(this);
    auto* contentLayout = new QVBoxLayout(content);
    contentLayout->setContentsMargins(bodyLayout->contentsMargins());
    contentLayout->setSpacing(bodyLayout->spacing());
    bodyLayout->setContentsMargins({});
    auto* description = createDescription(
        tr("The query runs with these values. The SQL in the editor stays the same."), content);
    description->setWordWrap(true);
    contentLayout->addWidget(description);
    form_ = sections->addForm(contentLayout);
    form_->setLabelAlignment(Qt::AlignLeft | Qt::AlignTop);
    contentLayout->addStretch();
    for (const auto& parameter : parameters)
        addRow(*sections, parameter);
    scroll_ = design::DialogSections::createFormScroll(content, this);
    scroll_->setObjectName("queryParametersScroll");
    scroll_->viewport()->setAutoFillBackground(false);
    content->setAutoFillBackground(false);
    bodyLayout->addWidget(scroll_, 1);
    auto* cancel = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    cancel->setObjectName("queryParametersCancel");
    auto* run = sections->addAction(design::DialogActionRole::Primary, accept);
    run->setObjectName("queryParametersAccept");
    run->setDefault(true);
    connect(cancel, &QPushButton::clicked, this, &QDialog::reject);
    connect(run, &QPushButton::clicked, this, &QueryParametersDialog::submit);
    orderFocus();
    fitRows();
}
void QueryParametersDialog::addRow(design::DialogSections& sections,
                                   const QueryParameter& parameter) {
    auto* content = new QWidget(form_->parentWidget());
    auto* layout = new QHBoxLayout(content);
    layout->setContentsMargins({});
    layout->setSpacing(design::spacing(design::Spacing::Two));
    Row row{parameter.name, new QLineEdit(content), new QComboBox(content), nullptr};
    row.field->setObjectName("queryParameterValue");
    row.field->setAccessibleName(tr("Value of :%1").arg(parameter.name));
    row.field->setText(parameter.text);
    row.validation = new design::FieldValidation(row.field, content);
    row.kind->setObjectName("queryParameterKind");
    row.kind->setAccessibleName(tr("Type of :%1").arg(parameter.name));
    for (const auto& kind : kinds_)
        row.kind->addItem(kind.label, kind.code);
    row.kind->setCurrentIndex(qMax(0, row.kind->findData(parameter.kind)));
    layout->addWidget(row.validation, 1);
    layout->addWidget(row.kind, 0, Qt::AlignTop);
    content->setFocusProxy(row.validation);
    sections.addFormRow(form_, QLatin1Char(':') + parameter.name, content);
    form_->labelForField(content)->setFixedHeight(design::dimension(design::Dimension::Control));
    connect(row.field, &QLineEdit::textChanged, row.validation,
            [validation = row.validation] { validation->setError({}); });
    connect(row.kind, &QComboBox::currentIndexChanged, this, [this, row] { syncKind(row); });
    syncKind(row);
    rows_.append(row);
}
void QueryParametersDialog::orderFocus() {
    QWidget* previous = nullptr;
    const auto append = [&previous](QWidget* next) {
        if (previous)
            setTabOrder(previous, next);
        previous = next;
    };
    for (const auto& row : rows_)
        append(row.field);
    for (const auto& row : rows_)
        append(row.kind);
    if (rows_.isEmpty())
        return;
    rows_.first().field->setFocus();
    rows_.first().field->selectAll();
}
void QueryParametersDialog::fitRows() {
    auto* content = scroll_->widget();
    content->layout()->activate();
    const auto rowHeight =
        design::dimension(design::Dimension::Control) + design::spacing(design::Spacing::Two);
    const auto rows = form_->sizeHint().height();
    scroll_->setMinimumHeight(content->sizeHint().height() - rows +
                              qMin(rows, visibleRows * rowHeight));
    layout()->activate();
    resize(size()
               .expandedTo(design::dialogInitialSize(design::DialogSize::Short))
               .expandedTo({0, minimumSizeHint().height()}));
}
void QueryParametersDialog::syncKind(const Row& row) {
    const auto& kind = kinds_.at(row.kind->currentIndex());
    row.field->setEnabled(kind.takesValue);
    row.field->setPlaceholderText(kind.takesValue ? QString() : kind.label);
    row.validation->setError({});
}
QList<QueryParameter> QueryParametersDialog::values() const {
    QList<QueryParameter> result;
    for (const auto& row : rows_)
        result.append({row.name, row.kind->currentData().toString(), row.field->text()});
    return result;
}
void QueryParametersDialog::submit() {
    const auto result = apply_(values());
    if (result.valid()) {
        sql_ = result.sql;
        accept();
        return;
    }
    auto failed = std::find_if(rows_.cbegin(), rows_.cend(),
                               [&result](const Row& row) { return row.name == result.parameter; });
    if (failed == rows_.cend())
        failed = rows_.cbegin();
    failed->validation->setError(result.error);
    failed->field->setFocus();
    failed->field->selectAll();
    fitRows();
    scroll_->ensureWidgetVisible(failed->validation);
}
}
