#include "widgets/profile_dialog/profile_dialog.h"
#include "widgets/screen_state/screen_state.h"
#include <QComboBox>
#include <QLineEdit>
namespace choscordb {
void ProfileDialog::createTagControls() {
    const auto& options = EngineAdapter::profileTagOptions();
    auto combo = [this](const char* object, const QString& name, const QList<CodeLabel>& values) {
        auto* box = codeLabelChoices(values, form_);
        box->setObjectName(object);
        box->setAccessibleName(name);
        connect(box, &QComboBox::currentIndexChanged, this, [this] {
            touch();
            updateTagControls();
        });
        addTabRow(Tab::Labels, name, box);
        return box;
    };
    environment_ = combo("profileEnvironment", tr("Environment"), options.environments);
    environmentLabel_ = new QLineEdit(form_);
    environmentLabel_->setObjectName("profileEnvironmentLabel");
    environmentLabel_->setAccessibleName(tr("Environment label"));
    environmentLabel_->setMaxLength(options.maxEnvironmentLabelBytes);
    connect(environmentLabel_, &QLineEdit::textEdited, this, &ProfileDialog::touch);
    addTabRow(Tab::Labels, tr("Environment label"), validated(environmentLabel_));
    color_ = combo("profileColor", tr("Color"), options.colors);
    safety_ = combo("profileSafety", tr("Safety"), options.safetyLevels);
    assistant_ = combo("profileAssistant", tr("AI assistants"), options.assistantAccess);
    updateTagControls();
}
void ProfileDialog::setTagDraft(const SavedProfile& value) {
    environment_->setCurrentIndex(environment_->findData(value.environment));
    environmentLabel_->setText(value.environmentLabel);
    color_->setCurrentIndex(color_->findData(value.color));
    safety_->setCurrentIndex(safety_->findData(value.safety));
    assistant_->setCurrentIndex(assistant_->findData(value.assistant));
    updateTagControls();
}
void ProfileDialog::readTagDraft(SavedProfile& value) const {
    value.environment = environment_->currentData().toString();
    value.environmentLabel =
        value.environment == EngineAdapter::profileTagOptions().labelledEnvironment
            ? environmentLabel_->text()
            : QString();
    value.color = color_->currentData().toString();
    value.safety = safety_->currentData().toString();
    value.assistant = assistant_->currentData().toString();
}
void ProfileDialog::updateTagControls() {
    updateRowVisibility();
}
}
