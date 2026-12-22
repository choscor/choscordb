#include "widgets/export_dialog/export_dialog.h"
#include "bridge/engine_adapter.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme.h"
#include "widgets/screen_state/screen_state.h"
#include <QComboBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QFutureWatcher>
#include <QLabel>
#include <QLineEdit>
#include <QLocale>
#include <QPushButton>
#include <QVBoxLayout>
#include <QtConcurrentRun>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
QString destinationFailure(const QString& failure, const QString& error) {
    return EngineAdapter::failureMessage(failure, error, RecoveryHint::CheckFile);
}
}
ExportDialog::ExportDialog(EngineAdapter* adapter, QWidget* parent)
    : TransferDialog(adapter, parent),
      format_(transferFormatChoices(EngineAdapter::resultExportFormats(), this)),
      dialect_(codeLabelChoices(EngineAdapter::resultExportDialects(), this)),
      destination_(new QLineEdit(this)), schema_(new QLineEdit(this)), table_(new QLineEdit(this)),
      sqlFields_(new QWidget(this)), scope_(createDescription({}, this)) {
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
    auto* form = sections->addForm();
    formatValidation_ = new design::FieldValidation(format_, this);
    sections->addFormRow(form, tr("Format"), formatValidation_);
    sections->addFormRow(form, tr("Destination"), destinationRow);
    auto* sqlLayout = new QVBoxLayout(sqlFields_);
    sqlLayout->setContentsMargins(0, 0, 0, 0);
    auto* sqlForm = sections->addForm(sqlLayout);
    dialectValidation_ = new design::FieldValidation(dialect_, this);
    sections->addFormRow(sqlForm, tr("SQL dialect"), dialectValidation_);
    sections->addFormRow(sqlForm, tr("Schema"), schema_, design::FieldNeed::Optional);
    tableValidation_ = new design::FieldValidation(table_, this);
    sections->addFormRow(sqlForm, tr("Table"), tableValidation_);
    auto* identifierHelp = createDescription(
        tr("The schema and the table are each one identifier. A dot is part of the name."),
        sqlFields_);
    identifierHelp->setObjectName("exportIdentifierHelp");
    sqlForm->addRow(QString(), identifierHelp);
    bodyLayout->addWidget(sqlFields_);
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
        const auto path =
            QFileDialog::getSaveFileName(this, tr("Export destination"), destination_->text(), {},
                                         nullptr, QFileDialog::DontConfirmOverwrite);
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
    ++submissionToken_;
    submissionError_.clear();
    hide();
    updateActions();
}
Presentation ExportDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::exportPresentation(state, detail);
}
QList<QWidget*> ExportDialog::inputs() const {
    return {format_, destination_, browse_, sqlFields_};
}
bool ExportDialog::canStart() const {
    return query_.has_value();
}
void ExportDialog::updateActions() {
    sqlFields_->setVisible(format_->currentData(SqlOptionsRole).toBool());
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
    const auto token = ++submissionToken_;
    destination_->setText(path);
    format_->setCurrentIndex(format_->findData(format));
    schema_->setText(table.size() == 2 ? table.first() : QString{});
    table_->setText(table.isEmpty() ? QString{} : table.last());
    dialect_->setCurrentIndex(dialect_->findData(dialect));
    submissionError_.clear();
    apply(ExportEvent::Submit, tr("Checking destination…"));
    if (state() != ExportState::Submitting)
        return;
    updateActions();
    emit exportRunningChanged(true);
    if (!adapter() || query_ != query || submissionToken_ != token)
        return;
    auto* watcher = new QFutureWatcher<DocumentPathStatusDto>(this);
    connect(
        watcher, &QFutureWatcher<DocumentPathStatusDto>::finished, this,
        [this, watcher, query, token, path, format, table, dialect] {
            const auto result = watcher->result();
            watcher->deleteLater();
            if (!adapter() || query_ != query || submissionToken_ != token ||
                state() != ExportState::Submitting)
                return;
            if (!result.error.empty()) {
                settle(ExportEvent::Fail, destinationFailure(tr("Could not check the destination"),
                                                             fromRust(result.error)));
                return;
            }
            if (result.exists) {
                const bool replace = ConfirmationDialog::confirm(
                    this, tr("Replace destination"),
                    tr("Replace the existing file after export completes?\n%1").arg(path),
                    tr("Replace"), ConfirmationDialog::Consequence::Destructive);
                if (!adapter() || query_ != query || submissionToken_ != token ||
                    state() != ExportState::Submitting)
                    return;
                if (!replace) {
                    apply(ExportEvent::Cancel);
                    settle(ExportEvent::CancelSettled, tr("Export cancelled."));
                    return;
                }
            }
            submissionError_.clear();
            showState(tr("Starting export…"));
            const auto started = adapter()->startResultExport(query, path, format, table, dialect);
            if (query_ != query || submissionToken_ != token ||
                state() != ExportState::Submitting) {
                if (started && adapter())
                    adapter()->cancelExport(*started);
                return;
            }
            exportQuery_ = started ? std::optional<quint64>(query) : std::nullopt;
            launched(started, EngineAdapter::failureMessage(tr("Could not start the export"),
                                                            submissionError_, RecoveryHint::Retry));
        });
    watcher->setFuture(QtConcurrent::run([path] {
        const auto bytes = path.toUtf8();
        return document_path_status(bridge_detail::utf8View(bytes));
    }));
}

void ExportDialog::cancel() {
    if (state() == ExportState::Submitting) {
        ++submissionToken_;
        apply(ExportEvent::Cancel);
        settle(ExportEvent::CancelSettled, tr("Export cancelled."));
        return;
    }
    submissionError_.clear();
    TransferDialog::cancel();
}
void ExportDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    if (!exportQuery_ || *exportQuery_ != value.query_id)
        return;
    if (kind == "export_progress") {
        if (state() == ExportState::Running)
            showState(tr("Exporting: %1 · %2")
                          .arg(tr("%n row(s)", nullptr, int(value.exported_rows)),
                               QLocale().formattedDataSize(qint64(value.exported_bytes))));
    } else if (kind == "export_finished") {
        settle(ExportEvent::Finish,
               tr("%1 · %2 saved to %3")
                   .arg(tr("%n row(s)", nullptr, int(value.exported_rows)),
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
