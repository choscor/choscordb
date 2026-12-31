#include "design_system/dialog_shell/text_details_dialog.h"

#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/metrics/metrics.h"

#include <QPlainTextEdit>
#include <QVBoxLayout>

namespace choscordb::design {

TextDetailsDialog::TextDetailsDialog(const TextDetails& details, QWidget* parent)
    : DialogShell(parent) {
    setObjectName(details.objectPrefix + QStringLiteral("Dialog"));
    setWindowTitle(details.title);
    setAttribute(Qt::WA_DeleteOnClose);
    resize(dialogInitialSize(DialogSize::Detail));
    auto* sections = createSections();
    sections->addHeader(details.title, details.dismissName,
                        details.objectPrefix + QStringLiteral("Dismiss"));
    text_ = new QPlainTextEdit(sections);
    text_->setObjectName(details.objectPrefix + QStringLiteral("Text"));
    text_->setAccessibleName(details.textName);
    text_->setReadOnly(true);
    text_->setPlainText(details.text);
    sections->bodyLayout()->addWidget(text_);
    auto* close = sections->addAction(DialogActionRole::Dismiss, tr("Close"));
    close->setObjectName(details.objectPrefix + QStringLiteral("Close"));
    connect(close, &QPushButton::clicked, this, &QDialog::reject);
}

void TextDetailsDialog::showText(const QString& text) {
    if (text_->toPlainText() != text)
        text_->setPlainText(text);
}

}
