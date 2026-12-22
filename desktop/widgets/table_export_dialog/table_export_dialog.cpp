#include "widgets/table_export_dialog/table_export_dialog.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/switch/switch.h"
#include "widgets/screen_state/screen_state.h"
#include <QCheckBox>
#include <QComboBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QLineEdit>
#include <QListWidget>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
}
TableExportDialog::TableExportDialog(EngineAdapter* adapter, quint64 connection,
                                     TableExportRequest request, QWidget* parent)
    : TransferDialog(adapter, parent), connection_(connection), base_(std::move(request)),
      format_(transferFormatChoices(EngineAdapter::tableExportFormats(), this)),
      csvFields_(new QWidget(this)), delimiter_(new QLineEdit(this)), quote_(new QLineEdit(this)),
      lineBreak_(codeLabelChoices(EngineAdapter::tableExportLineBreaks(), this)),
      nullText_(new QLineEdit(this)), header_(design::createSwitch(tr("Header row"), this)),
      sqlFields_(new QWidget(this)), structure_(design::createSwitch(tr("Structure"), this)),
      drop_(design::createSwitch(tr("DROP statement"), this)),
      data_(design::createSwitch(tr("Data"), this)), target_(new QComboBox(this)),
      path_(new QLineEdit(this)), patternRow_(new QWidget(this)), pattern_(new QLineEdit(this)),
      tables_(new QListWidget(this)), validation_(nullptr) {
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
    auto* bodyLayout = sections->bodyLayout();
    tables_->setObjectName("tableExportTables");
    tables_->setAccessibleName(tr("Tables to export"));
    for (const auto& object : base_.objects) {
        auto* item = new QListWidgetItem(object.qualifiedName, tables_);
        item->setFlags(Qt::ItemIsEnabled | Qt::ItemIsUserCheckable);
        item->setCheckState(Qt::Checked);
    }
    tablesValidation_ = new design::FieldValidation(tables_, this);
    connect(tables_, &QListWidget::itemChanged, this, [this] { tablesValidation_->setError({}); });

    auto* form = sections->addForm();
    sections->addFormRow(form, tr("Tables"), tablesValidation_);
    optionsValidation_ = new design::FieldValidation(format_, this);
    sections->addFormRow(form, tr("Format"), optionsValidation_);
    auto* csvLayout = new QVBoxLayout(csvFields_);
    csvLayout->setContentsMargins(0, 0, 0, 0);
    auto* csvForm = sections->addForm(csvLayout);
    sections->addFormRow(csvForm, tr("Delimiter"), delimiter_);
    sections->addFormRow(csvForm, tr("Quote"), quote_);
    sections->addFormRow(csvForm, tr("Line break"), lineBreak_);
    sections->addFormRow(csvForm, tr("NULL text"), nullText_, design::FieldNeed::Optional);
    csvForm->addRow(QString(), header_);
    bodyLayout->addWidget(csvFields_);
    auto* sqlLayout = new QVBoxLayout(sqlFields_);
    sqlLayout->setContentsMargins(0, 0, 0, 0);
    auto* sqlForm = sections->addForm(sqlLayout);
    for (auto* option : {structure_, drop_, data_})
        sqlForm->addRow(QString(), option);
    bodyLayout->addWidget(sqlFields_);

    auto* destination = sections->addForm();
    sections->addFormRow(destination, tr("Save to"), target_);
    sections->addFormRow(destination, tr("Destination"), pathRow);
    auto* patternLayout = new QVBoxLayout(patternRow_);
    patternLayout->setContentsMargins(0, 0, 0, 0);
    auto* patternForm = sections->addForm(patternLayout);
    sections->addFormRow(patternForm, tr("File name"), pattern_);
    auto* patternHelp = createDescription(
        tr("Use {schema} and {table} in the file name. ChoscorDB adds the extension and "
           "replaces files with the same name."),
        patternRow_);
    patternForm->addRow(QString(), patternHelp);
    bodyLayout->addWidget(patternRow_);

    createFooter(tr("Export"), tr("Export complete"));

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
    connect(browse_, &QPushButton::clicked, this, [this] {
        const bool folder = target_->currentData().toBool();
        const auto path =
            folder ? QFileDialog::getExistingDirectory(this, tr("Export folder"), path_->text())
                   : QFileDialog::getSaveFileName(this, tr("Export file"), path_->text());
        if (!path.isEmpty())
            path_->setText(path);
    });
    updateActions();
}
TableExportRequest TableExportDialog::request() const {
    auto request = base_;
    request.objects.clear();
    for (int row = 0; row < tables_->count(); ++row)
        if (tables_->item(row)->checkState() == Qt::Checked)
            request.objects.push_back(base_.objects[row]);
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
    return {tables_, format_, csvFields_, sqlFields_, target_, path_, browse_, patternRow_};
}
void TableExportDialog::updateActions() {
    csvFields_->setVisible(format_->currentData(CsvOptionsRole).toBool());
    sqlFields_->setVisible(format_->currentData(SqlOptionsRole).toBool());
    patternRow_->setVisible(target_->currentData().toBool());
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
    if (!apply(ExportEvent::Submit, tr("Starting export…")))
        return;
    QString submitError;
    const auto started = adapter()->exportTables(connection_, current, &submitError);
    launched(started, submitError);
}
void TableExportDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    if (kind == "table_export_progress") {
        if (state() == ExportState::Running)
            showState(tr("Exported %1 of %2 tables · %3")
                          .arg(value.exported_tables)
                          .arg(value.export_table_total)
                          .arg(tr("%n row(s)", nullptr, int(value.exported_rows))));
    } else if (kind == "table_export_finished") {
        settle(ExportEvent::Finish, tr("%n table(s)", nullptr, int(value.exported_tables)) +
                                        tr(" · ") +
                                        tr("%n row(s)", nullptr, int(value.exported_rows)));
    } else if (kind == "table_export_failed") {
        const auto table = fromRust(value.object);
        settleFailure(value,
                      table.isEmpty()
                          ? fromRust(value.error)
                          : tr("Could not export %1: %2").arg(table, fromRust(value.error)),
                      tr("Export cancelled."));
    }
}
}
