#include "widgets/sql_file_dialog/sql_file_dialog.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/fonts/fonts.h"
#include "widgets/screen_state/screen_state.h"
#include <QComboBox>
#include <QFileDialog>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QVBoxLayout>

namespace choscordb {
using bridge_detail::fromRust;
SqlFileDialog::SqlFileDialog(EngineAdapter* adapter, SqlFileTarget target, QWidget* parent)
    : TransferDialog(adapter, parent), target_(std::move(target)), path_(new QLineEdit(this)),
      browse_(new design::Button(tr("Browse…"), this)),
      mode_(codeLabelChoices(EngineAdapter::sqlFileModes(), this)),
      errors_(new QPlainTextEdit(this)) {
    path_->setObjectName("sqlFilePath");
    browse_->setObjectName("sqlFileBrowse");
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
    sections->addFormRow(form, tr("File"), createPathRow(path_, browse_, &validation_));
    sections->addFormRow(form, tr("On error"), mode_);

    errors_->setObjectName("sqlFileErrors");
    errors_->setAccessibleName(tr("Statement errors"));
    errors_->setReadOnly(true);
    errors_->setProperty("designRole", "codePreview");
    errors_->setFont(
        design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced));
    errors_->setFrameShape(QFrame::NoFrame);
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
void SqlFileDialog::start() {
    if (!adapter() || isRunning())
        return;
    if (!confirmExecution(target_.safety, {true, 0, 0, true, false}, validation_))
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
    const auto summary = tr("Ran %n statement(s).", nullptr, int(value.exported_rows));
    if (kind == "sql_file_progress") {
        if (state() != ExportState::Running)
            return;
        const auto percent =
            value.total_bytes == 0 ? 100 : int(value.exported_bytes * 100 / value.total_bytes);
        showState(tr("%1 Read %2% of the file.").arg(summary).arg(percent));
    } else if (kind == "sql_file_finished") {
        if (value.exported_tables == 0) {
            settle(ExportEvent::Finish, summary);
            return;
        }
        errors_->setPlainText(bridge_detail::fromRustStrings(value.warnings).join('\n'));
        errors_->show();
        settle(ExportEvent::Fail,
               tr("%1 %n statement(s) failed.", nullptr, int(value.exported_tables)).arg(summary));
    } else if (kind == "sql_file_failed") {
        const auto detail = QStringLiteral("%1 %2").arg(fromRust(value.error), summary);
        settleFailure(value, detail, detail);
    }
}
}
