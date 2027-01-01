#include "widgets/table_export_dialog/table_export_dialog.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/metrics/metrics.h"
#include "design_system/save_file_dialog/save_file_dialog.h"
#include "design_system/status_line/status_line.h"
#include "design_system/switch/switch.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/table_checklist/table_checklist.h"
#include <QCheckBox>
#include <QComboBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QLineEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QVBoxLayout>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
}
TableExportDialog::TableExportDialog(EngineAdapter* adapter, quint64 connection,
                                     TableExportRequest request, QWidget* parent)
    : TransferDialog(adapter, parent), connection_(connection), base_(std::move(request)),
      format_(transferFormatChoices(EngineAdapter::tableExportFormats(), this)),
      delimiter_(new QLineEdit(this)), quote_(new QLineEdit(this)),
      lineBreak_(codeLabelChoices(EngineAdapter::tableExportLineBreaks(), this)),
      nullText_(new QLineEdit(this)), header_(design::createSwitch(tr("Header row"), this)),
      structure_(design::createSwitch(tr("Structure"), this)),
      drop_(design::createSwitch(tr("DROP statement"), this)),
      data_(design::createSwitch(tr("Data"), this)), target_(new QComboBox(this)),
      path_(new QLineEdit(this)), pattern_(new QLineEdit(this)),
      tables_(new TableChecklist(base_.objects, tr("Tables to export"), this)) {
    format_->setObjectName("tableExportFormat");
    delimiter_->setObjectName("tableExportDelimiter");
    quote_->setObjectName("tableExportQuote");
    lineBreak_->setObjectName("tableExportLineBreak");
    nullText_->setObjectName("tableExportNullText");
    header_->setObjectName("tableExportHeader");
    structure_->setObjectName("tableExportStructure");
    drop_->setObjectName("tableExportDrop");
    data_->setObjectName("tableExportData");
    target_->setObjectName("tableExportTarget");
    path_->setObjectName("tableExportPath");
    pattern_->setObjectName("tableExportPattern");
    auto* pathRow = new design::PathRow(path_, this);
    browse_ = pathRow->browse();
    browse_->setObjectName("tableExportBrowse");
    validation_ = pathRow->validation();
    target_->addItem(tr("Folder"), true);
    target_->addItem(tr("File"), false);
    const auto defaults = EngineAdapter::tableExportDefaults();
    format_->setCurrentIndex(format_->findData(defaults.format));
    delimiter_->setText(defaults.delimiter);
    quote_->setText(defaults.quote);
    lineBreak_->setCurrentIndex(lineBreak_->findData(defaults.lineBreak));
    nullText_->setText(defaults.nullText);
    header_->setChecked(defaults.header);
    structure_->setChecked(defaults.structure);
    drop_->setChecked(defaults.drop);
    data_->setChecked(defaults.data);
    target_->setCurrentIndex(target_->findData(defaults.folder));
    pattern_->setText(defaults.pattern);

    auto* sections = createFrame(QStringLiteral("tableExport"), tr("Export tables"),
                                 tr("Close export"), design::DialogSize::Form);
    createForm(*sections, *pathRow);

    for (auto* box : {format_, target_})
        connect(box, &QComboBox::currentIndexChanged, this, &TableExportDialog::updateActions);
    for (auto* field : {path_, pattern_})
        connect(field, &QLineEdit::textChanged, this, [this] { validation_->setError({}); });
    for (auto* field : {delimiter_, quote_, nullText_})
        connect(field, &QLineEdit::textChanged, this, [this] { optionsValidation_->setError({}); });
    for (auto* option : {header_, structure_, drop_, data_})
        connect(option, &QCheckBox::toggled, this, [this] { optionsValidation_->setError({}); });
    connect(format_, &QComboBox::currentIndexChanged, this,
            [this] { optionsValidation_->setError({}); });
    connect(browse_, &QPushButton::clicked, this, &TableExportDialog::chooseDestination);
    updateActions();
}
void TableExportDialog::chooseDestination() {
    const bool folder = target_->currentData().toBool();
    const auto path =
        folder ? QFileDialog::getExistingDirectory(this, tr("Export folder"), path_->text())
               : design::chooseSaveFile(this, tr("Export file"), path_->text(),
                                        format_->currentData(ExtensionRole).toString(),
                                        design::ReplaceQuestion::LeftToCaller);
    if (!path.isEmpty())
        path_->setText(path);
}
void TableExportDialog::createForm(design::DialogSections& sections, design::PathRow& pathRow) {
    tables_->setObjectName("tableExportTables");
    tablesValidation_ = new design::FieldValidation(tables_, this);
    connect(tables_, &QListWidget::itemChanged, this, [this] { tablesValidation_->setError({}); });

    auto* content = new QWidget(this);
    auto* contentLayout = new QVBoxLayout(content);
    const auto margins = sections.bodyLayout()->contentsMargins();
    contentLayout->setContentsMargins(margins);
    sections.bodyLayout()->setContentsMargins({});
    sections.bodyLayout()->setSpacing(0);
    form_ = sections.addForm(contentLayout);
    contentLayout->addStretch();
    sections.addFormRow(form_, tr("Tables"), tablesValidation_);
    optionsValidation_ = new design::FieldValidation(format_, this);
    sections.addFormRow(form_, tr("Format"), optionsValidation_);
    sections.addFormRow(form_, tr("Delimiter"), delimiter_);
    sections.addFormRow(form_, tr("Quote"), quote_);
    sections.addFormRow(form_, tr("Line break"), lineBreak_);
    sections.addFormRow(form_, tr("NULL text"), nullText_, design::FieldNeed::Optional);
    for (auto* option : {header_, structure_, drop_, data_})
        form_->addRow(QString(), option);
    sections.addFormRow(form_, tr("Save to"), target_);
    sections.addFormRow(form_, tr("Destination"), &pathRow);
    sections.addFormRow(form_, tr("File name"), pattern_);
    patternHelp_ = createDescription(
        tr("Use {schema} and {table} in the file name. ChoscorDB adds the extension and "
           "replaces files with the same name."),
        this);
    form_->addRow(QString(), patternHelp_);
    design::DialogSections::alignFormLabels(form_);
    auto* scroll = design::DialogSections::createFittedFormScroll(content, this);
    scroll->setObjectName("tableExportScroll");
    sections.bodyLayout()->addWidget(scroll, 1);
    createFooter(tr("Export"), tr("Export complete"));
    const int gap = design::spacing(design::Spacing::Two);
    statusLine()->setInset({margins.left(), gap, margins.right(), gap});
}
TableExportRequest TableExportDialog::request() const {
    auto request = base_;
    request.objects = tables_->checked();
    request.format = format_->currentData().toString();
    request.delimiter = delimiter_->text();
    request.quote = quote_->text();
    request.lineBreak = lineBreak_->currentData().toString();
    request.nullText = nullText_->text();
    request.header = header_->isChecked();
    request.structure = structure_->isChecked();
    request.drop = drop_->isChecked();
    request.data = data_->isChecked();
    request.folder = target_->currentData().toBool();
    request.path = path_->text();
    request.pattern = pattern_->text();
    return request;
}
Presentation TableExportDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::exportPresentation(state, detail);
}
QList<QWidget*> TableExportDialog::inputs() const {
    return {tables_,    format_, delimiter_, quote_,  lineBreak_, nullText_, header_,
            structure_, drop_,   data_,      target_, path_,      browse_,   pattern_};
}
void TableExportDialog::updateActions() {
    const bool csv = format_->currentData(CsvOptionsRole).toBool();
    const bool sql = format_->currentData(SqlOptionsRole).toBool();
    const bool folder = target_->currentData().toBool();
    for (QWidget* field : QList<QWidget*>{delimiter_, quote_, lineBreak_, nullText_, header_})
        form_->setRowVisible(field, csv);
    for (auto* field : {structure_, drop_, data_})
        form_->setRowVisible(field, sql);
    for (auto* field : QList<QWidget*>{pattern_, patternHelp_})
        form_->setRowVisible(field, folder);
    TransferDialog::updateActions();
}
void TableExportDialog::start() {
    if (!adapter() || isRunning())
        return;
    const auto current = request();
    const auto error = EngineAdapter::tableExportError(current);
    if (!error.message.isEmpty()) {
        const auto field = error.field == TableExportField::Tables    ? tablesValidation_
                           : error.field == TableExportField::Options ? optionsValidation_
                                                                      : validation_;
        field->setError(error.message);
        return;
    }
    const auto launch = [this, current] {
        showState(tr("Starting export…"));
        QString submitError;
        const auto started = adapter()->exportTables(connection_, current, &submitError);
        launched(started, submitError);
    };
    if (!current.folder)
        submitTo(current.path, tr("Export cancelled."), launch);
    else if (apply(ExportEvent::Submit))
        launch();
}
void TableExportDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    if (kind == "table_export_progress") {
        if (state() == ExportState::Running)
            showState(tr("Exported %1 of %2 tables · %3")
                          .arg(value.exported_tables)
                          .arg(value.export_table_total)
                          .arg(EngineAdapter::counted(value.exported_rows, tr("row"))));
    } else if (kind == "table_export_finished") {
        settle(ExportEvent::Finish,
               tr("%1 · %2").arg(EngineAdapter::counted(value.exported_tables, tr("table")),
                                 EngineAdapter::counted(value.exported_rows, tr("row"))));
    } else if (kind == "table_export_failed") {
        const auto table = fromRust(value.object);
        settleFailure(value,
                      table.isEmpty() ? fromRust(value.error)
                                      : tr("%1: %2").arg(table, fromRust(value.error)),
                      tr("Export cancelled."));
    }
}
}
