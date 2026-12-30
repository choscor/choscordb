#include "widgets/profile_dialog/profile_dialog.h"

#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/status_line/status_line.h"
#include "widgets/text_prompt_dialog/text_prompt_dialog.h"
#include <QCheckBox>
#include <QHBoxLayout>
#include <QLineEdit>

namespace choscordb {
void ProfileDialog::createUrlControls() {
    auto* header = sections_->headerLayout();
    auto* fromUrl = new design::Button(tr("Fill from URL…"), sections_);
    fromUrl->setObjectName("profileFromUrl");
    fromUrl->setVariant(design::ButtonVariant::Outline);
    fromUrl->setButtonSize(design::ButtonSize::Small);
    fromUrl->setAutoDefault(false);
    header->insertWidget(header->count() - 1, fromUrl);
    connect(fromUrl, &QPushButton::clicked, this, &ProfileDialog::promptUrl);
    connect(host_, &QLineEdit::textEdited, this, [this](const QString& text) {
        const bool pasted = text.size() > host_->property("typedLength").toInt() + 1;
        if (pasted && EngineAdapter::connectionUrlDetected(text))
            fillFromUrl(text);
    });
    connect(host_, &QLineEdit::textChanged, this,
            [this](const QString& text) { host_->setProperty("typedLength", text.size()); });
}

void ProfileDialog::promptUrl() {
    if (busy())
        return;
    auto* dialog = new TextPromptDialog(
        {"connectionUrlPrompt",
         tr("Fill from URL"),
         tr("Paste a connection URL, such as postgresql://user@host:5432/database. A JDBC URL "
            "also works."),
         tr("URL"),
         {},
         tr("Fill form")},
        [current = draft()](const QString& url) {
            return EngineAdapter::fillFromConnectionUrl(current, url).error;
        },
        this);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    connect(dialog, &TextPromptDialog::applied, this, &ProfileDialog::fillFromUrl);
    dialog->open();
}

void ProfileDialog::fillFromUrl(const QString& url) {
    const auto filled = EngineAdapter::fillFromConnectionUrl(draft(), url);
    if (!filled.error.isEmpty()) {
        showFieldError(host_, filled.error);
        return;
    }
    const bool saveCredentials = saveCredentials_->isChecked();
    setDraft(filled.profile);
    saveCredentials_->setChecked(saveCredentials);
    if (!filled.password.isEmpty()) {
        password_->setText(filled.password);
        password_->setModified(true);
    }
    if (!filled.sshSecret.isEmpty()) {
        sshSecret_->setText(filled.sshSecret);
        sshSecret_->setModified(true);
    }
    touch();
    setTab(Tab::General);
    statusLine_->setMessage(filled.notes.isEmpty() ? tr("The form is filled from the URL.")
                                                   : filled.notes);
    statusLine_->setState(filled.notes.isEmpty() ? design::StatusLine::State::Success
                                                 : design::StatusLine::State::Neutral);
    statusLine_->show();
}
}
