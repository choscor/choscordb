#include "widgets/backup_dialog/backup_dialog.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/save_file_dialog/save_file_dialog.h"
#include "design_system/switch/switch.h"
#include "design_system/text_area/text_area_style.h"
#include "widgets/screen_state/screen_state.h"
#include <QCheckBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
using bridge_detail::fromRust;
BackupDialog::BackupDialog(EngineAdapter* adapter, BackupTarget target, QWidget* parent)
    : TransferDialog(adapter, parent), target_(std::move(target)),
      form_(EngineAdapter::backupForm(target_.driver, target_.restore)), path_(new QLineEdit(this)),
      toolFolder_(new QLineEdit(this)), output_(new QPlainTextEdit(this)) {
    const auto title = target_.restore ? tr("Restore database") : tr("Back up database");
    path_->setObjectName("backupPath");
    toolFolder_->setObjectName("backupToolFolder");
    toolFolder_->setText(target_.toolFolder);
    auto* pathRow = new design::PathRow(path_, this);
    browse_ = pathRow->browse();
    browse_->setObjectName("backupBrowse");
    validation_ = pathRow->validation();
    auto* toolRow = new design::PathRow(toolFolder_, this);
    browseTools_ = toolRow->browse();
    browseTools_->setObjectName("backupBrowseTools");
    toolValidation_ = toolRow->validation();

    auto* sections = createFrame(QStringLiteral("backup"), title,
                                 target_.restore ? tr("Close restore") : tr("Close backup"),
                                 design::DialogSize::Detail);
    auto* bodyLayout = sections->bodyLayout();
    auto* body = bodyLayout->parentWidget();
    auto* scope =
        createDescription(target_.restore ? tr("Restore a backup file into %1.").arg(target_.name)
                                          : tr("Back up %1 into a file.").arg(target_.name),
                          body);
    scope->setObjectName("backupScope");
    scope->setWordWrap(true);
    bodyLayout->addWidget(scope);

    auto* form = sections->addForm();
    sections->addFormRow(form, tr("File"), pathRow);
    if (form_.usesTool) {
        sections->addFormRow(form, tr("Tool folder"), toolRow, design::FieldNeed::Optional);
        form->addRow(QString(), createDescription(tr("Leave the folder empty to find the "
                                                     "installed client tools."),
                                                  body));
    } else {
        toolRow->hide();
    }
    addOptions(form, body);

    configureOutput();
    bodyLayout->addWidget(output_, 1);
    bodyLayout->addStretch();

    createFooter(target_.restore ? tr("Restore") : tr("Back up"),
                 target_.restore ? tr("Restore complete") : tr("Backup complete"));

    if (!form_.unavailable.isEmpty())
        statusLine()->showError(form_.unavailable);
    connectPaths(title);
    updateActions();
}
void BackupDialog::connectPaths(const QString& title) {
    connect(path_, &QLineEdit::textChanged, this, [this] { validation_->setError({}); });
    connect(toolFolder_, &QLineEdit::textChanged, this, [this] { toolValidation_->setError({}); });
    connect(browse_, &QPushButton::clicked, this, [this, title] {
        const auto path =
            target_.restore ? QFileDialog::getOpenFileName(this, title, path_->text())
                            : design::chooseSaveFile(
                                  this, title, path_->text(),
                                  EngineAdapter::backupExtension(target_.driver, request().options),
                                  design::ReplaceQuestion::LeftToCaller);
        if (!path.isEmpty())
            path_->setText(path);
    });
    connect(browseTools_, &QPushButton::clicked, this, [this] {
        const auto folder =
            QFileDialog::getExistingDirectory(this, tr("Tool folder"), toolFolder_->text());
        if (!folder.isEmpty())
            toolFolder_->setText(folder);
    });
}
void BackupDialog::addOptions(QFormLayout* form, QWidget* body) {
    for (const auto& option : form_.options) {
        auto* box = design::createSwitch(option.label, this);
        box->setObjectName(QStringLiteral("backupOption_%1").arg(option.code));
        box->setChecked(option.defaultOn);
        form->addRow(QString(), box);
        options_.append({option.code, box});
    }
    if (!form_.notes.isEmpty()) {
        auto* notes = createNotes(form_.notes, body);
        notes->setObjectName("backupNotes");
        form->addRow(QString(), notes);
    }
}
Presentation BackupDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::backupPresentation(state, target_.restore, detail);
}
void BackupDialog::configureOutput() {
    output_->setObjectName("backupOutput");
    output_->setAccessibleName(tr("Tool output"));
    design::configureCodePreview(*output_);
    output_->setMinimumHeight(design::dimension(design::Dimension::Control) * 4);
    output_->hide();
}
QList<QWidget*> BackupDialog::inputs() const {
    QList<QWidget*> fields{path_, toolFolder_, browse_, browseTools_};
    for (const auto& option : options_)
        fields.append(option.second);
    return fields;
}
bool BackupDialog::canStart() const {
    return form_.unavailable.isEmpty();
}
BackupRequest BackupDialog::request() const {
    BackupRequest request{target_.restore, path_->text(), toolFolder_->text(), {}};
    for (const auto& option : options_)
        if (option.second->isChecked())
            request.options.append(option.first);
    return request;
}
void BackupDialog::start() {
    if (!adapter() || isRunning())
        return;
    const auto wanted = request();
    const auto problem = EngineAdapter::backupProblem(target_.driver, wanted);
    validation_->setError(problem.file);
    toolValidation_->setError(problem.toolFolder);
    if (!problem.file.isEmpty() || !problem.toolFolder.isEmpty()) {
        (problem.file.isEmpty() ? toolFolder_ : path_)->setFocus();
        return;
    }
    const auto restore = form_.onlyAdds ? GatedJob::RestoreNew : GatedJob::Restore;
    if (!confirmJob(target_.safety, target_.restore ? restore : GatedJob::Backup, validation_))
        return;
    const auto launch = [this, wanted] {
        showState();
        emit toolFolderChosen(toolFolder_->text());
        output_->clear();
        output_->hide();
        QString submitError;
        const auto started = adapter()->startBackup(target_.connection, wanted, &submitError);
        launched(started, submitError);
    };
    if (!target_.restore)
        submitTo(wanted.file.trimmed(), {}, launch);
    else if (apply(ExportEvent::Submit))
        launch();
}
void BackupDialog::runEnded() {
    if (target_.restore)
        emit restoreEnded(target_.connection);
}
void BackupDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    if (kind == "backup_output") {
        output_->show();
        output_->appendPlainText(fromRust(value.object));
    } else if (kind == "backup_finished") {
        settle(ExportEvent::Finish, fromRust(value.object));
    } else if (kind == "backup_failed") {
        const auto detail = fromRust(value.error);
        settleFailure(value, detail, detail);
    }
}
}
