#include "editor_preferences.h"
#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "design_system/theme.h"
#include "widgets/preferences_dialog/preferences_dialog.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QFontDatabase>
#include <QKeyEvent>
#include <QMainWindow>
#include <Qsci/qscicommand.h>
#include <Qsci/qscicommandset.h>
#include <utility>
namespace choscordb {
namespace {
constexpr quint64 loadToken = quint64(1) << 56;
}
EditorPreferencesController::EditorPreferencesController(MainWindow* window)
    : QObject(window), window_(window) {
    const auto limits = EngineAdapter::editorPreferenceLimits();
    preferences_.version = limits.version;
    preferences_.fontSize = limits.defaultFontSize;
}
void EditorPreferencesController::setAppearanceController(AppearanceController* appearance) {
    appearance_ = appearance;
}
void EditorPreferencesController::addAction(const QString& id, QAction* action, bool configurable) {
    actions_.insert(id, action);
    if (configurable && action->objectName().isEmpty())
        action->setObjectName("command_" + id);
    catalog_.append({id, action->text(), action->shortcut().toString(QKeySequence::PortableText),
                     configurable});
}
void EditorPreferencesController::addEditor(SqlEditor* editor) {
    for (auto id : {QsciCommand::Undo, QsciCommand::Redo, QsciCommand::SelectionCut,
                    QsciCommand::SelectionCopy, QsciCommand::Paste, QsciCommand::SelectAll}) {
        if (auto* command = editor->standardCommands()->find(id)) {
            command->setKey(0);
            command->setAlternateKey(0);
        }
    }
    editors_.removeIf([](const auto& item) { return item.isNull(); });
    editors_.append(editor);
    editor->installEventFilter(this);
    applyFont(editor);
}
void EditorPreferencesController::addGrid(QueryWorkspace* grid) {
    grids_.removeIf([](const auto& item) { return item.isNull(); });
    grids_.append(grid);
    applyGridShortcuts(grid);
}
QList<ShortcutDescriptor> EditorPreferencesController::catalog() const {
    auto commands = catalog_ + QueryWorkspace::gridShortcuts();
    for (auto& command : commands)
        if (displacedDefaults_.contains(command.id))
            command.defaultSequence.clear();
    return commands;
}
void EditorPreferencesController::yieldDefaults(const QList<ShortcutOverride>& custom) {
    QList<ShortcutDefault> defaults;
    for (const auto& command : catalog_ + QueryWorkspace::gridShortcuts())
        defaults.append({command.id, command.defaultSequence, quint8(command.scope)});
    displacedDefaults_ = EngineAdapter::displacedShortcutDefaults(defaults, custom);
}
QKeySequence
EditorPreferencesController::effectiveSequence(const ShortcutDescriptor& descriptor) const {
    QString sequence = descriptor.defaultSequence;
    for (const auto& custom : preferences_.shortcuts)
        if (custom.command == descriptor.id)
            sequence = custom.sequence;
    return QKeySequence::fromString(sequence, QKeySequence::PortableText);
}
void EditorPreferencesController::applyGridShortcuts(QueryWorkspace* grid) {
    for (const auto& descriptor : catalog())
        if (descriptor.configurable && descriptor.scope == ShortcutScope::ResultGrid)
            grid->setGridShortcut(descriptor.id, effectiveSequence(descriptor));
}
bool EditorPreferencesController::eventFilter(QObject* watched, QEvent* event) {
    if (event->type() == QEvent::ShortcutOverride) {
        const auto* key = static_cast<QKeyEvent*>(event);
        for (auto* action : actions_) {
            const auto sequence = action->shortcut();
            if (action->isEnabled() && !sequence.isEmpty() &&
                sequence[0] == key->keyCombination()) {
                event->ignore();
                return true;
            }
        }
    }
    return QObject::eventFilter(watched, event);
}
void EditorPreferencesController::applyFont(SqlEditor* editor) {
    auto font = design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced);
    if (!preferences_.fontFamily.isEmpty())
        font.setFamily(preferences_.fontFamily);
    font.setPointSize(preferences_.fontSize);
    editor->setEditorFont(font);
}
void EditorPreferencesController::initialize(EngineAdapter* adapter) {
    adapter_ = adapter;
    connect(adapter, &EngineAdapter::editorPreferencesReady, this,
            [this](quint64 token, const EditorPreferences& value) {
                const bool loaded = token == loadToken && std::exchange(loading_, false);
                if (!loaded && !pendingSaves_.remove(token))
                    return;
                yieldDefaults(value.shortcuts);
                const auto validation = validateShortcuts(value.shortcuts, catalog());
                if (validation.ok())
                    apply(value);
                else if (loaded) {
                    loadNotice_ = EngineAdapter::failureMessage(
                        tr("Could not use the saved shortcuts"), validation.message,
                        RecoveryHint::OpenPreferences);
                    window_->reportNotice(loadNotice_, ToastVariant::Danger);
                } else if (!dialog_)
                    window_->reportFailure(tr("Could not use the saved shortcuts"),
                                           validation.message, RecoveryHint::OpenPreferences);
            });
    connect(adapter, &EngineAdapter::recoveryFailed, this,
            [this](quint64 token, const QString& error) {
                pendingSaves_.remove(token);
                if (token == loadToken) {
                    loading_ = false;
                    loadNotice_ = EngineAdapter::failureMessage(
                        tr("Could not load the settings"), error, RecoveryHint::OpenPreferences);
                    window_->reportNotice(loadNotice_, ToastVariant::Danger);
                }
            });
    adapter_->getEditorPreferences(loadToken);
}
void EditorPreferencesController::apply(const EditorPreferences& value) {
    window_->clearNotice(std::exchange(loadNotice_, {}));
    preferences_ = value;
    for (const auto& descriptor : catalog())
        if (auto* action = actions_.value(descriptor.id))
            action->setShortcut(effectiveSequence(descriptor));
    grids_.removeIf([](const auto& item) { return item.isNull(); });
    for (const auto& grid : grids_)
        applyGridShortcuts(grid);
    for (const auto& editor : editors_)
        if (editor)
            applyFont(editor);
}
void EditorPreferencesController::open(PreferencesPage page) {
    if (!adapter_)
        return;
    if (!dialog_) {
        dialog_ = new PreferencesDialog(adapter_, catalog(), window_, appearance_);
        dialog_->setAttribute(Qt::WA_DeleteOnClose);
        connect(dialog_, &PreferencesDialog::preferencesSaveSubmitted, this,
                [this](quint64 token) { pendingSaves_.insert(token); });
        connect(dialog_, &PreferencesDialog::queryPreferencesSaveSubmitted, this,
                &EditorPreferencesController::queryPreferencesSaveSubmitted);
        connect(dialog_, &PreferencesDialog::queryPreferencesConfirmed, this,
                &EditorPreferencesController::queryPreferencesConfirmed);
        connect(dialog_, &PreferencesDialog::historyPolicyConfirmed, this,
                &EditorPreferencesController::historyPolicyConfirmed);
        connect(dialog_, &PreferencesDialog::systemSchemaVisibilitySaved, this,
                &EditorPreferencesController::systemSchemaVisibilitySaved);
    }
    dialog_->showPage(page);
    dialog_->show();
    dialog_->raise();
    dialog_->activateWindow();
}
}
