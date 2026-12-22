#include "widgets/backup_dialog/backup_dialog.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/fonts/fonts.h"
#include "design_system/switch/switch.h"
#include "widgets/screen_state/screen_state.h"
#include <QCheckBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QHBoxLayout>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
using bridge_detail::fromRust;
BackupDialog::BackupDialog(EngineAdapter* adapter, BackupTarget target, QWidget* parent)
    : TransferDialog(adapter, parent), target_(std::move(target)),
      form_(EngineAdapter::backupForm(target_.driver, target_.restore)), path_(new QLineEdit(this)),
      toolFolder_(new QLineEdit(this)), browse_(new design::Button(tr("Browse…"), this)),
      browseTools_(new design::Button(tr("Browse…"), this)), output_(new QPlainTextEdit(this)) {
    const auto title = target_.restore ? tr("Restore database") : tr("Back up database");
    path_->setObjectName("backupPath");
    toolFolder_->setObjectName("backupToolFolder");
    browse_->setObjectName("backupBrowse");
    browseTools_->setObjectName("backupBrowseTools");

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
    sections->addFormRow(form, tr("File"), createPathRow(path_, browse_, &validation_));
    if (form_.usesTool) {
        sections->addFormRow(form, tr("Tool folder"),
                             createPathRow(toolFolder_, browseTools_, &toolValidation_),
                             design::FieldNeed::Optional);
        form->addRow(QString(), createDescription(tr("Leave the folder empty to find the "
                                                     "client tools on PATH."),
                                                  body));
    } else {
        for (QWidget* field :
             {static_cast<QWidget*>(toolFolder_), static_cast<QWidget*>(browseTools_)})
            field->hide();
    }
    for (const auto& option : form_.options) {
        auto* box = design::createSwitch(option.label, this);
        box->setObjectName(QStringLiteral("backupOption_%1").arg(option.code));
        box->setChecked(option.defaultOn);
        form->addRow(QString(), box);
        options_.append({option.code, box});
    }

    output_->setObjectName("backupOutput");
    output_->setAccessibleName(tr("Tool output"));
    output_->setReadOnly(true);
    output_->setProperty("designRole", "codePreview");
    output_->setFont(
        design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced));
    output_->setFrameShape(QFrame::NoFrame);
    output_->hide();
    bodyLayout->addWidget(output_, 1);
    bodyLayout->addStretch();

    createFooter(target_.restore ? tr("Restore") : tr("Back up"), title);

    if (!form_.unavailable.isEmpty())
        statusLine()->showError(form_.unavailable);
    connect(path_, &QLineEdit::textChanged, this, [this] { validation_->setError({}); });
    connect(browse_, &QPushButton::clicked, this, [this, title] {
        const auto path = target_.restore
                              ? QFileDialog::getOpenFileName(this, title, path_->text())
                              : QFileDialog::getSaveFileName(this, title, path_->text());
        if (!path.isEmpty())
            path_->setText(path);
    });
    connect(browseTools_, &QPushButton::clicked, this, [this] {
        const auto folder =
            QFileDialog::getExistingDirectory(this, tr("Tool folder"), toolFolder_->text());
        if (!folder.isEmpty())
            toolFolder_->setText(folder);
    });
    updateActions();
}
Presentation BackupDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::backupPresentation(state, target_.restore, detail);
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
void BackupDialog::start() {
    if (!adapter() || isRunning())
        return;
    if (!confirmExecution(target_.safety, {true, 0, 0, target_.restore, !target_.restore},
                          validation_))
        return;
    if (!apply(ExportEvent::Submit))
        return;
    output_->clear();
    output_->show();
    BackupRequest request{target_.restore, path_->text(), toolFolder_->text(), {}};
    for (const auto& option : options_)
        if (option.second->isChecked())
            request.options.append(option.first);
    QString submitError;
    const auto started = adapter()->startBackup(target_.connection, request, &submitError);
    launched(started, submitError);
}
void BackupDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    if (kind == "backup_output") {
        output_->appendPlainText(fromRust(value.object));
    } else if (kind == "backup_finished") {
        settle(ExportEvent::Finish);
    } else if (kind == "backup_failed") {
        const auto detail = fromRust(value.error);
        settleFailure(value, detail, detail);
    }
}
}
