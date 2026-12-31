#include "widgets/migration_dialog/migration_dialog.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text_area/text_area_style.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/table_checklist/table_checklist.h"
#include <QComboBox>
#include <QFormLayout>
#include <QPlainTextEdit>
#include <QVBoxLayout>
#include <algorithm>

namespace choscordb {
using bridge_detail::fromRust;
MigrationDialog::MigrationDialog(EngineAdapter* adapter, MigrationSource source,
                                 QList<MigrationTarget> targets, QWidget* parent)
    : TransferDialog(adapter, parent), source_(std::move(source)), targets_(std::move(targets)),
      words_(EngineAdapter::migrationForm(source_.driver)),
      tables_(new TableChecklist(source_.tables, tr("%1 to copy").arg(words_.label), this)),
      target_(new QComboBox(this)), notes_(new QPlainTextEdit(this)) {
    tables_->setObjectName("migrationTables");
    target_->setObjectName("migrationTarget");
    for (const auto& target : targets_)
        target_->addItem(target.name);
    tablesValidation_ = new design::FieldValidation(tables_, this);
    targetValidation_ = new design::FieldValidation(target_, this);

    auto* sections = createFrame(QStringLiteral("migration"), tr("Copy %1").arg(words_.many),
                                 tr("Close copy"), design::DialogSize::Detail);
    auto* bodyLayout = sections->bodyLayout();
    auto* body = bodyLayout->parentWidget();
    auto* scope = createDescription(
        tr("Copy %1 from %2 into another open connection.").arg(words_.many, source_.name), body);
    scope->setObjectName("migrationScope");
    scope->setWordWrap(true);
    bodyLayout->addWidget(scope);

    auto* form = sections->addForm();
    sections->addFormRow(form, words_.label, tablesValidation_);
    sections->addFormRow(form, tr("Copy to"), targetValidation_);
    limits_ = createDescription(words_.limits.join(QLatin1Char('\n')), body);
    limits_->setObjectName("migrationLimits");
    limits_->setWordWrap(true);
    form->addRow(QString(), limits_);

    notes_->setObjectName("migrationNotes");
    notes_->setAccessibleName(tr("Differences in the copy"));
    design::configureCodePreview(*notes_);
    notes_->setMaximumHeight(design::dimension(design::Dimension::Row) * 3);
    sections->addFormRow(form, tr("Differences"), notes_);
    form_ = form;
    form_->setRowVisible(notes_, false);
    bodyLayout->addStretch();

    createFooter(tr("Copy"), tr("%1 copied").arg(words_.label));
    connect(tables_, &QListWidget::itemChanged, this, [this] { tablesValidation_->setError({}); });
    selectFirstAllowedTarget();
    connect(target_, &QComboBox::currentIndexChanged, this, &MigrationDialog::showBlockedReason);
    showBlockedReason();
}
void MigrationDialog::selectFirstAllowedTarget() {
    const auto allowed = std::ranges::find_if(targets_, [this](const MigrationTarget& target) {
        return EngineAdapter::migrationBlocked(source_.driver, target.driver).isEmpty();
    });
    if (allowed != targets_.end())
        target_->setCurrentIndex(int(std::distance(targets_.begin(), allowed)));
}
void MigrationDialog::showBlockedReason() {
    const auto target = targets_.value(target_->currentIndex());
    blocked_ = targets_.isEmpty() ? QString()
                                  : EngineAdapter::migrationBlocked(source_.driver, target.driver);
    form_->setRowVisible(limits_, blocked_.isEmpty());
    targetValidation_->setError(blocked_);
    updateActions();
}
Presentation MigrationDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::migrationPresentation(state, detail);
}
QList<QWidget*> MigrationDialog::inputs() const {
    return {tables_, target_};
}
bool MigrationDialog::canStart() const {
    return !targets_.isEmpty() && blocked_.isEmpty() && state() != ExportState::Succeeded;
}
bool MigrationDialog::staysOpen() const {
    return form_->isRowVisible(notes_);
}
void MigrationDialog::showNotes(const QStringList& notes) {
    notes_->setPlainText(notes.join(QLatin1Char('\n')));
    form_->setRowVisible(notes_, !notes.isEmpty());
}
void MigrationDialog::start() {
    const auto index = target_->currentIndex();
    if (!adapter() || isRunning() || index < 0)
        return;
    const auto tables = tables_->checked();
    const auto error = EngineAdapter::migrationError(tables);
    if (!error.isEmpty()) {
        tablesValidation_->setError(error);
        return;
    }
    const auto& target = targets_[index];
    if (!confirmJob(target.safety, GatedJob::Migration, targetValidation_))
        return;
    if (!apply(ExportEvent::Submit))
        return;
    showNotes({});
    QString submitError;
    const auto started =
        adapter()->startMigration(source_.connection, target.connection, tables, &submitError);
    launched(started, submitError);
}
void MigrationDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    const auto rows = tr("%n row(s)", nullptr, int(value.exported_rows));
    if (kind == "migration_progress") {
        if (state() == ExportState::Running)
            showState(tr("Copying %1 · %2 of %3 %4 complete · %5")
                          .arg(fromRust(value.object))
                          .arg(value.exported_tables)
                          .arg(value.export_table_total)
                          .arg(words_.many, rows));
    } else if (kind == "migration_finished") {
        const auto notes = bridge_detail::fromRustStrings(value.warnings);
        showNotes(notes);
        const auto summary = tr("Copied %1 %2 · %3")
                                 .arg(value.exported_tables)
                                 .arg(value.exported_tables == 1 ? words_.one : words_.many, rows);
        settle(ExportEvent::Finish,
               notes.isEmpty() ? summary
                               : tr("%1 · The list shows what is different.").arg(summary));
        emit tablesCopied(targets_[target_->currentIndex()].connection);
    } else if (kind == "migration_failed") {
        const auto detail = fromRust(value.error);
        settleFailure(value, detail, detail);
        emit tablesCopied(targets_[target_->currentIndex()].connection);
    }
}
}
