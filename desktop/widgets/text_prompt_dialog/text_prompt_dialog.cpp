#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/metrics/metrics.h"
#include "design_system/switch/switch.h"
#include "design_system/text/text.h"
#include <QCheckBox>
#include <QCloseEvent>
#include <QFormLayout>
#include <QFutureWatcher>
#include <QLabel>
#include <QLineEdit>
#include <QPointer>
#include <QPushButton>
#include <QVBoxLayout>
#include <QtConcurrentRun>

namespace choscordb {
TextPromptDialog::TextPromptDialog(const TextPrompt& prompt, Work work, QWidget* parent)
    : DialogShell(parent), work_(std::move(work)), field_(new QLineEdit(this)) {
    setObjectName(prompt.objectName);
    setWindowTitle(prompt.title);
    setAppModal();
    resize(design::dialogInitialSize(design::DialogSize::Short));
    auto* sections = createSections();
    sections->addHeading(prompt.title);
    auto* bodyLayout = sections->bodyLayout();
    auto* description = createDescription(prompt.description, bodyLayout->parentWidget());
    description->setWordWrap(true);
    bodyLayout->addWidget(description);
    field_->setObjectName(prompt.objectName + "Field");
    field_->setText(prompt.text);
    field_->selectAll();
    auto* form = sections->addForm();
    validation_ = new design::FieldValidation(field_, this);
    sections->addFormRow(form, prompt.label, validation_);
    if (prompt.secret)
        field_->setEchoMode(QLineEdit::Password);
    if (!prompt.option.isEmpty()) {
        option_ = design::createSwitch(prompt.option, this);
        option_->setObjectName(prompt.objectName + "Option");
        form->addRow(QString(), option_);
    }
    cancel_ = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    cancel_->setObjectName(prompt.objectName + "Cancel");
    accept_ = sections->addAction(design::DialogActionRole::Primary, prompt.accept);
    accept_->setObjectName(prompt.objectName + "Accept");
    accept_->setDefault(true);
    connect(cancel_, &QPushButton::clicked, this, &TextPromptDialog::reject);
    connect(accept_, &QPushButton::clicked, this, &TextPromptDialog::submit);
    connect(field_, &QLineEdit::textChanged, this, [this] { validation_->setError({}); });
}
void TextPromptDialog::setBusy(bool busy) {
    busy_ = busy;
    for (auto* control : QList<QWidget*>{field_, cancel_, accept_})
        control->setEnabled(!busy);
}
void TextPromptDialog::reject() {
    if (!busy_)
        DialogShell::reject();
}
void TextPromptDialog::closeEvent(QCloseEvent* event) {
    if (busy_)
        event->ignore();
    else
        DialogShell::closeEvent(event);
}
void TextPromptDialog::submit() {
    if (busy_)
        return;
    setBusy(true);
    const auto text = field_->text();
    auto* watcher = new QFutureWatcher<QString>(this);
    connect(watcher, &QFutureWatcher<QString>::finished, this, [this, watcher, text] {
        const auto error = watcher->result();
        watcher->deleteLater();
        setBusy(false);
        if (!error.isEmpty()) {
            validation_->setError(error);
            return;
        }
        const bool option = option_ && option_->isChecked();
        accept();
        emit applied(text, option);
    });
    watcher->setFuture(
        QtConcurrent::run([work = work_, text] { return work ? work(text) : QString(); }));
}
}
