#include "widgets/export_dialog/export_dialog.h"
#include "bridge/engine_adapter.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/save_file_dialog/save_file_dialog.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme.h"
#include "widgets/screen_state/screen_state.h"
#include <QComboBox>
#include <QFormLayout>
#include <QLabel>
#include <QLineEdit>
#include <QLocale>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
}
ExportDialog::ExportDialog(EngineAdapter* adapter, QWidget* parent)
    : TransferDialog(adapter, parent),
      format_(transferFormatChoices(EngineAdapter::resultExportFormats(), this)),
      dialect_(codeLabelChoices(EngineAdapter::resultExportDialects(), this)),
      destination_(new QLineEdit(this)), schema_(new QLineEdit(this)), table_(new QLineEdit(this)),
      scope_(createDescription({}, this)) {
    format_->setObjectName("exportFormat");
    destination_->setObjectName("exportDestination");
    auto* destinationRow = new design::PathRow(destination_, this);
    browse_ = destinationRow->browse();
    browse_->setObjectName("exportBrowse");
    destinationValidation_ = destinationRow->validation();
    schema_->setObjectName("exportSchema");
    table_->setObjectName("exportTable");
    dialect_->setObjectName("exportDialect");
    auto* sections = createFrame(QStringLiteral("export"), tr("Export results"), tr("Close export"),
                                 design::DialogSize::Form);
    auto* bodyLayout = sections->bodyLayout();
    bodyLayout->addWidget(scope_);
    setResultViewActive(false);
    form_ = sections->addForm();
    formatValidation_ = new design::FieldValidation(format_, this);
    sections->addFormRow(form_, tr("Format"), formatValidation_);
    sections->addFormRow(form_, tr("Destination"), destinationRow);
    dialectValidation_ = new design::FieldValidation(dialect_, this);
    sections->addFormRow(form_, tr("SQL dialect"), dialectValidation_);
    sections->addFormRow(form_, tr("Schema"), schema_, design::FieldNeed::Optional);
    tableValidation_ = new design::FieldValidation(table_, this);
    sections->addFormRow(form_, tr("Table"), tableValidation_);
    identifierHelp_ = createDescription(
        tr("The schema and the table are each one identifier. A dot is part of the name."), this);
    identifierHelp_->setObjectName("exportIdentifierHelp");
    form_->addRow(QString(), identifierHelp_);
    design::DialogSections::alignFormLabels(form_);
    createFooter(tr("Export"), tr("Export complete"));
    statusLine()->findChild<QLabel*>("statusMessage")->setObjectName("exportStatus");
    connect(format_, &QComboBox::currentIndexChanged, this, &ExportDialog::updateActions);
    connect(format_, &QComboBox::currentIndexChanged, this,
            [this] { formatValidation_->setError({}); });
    connect(dialect_, &QComboBox::currentIndexChanged, this,
            [this] { dialectValidation_->setError({}); });
    connect(destination_, &QLineEdit::textChanged, this, &ExportDialog::updateActions);
    connect(destination_, &QLineEdit::textChanged, this,
            [this] { destinationValidation_->setError({}); });
    connect(table_, &QLineEdit::textChanged, this, &ExportDialog::updateActions);
    connect(table_, &QLineEdit::textChanged, this, [this] { tableValidation_->setError({}); });
    connect(browse_, &QPushButton::clicked, this, [this] {
        const auto path = design::chooseSaveFile(
            this, tr("Export destination"), destination_->text(),
            format_->currentData(ExtensionRole).toString(), design::ReplaceQuestion::LeftToCaller);
        if (!path.isEmpty())
            destination_->setText(path);
    });
    connect(adapter, &EngineAdapter::exportSubmissionFailed, this,
            [this](quint64 query, const QString& error) {
                if (state() == ExportState::Submitting && query_ == query)
                    submissionError_ = error;
            });
    updateActions();
}
void ExportDialog::setQuery(quint64 query) {
    if (query_ == query)
        return;
    clearQuery();
    query_ = query;
    const int dialect = adapter() ? dialect_->findData(adapter()->resultExportDialect(query)) : -1;
    if (dialect >= 0)
        dialect_->setCurrentIndex(dialect);
    updateActions();
}
void ExportDialog::setResultViewActive(bool active) {
    scope_->setText(active ? tr("Export the complete filtered and sorted result in its displayed "
                                "order without loading it into memory.")
                           : tr("Export the complete current result without loading it into "
                                "memory."));
    scope_->setObjectName("exportScope");
}
void ExportDialog::clearQuery() {
    query_.reset();
    if (isRunning()) {
        closeWhenSettled();
        cancel();
        return;
    }
    submissionError_.clear();
    hide();
    updateActions();
}
Presentation ExportDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::exportPresentation(state, detail);
}
QList<QWidget*> ExportDialog::inputs() const {
    return {format_, destination_, browse_, dialect_, schema_, table_};
}
bool ExportDialog::canStart() const {
    return query_.has_value();
}
void ExportDialog::updateActions() {
    const bool sql = format_->currentData(SqlOptionsRole).toBool();
    for (QWidget* field :
         QList<QWidget*>{dialectValidation_, schema_, tableValidation_, identifierHelp_})
        form_->setRowVisible(field, sql);
    TransferDialog::updateActions();
}
void ExportDialog::start() {
    QStringList table;
    if (!schema_->text().isEmpty())
        table.append(schema_->text());
    if (!table_->text().isEmpty())
        table.append(table_->text());
    startExportToDialect(destination_->text(), format_->currentData().toString(), table,
                         dialect_->currentData().toString());
}
void ExportDialog::startExportToDialect(const QString& path, const QString& format,
                                        const QStringList& table, const QString& dialect) {
    if (!adapter() || !query_ || isRunning())
        return;
    const auto errors = EngineAdapter::resultExportErrors(path, format, table, dialect);
    destinationValidation_->setError(errors.destination);
    formatValidation_->setError(errors.format);
    dialectValidation_->setError(errors.dialect);
    tableValidation_->setError(errors.table);
    if (errors.found)
        return;
    const auto query = *query_;
    destination_->setText(path);
    format_->setCurrentIndex(format_->findData(format));
    schema_->setText(table.size() == 2 ? table.first() : QString{});
    table_->setText(table.isEmpty() ? QString{} : table.last());
    dialect_->setCurrentIndex(dialect_->findData(dialect));
    submissionError_.clear();
    submitTo(path, tr("Export cancelled."), [this, query, path, format, table, dialect] {
        submissionError_.clear();
        showState(tr("Starting export…"));
        const auto started = adapter()->startResultExport(query, path, format, table, dialect);
        if (query_ != query || state() != ExportState::Submitting) {
            if (started && adapter())
                adapter()->cancelExport(*started);
            return;
        }
        exportQuery_ = started ? std::optional<quint64>(query) : std::nullopt;
        launched(started, EngineAdapter::failureMessage(tr("Could not start the export"),
                                                        submissionError_, RecoveryHint::Retry));
    });
    if (isRunning())
        emit exportRunningChanged(true);
}

void ExportDialog::cancel() {
    submissionError_.clear();
    TransferDialog::cancel();
}
void ExportDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    if (!exportQuery_ || *exportQuery_ != value.query_id)
        return;
    if (kind == "export_progress") {
        if (state() == ExportState::Running)
            showState(tr("Exporting: %1 · %2")
                          .arg(EngineAdapter::counted(value.exported_rows, tr("row")),
                               QLocale().formattedDataSize(qint64(value.exported_bytes))));
    } else if (kind == "export_finished") {
        settle(ExportEvent::Finish,
               tr("%1 · %2 saved to %3")
                   .arg(EngineAdapter::counted(value.exported_rows, tr("row")),
                        QLocale().formattedDataSize(qint64(value.exported_bytes)),
                        destination_->text()));
    } else if (kind == "export_failed") {
        settleFailure(value, fromRust(value.error), tr("Export cancelled."));
    }
}
void ExportDialog::runEnded() {
    exportQuery_.reset();
    submissionError_.clear();
    if (state() == ExportState::Succeeded)
        statusLine()->clearReport();
    emit exportRunningChanged(false);
}
}
