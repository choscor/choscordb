#include "widgets/preferences_dialog/preferences_assistants.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/status_line/status_line.h"
#include "design_system/switch/switch.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include <QApplication>
#include <QCheckBox>
#include <QClipboard>
#include <QFormLayout>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>

namespace choscordb {
QCheckBox* addAssistantSettings(DialogShell& dialog, design::DialogSections& sections,
                                QFormLayout& form, design::StatusLine& status) {
    auto* page = form.parentWidget();
    const auto setup = EngineAdapter::assistantSetup(QCoreApplication::applicationFilePath());
    const auto copyButton = [&status, page](const QString& label, const char* object,
                                            const QString& text, const QString& done) {
        auto* button = new design::Button(label, page);
        button->setVariant(design::ButtonVariant::Secondary);
        button->setObjectName(object);
        QObject::connect(button, &QPushButton::clicked, &status, [&status, text, done] {
            QApplication::clipboard()->setText(text);
            status.showInfo(done);
        });
        return button;
    };
    auto* group = new design::Text(QObject::tr("AI assistants"), page);
    group->setTextStyle(design::TextStyle::Headline);
    form.addRow(group);
    auto* enabled =
        design::createSwitch(QObject::tr("Let AI assistants use shared connections"), page);
    enabled->setObjectName("preferencesAssistants");
    form.addRow(enabled);
    form.addRow(
        dialog.createDescription(QObject::tr("Assistants never get your saved passwords. Share "
                                             "each connection under Labels and safety."),
                                 page));
    auto* row = new QWidget(page);
    auto* layout = new QHBoxLayout(row);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::Two));
    auto* command = new QLineEdit(setup.claudeCode, row);
    command->setObjectName("assistantCommand");
    command->setReadOnly(true);
    command->setCursorPosition(0);
    layout->addWidget(command, 1);
    layout->addWidget(copyButton(
        QObject::tr("Copy"), "assistantCommandCopy", setup.claudeCode,
        QObject::tr("Command copied. Run it once in a terminal, and keep ChoscorDB open.")));
    layout->addWidget(copyButton(
        QObject::tr("Copy MCP configuration"), "assistantConfigurationCopy", setup.configuration,
        QObject::tr("Configuration copied. Paste it in the assistant's settings, and keep "
                    "ChoscorDB open.")));
    row->setFocusProxy(command);
    sections.addFormRow(&form, QObject::tr("Claude Code"), row);
    return enabled;
}
}
