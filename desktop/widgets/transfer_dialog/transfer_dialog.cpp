#include "widgets/transfer_dialog/transfer_dialog.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "design_system/text/text.h"
#include "widgets/screen_state/screen_state.h"
#include <QCloseEvent>
#include <QHBoxLayout>
#include <QLineEdit>
#include <QPushButton>
#include <QVBoxLayout>
#include <utility>

namespace choscordb {
using bridge_detail::fromRust;
TransferDialog::TransferDialog(EngineAdapter* adapter, QWidget* parent)
    : DialogShell(parent), adapter_(adapter) {
    sections_ = createSections();
    connect(adapter, &EngineAdapter::eventReady, this,
            [this](const BridgeEvent& event) { handleEvent(event); });
}
TransferDialog::~TransferDialog() {
    if (run_ && adapter_)
        adapter_->cancelExport(*run_);
}
design::DialogSections* TransferDialog::createFrame(const QString& namePrefix, const QString& title,
                                                    const QString& dismissLabel,
                                                    design::DialogSize size) {
    namePrefix_ = namePrefix;
    setObjectName(namePrefix_ + QStringLiteral("Dialog"));
    setWindowTitle(title);
    setAppModal();
    resize(design::dialogInitialSize(size));
    auto* heading = new design::Text(title, sections_->headerLayout()->parentWidget());
    heading->setTextStyle(design::TextStyle::Headline);
    sections_->headerLayout()->addWidget(heading);
    auto* dismiss = sections_->addDismissButton(dismissLabel);
    dismiss->setObjectName(namePrefix_ + QStringLiteral("Dismiss"));
    connect(dismiss, &QPushButton::clicked, this, [this] { reject(); });
    auto* body = sections_->bodyLayout()->parentWidget();
    body->setProperty("designSurface", "panel");
    body->setAttribute(Qt::WA_StyledBackground);
    return sections_;
}
void TransferDialog::createFooter(const QString& startLabel, const QString& successTitle) {
    startLabel_ = startLabel;
    successTitle_ = successTitle;
    statusLine_ = sections_->addStatusLine();
    statusLine_->setObjectName(namePrefix_ + QStringLiteral("StatusLine"));
    cancel_ = sections_->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    cancel_->setObjectName(namePrefix_ + QStringLiteral("Cancel"));
    start_ = sections_->addAction(design::DialogActionRole::Primary, startLabel);
    start_->setObjectName(namePrefix_ + QStringLiteral("Start"));
    connect(start_, &QPushButton::clicked, this, [this] { start(); });
    connect(cancel_, &QPushButton::clicked, this, [this] { reject(); });
}
QWidget* TransferDialog::createPathRow(QLineEdit* field, design::Button* browse,
                                       design::FieldValidation** validation) {
    auto* row = new QWidget(this);
    auto* layout = new QHBoxLayout(row);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::Two));
    *validation = new design::FieldValidation(field, row);
    layout->addWidget(*validation, 1);
    browse->setVariant(design::ButtonVariant::Outline);
    browse->setParent(row);
    layout->addWidget(browse, 0, Qt::AlignTop);
    return row;
}
bool TransferDialog::isRunning() const {
    return presentation(state_, {}).busy;
}
bool TransferDialog::canStart() const {
    return true;
}
void TransferDialog::updateActions() {
    const bool running = isRunning();
    for (auto* field : inputs())
        field->setEnabled(!running);
    start_->setEnabled(adapter_ && !running && canStart());
    cancel_->setEnabled(state_ != ExportState::Cancelling);
}
bool TransferDialog::confirmExecution(const QString& safety, const SqlSelection& range,
                                      design::FieldValidation* validation) {
    const auto gate = EngineAdapter::executionGate(safety, range);
    if (gate.decision == SqlGateDecision::Reject) {
        validation->setError(gate.message);
        return false;
    }
    return gate.decision != SqlGateDecision::Confirm ||
           ConfirmationDialog::confirm(this, gate.title, gate.message, gate.accept,
                                       ConfirmationDialog::Consequence::Destructive);
}
void TransferDialog::launched(std::optional<quint64> run, const QString& submitError,
                              const QString& detail) {
    run_ = run;
    if (!run_) {
        settle(ExportEvent::Fail, submitError);
        return;
    }
    apply(ExportEvent::Start, detail);
    updateActions();
}
void TransferDialog::cancel() {
    if (!run_ || state_ == ExportState::Cancelling || !adapter_)
        return;
    apply(ExportEvent::Cancel);
    updateActions();
    adapter_->cancelExport(*run_);
}
void TransferDialog::handleEvent(const BridgeEvent& event) {
    if (run_ && *run_ == event.id)
        handleRunEvent(fromRust(event.kind), event);
}
bool TransferDialog::apply(ExportEvent event, const QString& detail) {
    const auto next = EngineAdapter::exportTransition(state_, event);
    if (!next.allowed) {
        statusLine_->setState(design::StatusLine::State::Error);
        statusLine_->setMessage(next.error);
        statusLine_->show();
        return false;
    }
    state_ = next.state;
    if (event == ExportEvent::Submit)
        start_->setText(startLabel_);
    showState(detail);
    return true;
}
void TransferDialog::showState(const QString& detail) {
    const auto shown = presentation(state_, detail);
    statusLine_->setBusy(shown.busy);
    statusLine_->setState(statusLineState(shown.tone));
    statusLine_->setMessage(shown.message);
    statusLine_->setVisible(!shown.message.isEmpty());
}
void TransferDialog::settleFailure(const BridgeEvent& event, const QString& failure,
                                   const QString& cancelled) {
    if (fromRust(event.error_kind) != "Cancelled") {
        settle(ExportEvent::Fail, failure);
        return;
    }
    if (state_ != ExportState::Cancelling)
        apply(ExportEvent::Cancel);
    settle(ExportEvent::CancelSettled, cancelled);
}
void TransferDialog::settle(ExportEvent event, const QString& detail) {
    run_.reset();
    if (!apply(event, detail))
        apply(ExportEvent::Fail, EngineAdapter::exportTransition(state_, event).error);
    start_->setText(state_ == ExportState::Failed ? tr("Retry") : startLabel_);
    updateActions();
    const bool closing = std::exchange(closeAfter_, false);
    const auto settled = state_;
    if (settled == ExportState::Succeeded) {
        runEnded();
        closeWithSuccess(successTitle_,
                         detail.isEmpty() ? presentation(settled, {}).message : detail);
        return;
    }
    if (closing && settled != ExportState::Failed)
        hide();
    runEnded();
}
void TransferDialog::runEnded() {}
bool TransferDialog::cancelBeforeClose() {
    if (!isRunning())
        return false;
    closeAfter_ = true;
    cancel();
    return true;
}
void TransferDialog::closeEvent(QCloseEvent* event) {
    if (cancelBeforeClose())
        event->ignore();
    else
        QDialog::closeEvent(event);
}
void TransferDialog::reject() {
    if (!cancelBeforeClose())
        DialogShell::reject();
}
}
