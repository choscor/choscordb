#include "widgets/sql_file_dialog/sql_file_dialog.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/text_area/text_area_style.h"
#include "widgets/screen_state/screen_state.h"
#include <QComboBox>
#include <QFileDialog>
#include <QLabel>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
using bridge_detail::fromRust;
SqlFileDialog::SqlFileDialog(EngineAdapter* adapter, SqlFileTarget target, QWidget* parent)
    : TransferDialog(adapter, parent), target_(std::move(target)), path_(new QLineEdit(this)),
      mode_(codeLabelChoices(EngineAdapter::sqlFileModes(target_.driver), this)),
      errors_(new QPlainTextEdit(this)) {
    path_->setObjectName("sqlFilePath");
    auto* pathRow = new design::PathRow(path_, this);
    browse_ = pathRow->browse();
    browse_->setObjectName("sqlFileBrowse");
    validation_ = pathRow->validation();
    mode_->setObjectName("sqlFileMode");

    auto* sections = createFrame(QStringLiteral("sqlFile"), tr("Run SQL file"),
                                 tr("Close SQL file run"), design::DialogSize::Detail);
    auto* bodyLayout = sections->bodyLayout();
    auto* body = bodyLayout->parentWidget();
    auto* scope =
        createDescription(tr("Run each statement of a SQL file on %1.").arg(target_.name), body);
    scope->setObjectName("sqlFileScope");
    scope->setWordWrap(true);
    bodyLayout->addWidget(scope);

    auto* form = sections->addForm();
    sections->addFormRow(form, tr("File"), pathRow);
    sections->addFormRow(form, tr("On error"), mode_);

    errors_->setObjectName("sqlFileErrors");
    errors_->setAccessibleName(tr("Statement errors"));
    design::configureCodePreview(*errors_);
    errors_->hide();
    bodyLayout->addWidget(errors_, 1);
    bodyLayout->addStretch();

    createFooter(tr("Run"), tr("SQL file complete"));

    connect(path_, &QLineEdit::textChanged, this, [this] { validation_->setError({}); });
    connect(browse_, &QPushButton::clicked, this, [this] {
        const auto path = QFileDialog::getOpenFileName(this, tr("Run SQL file"), path_->text());
        if (!path.isEmpty())
            path_->setText(path);
    });
    updateActions();
}
Presentation SqlFileDialog::presentation(ExportState state, const QString& detail) const {
    return EngineAdapter::sqlFilePresentation(state, detail);
}
QList<QWidget*> SqlFileDialog::inputs() const {
    return {path_, browse_, mode_};
}
RecoveryHint SqlFileDialog::recovery() const {
    return RecoveryHint::CorrectSqlFile;
}
void SqlFileDialog::start() {
    if (!adapter() || isRunning())
        return;
    if (const auto error = EngineAdapter::sqlFilePathError(path_->text()); !error.isEmpty()) {
        validation_->setError(error);
        path_->setFocus();
        return;
    }
    if (!confirmJob(target_.safety, GatedJob::SqlFile, validation_))
        return;
    if (!apply(ExportEvent::Submit))
        return;
    errors_->clear();
    errors_->hide();
    QString submitError;
    const auto started =
        adapter()->runSqlFile(target_.connection, path_->text(), target_.driver, target_.sqlMode,
                              mode_->currentData().toString(), &submitError);
    launched(started, submitError);
}
void SqlFileDialog::handleRunEvent(const QString& kind, const BridgeEvent& value) {
    const auto report = EngineAdapter::sqlFileReport(value);
    if (kind == "sql_file_progress") {
        if (state() == ExportState::Running)
            showState(report.message);
    } else if (kind == "sql_file_finished") {
        if (report.failed) {
            errors_->setPlainText(bridge_detail::fromRustStrings(value.warnings).join('\n'));
            errors_->show();
        }
        settle(report.failed ? ExportEvent::Fail : ExportEvent::Finish, report.message);
        emit sqlFileEnded(target_.connection);
    } else if (kind == "sql_file_failed") {
        settleFailure(value, report.message, report.message);
        emit sqlFileEnded(target_.connection);
    }
}
}
