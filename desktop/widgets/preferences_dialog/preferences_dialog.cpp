#include "preferences_dialog.h"
#include "app/appearance_controller.h"
#include "bridge/request_token.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "design_system/switch/switch.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/preferences_dialog/preferences_assistants.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QCheckBox>
#include <QCloseEvent>
#include <QComboBox>
#include <QDoubleSpinBox>
#include <QFontComboBox>
#include <QFontDatabase>
#include <QFormLayout>
#include <QHBoxLayout>
#include <QKeySequenceEdit>
#include <QLabel>
#include <QPushButton>
#include <QScrollArea>
#include <QScrollBar>
#include <QSignalBlocker>
#include <QSpinBox>
#include <QStringList>
#include <QTabWidget>
#include <QVBoxLayout>
#include <limits>
#include <utility>
namespace choscordb {
namespace {
QDoubleSpinBox* countBox(QWidget* parent, const char* name, quint32 minimum) {
    auto* box = new QDoubleSpinBox(parent);
    box->setDecimals(0);
    box->setObjectName(name);
    box->setRange(minimum, std::numeric_limits<quint32>::max());
    return box;
}
}
PreferencesDialog::PreferencesDialog(EngineAdapter* adapter, QList<ShortcutDescriptor> catalog,
                                     QWidget* parent, AppearanceController* appearance)
    : DialogShell(parent), adapter_(adapter), appearance_(appearance),
      catalog_(std::move(catalog)) {
    setAppModal();
    setWindowTitle(tr("Settings"));
    setObjectName("preferencesDialog");
    resize(design::dialogInitialSize(design::DialogSize::Preferences));
    auto* sections = createSections();
    sections->addHeader(tr("Settings"), tr("Close settings"), "preferencesDismiss");
    auto* pages = new QTabWidget(this);
    pages->setObjectName("preferencesSections");
    pages->setAccessibleName(tr("Preference sections"));
    pages->setProperty("designTabVariant", "pane");
    pages->setUsesScrollButtons(false);
    pages->setElideMode(Qt::ElideRight);
    pages_ = pages;
    auto* body = sections->bodyLayout();
    const int paneInset = body->contentsMargins().left() - design::spacing(design::Spacing::Two);
    body->setContentsMargins(paneInset, body->contentsMargins().top(), paneInset, 0);
    body->addWidget(pages, 1);
    statusLine_ = sections->addStatusLine();
    statusLine_->setObjectName("preferencesStatusLine");
    status_ = statusLine_->findChild<QLabel*>("statusMessage");
    status_->setObjectName("preferencesStatus");
    auto addPage = [pages](const QString& title) {
        auto* page = new QWidget(pages);
        page->setProperty("designSurface", "panel");
        page->setAttribute(Qt::WA_StyledBackground);
        page->setBackgroundRole(QPalette::Base);
        auto* scroll = design::DialogSections::createFormScroll(page, pages);
        scroll->viewport()->setProperty("designSurface", "panel");
        pages->addTab(scroll, title);
        auto* form = new QFormLayout(page);
        design::DialogSections::configureForm(form);
        form->setContentsMargins(
            design::spacing(design::Spacing::Two), design::spacing(design::Spacing::Four),
            design::spacing(design::Spacing::Two), design::spacing(design::Spacing::Four));
        return form;
    };

    auto* appearanceForm = addPage(tr("Appearance"));
    auto* appearancePage = appearanceForm->parentWidget();
    theme_ = new QComboBox(appearancePage);
    theme_->setObjectName("appearanceTheme");
    theme_->setAccessibleName(tr("Theme"));
    theme_->addItem(tr("System"), "system");
    theme_->addItem(tr("Light"), "light");
    theme_->addItem(tr("Dark"), "dark");
    appearanceStatus_ = createInlineStatus(appearancePage);
    appearanceStatus_->setObjectName("appearanceStatus");
    appearanceStatus_->setTextFormat(Qt::PlainText);
    appearanceStatus_->setWordWrap(true);
    appearanceStatus_->hide();
    sections->addFormRow(appearanceForm, tr("Theme"), theme_);
    auto* appearanceActions = new QWidget(appearancePage);
    auto* appearanceActionsLayout = new QHBoxLayout(appearanceActions);
    appearanceActionsLayout->setContentsMargins(0, 0, 0, 0);
    appearanceActionsLayout->setSpacing(design::spacing(design::Spacing::Two));
    auto* retryAppearance = new design::Button(tr("Retry loading appearance"), appearanceActions);
    retryAppearance->setVariant(design::ButtonVariant::Secondary);
    retryAppearance->setObjectName("appearanceRetry");
    retryAppearance_ = retryAppearance;
    retryAppearance_->hide();
    appearanceActionsLayout->addWidget(retryAppearance_);
    appearanceActionsLayout->addStretch();
    appearanceForm->addRow(appearanceStatus_);
    appearanceForm->addRow(appearanceActions);

    auto* form = addPage(tr("SQL editor"));
    auto* editor = form->parentWidget();
    system_ = design::createSwitch(tr("Use system monospace font"), editor);
    system_->setObjectName("preferencesSystemFont");
    font_ = new QFontComboBox(editor);
    font_->setObjectName("preferencesFont");
    size_ = new QSpinBox(editor);
    size_->setObjectName("preferencesFontSize");
    const auto limits = EngineAdapter::editorPreferenceLimits();
    size_->setRange(limits.minFontSize, limits.maxFontSize);
    form->addRow(system_);
    sections->addFormRow(form, tr("Font family"), font_);
    sections->addFormRow(form, tr("Font size"), size_);
    formatIndent_ = new QSpinBox(editor);
    formatIndent_->setObjectName("preferencesFormatIndent");
    formatIndent_->setRange(limits.minFormatIndent, limits.maxFormatIndent);
    formatIndent_->setSuffix(tr(" spaces"));
    formatUppercase_ = design::createSwitch(tr("Uppercase keywords"), editor);
    formatUppercase_->setObjectName("preferencesFormatUppercase");
    auto* formatRow = new QWidget(editor);
    auto* formatLayout = new QHBoxLayout(formatRow);
    formatLayout->setContentsMargins(0, 0, 0, 0);
    formatLayout->setSpacing(design::spacing(design::Spacing::Four));
    formatLayout->addWidget(formatIndent_);
    formatLayout->addWidget(formatUppercase_);
    formatLayout->addStretch();
    formatRow->setFocusProxy(formatIndent_);
    sections->addFormRow(form, tr("Format indent"), formatRow);
    preview_ = new SqlEditor(editor);
    preview_->setObjectName("preferencesPreview");
    preview_->setText("SELECT name, count(*)\nFROM sample\nWHERE active = true\nGROUP BY name;");
    preview_->setReadOnly(true);
    preview_->setFocusPolicy(Qt::NoFocus);
    preview_->SendScintilla(QsciScintillaBase::SCI_SETVSCROLLBAR, 0UL);
    preview_->SendScintilla(QsciScintillaBase::SCI_SETSCROLLWIDTHTRACKING, 1UL);
    connect(preview_->horizontalScrollBar(), &QScrollBar::rangeChanged, this,
            &PreferencesDialog::fitPreview);
    form->addRow(preview_);
    auto* resultForm = addPage(tr("Results && execution"));
    auto* results = resultForm->parentWidget();
    const auto queryLimits = EngineAdapter::queryPreferenceLimits();
    pageSize_ = new QSpinBox(results);
    pageSize_->setObjectName("queryPageSize");
    pageSize_->setRange(int(queryLimits.minPageSize), int(queryLimits.maxPageSize));
    timeout_ = new QSpinBox(results);
    timeout_->setObjectName("queryTimeoutSeconds");
    timeout_->setRange(0, int(queryLimits.maxTimeoutSeconds));
    timeout_->setSpecialValueText(tr("No timeout"));
    sections->addFormRow(resultForm, tr("Rows per page"), pageSize_);
    sections->addFormRow(resultForm, tr("Statement timeout (seconds)"), timeout_);
    resultForm->addRow(createDescription(
        tr("Applies to new queries. Existing results keep their page size and timeout."), results));
    auto* connectionForm = addPage(tr("Connections"));
    auto* connections = connectionForm->parentWidget();
    connectionTimeout_ = new QSpinBox(connections);
    connectionTimeout_->setObjectName("connectionTimeoutSeconds");
    connectionTimeout_->setRange(int(queryLimits.minConnectionTimeoutSeconds),
                                 int(queryLimits.maxConnectionTimeoutSeconds));
    sections->addFormRow(connectionForm, tr("Connection timeout (seconds)"), connectionTimeout_);
    connectionForm->addRow(createDescription(
        tr("Applies to new SSH tunnels and database logins through them."), connections));
    showSystemSchemas_ = design::createSwitch(tr("Show system schemas"), connections);
    showSystemSchemas_->setObjectName("preferencesShowSystemSchemas");
    showSystemSchemas_->setAccessibleName(tr("Show system schemas"));
    connectionForm->addRow(showSystemSchemas_);
    connectionForm->addRow(createDescription(tr("Show PostgreSQL catalog and temporary schemas in "
                                                "Schema & objects and SQL suggestions."),
                                             connections));
    assistants_ = addAssistantSettings(*this, *sections, *connectionForm, *statusLine_);
    auto* historyForm = addPage(tr("History && recovery"));
    auto* history = historyForm->parentWidget();
    recordHistory_ = design::createSwitch(tr("Record query history"), history);
    recordHistory_->setObjectName("preferencesRecordHistory");
    historyDays_ = countBox(history, "preferencesHistoryDays", queryLimits.minHistoryDays);
    historyRecords_ = countBox(history, "preferencesHistoryRecords", queryLimits.minHistoryRecords);
    historyForm->addRow(recordHistory_);
    sections->addFormRow(historyForm, tr("Keep history (days)"), historyDays_);
    sections->addFormRow(historyForm, tr("Maximum history entries"), historyRecords_);
    historyForm->addRow(createDescription(
        tr("Unsaved SQL drafts are recovered automatically. Restored drafts stay disconnected "
           "and never execute automatically."),
        history));
    addShortcuts(*addPage(tr("Keyboard shortcuts")));
    pages->setCurrentIndex(0);
    reset_ = sections->addAction(design::DialogActionRole::Utility, tr("Restore defaults"));
    reset_->setObjectName("preferencesReset");
    auto* close = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    close->setObjectName("preferencesClose");
    apply_ = sections->addAction(design::DialogActionRole::Primary, tr("Save settings"));
    apply_->setObjectName("preferencesApply");
    connect(close, &QPushButton::clicked, this, &PreferencesDialog::reject);
    connect(this, &QDialog::rejected, this, [this] {
        if (appearance_)
            appearance_->cancelPreview();
    });
    connect(apply_, &QPushButton::clicked, this, &PreferencesDialog::apply);
    connect(reset_, &QPushButton::clicked, this, [this] {
        fill(EditorPreferences{});
        fillQuery(QueryPreferences{});
        fillHistory(HistoryPolicy{});
        assistants_->setChecked(false);
        errors_.clear();
        setStatus({});
        statusLine_->setAvailable(true);
        statusLine_->setNeutral();
        if (appearance_)
            appearance_->stageReset();
        ready_ = true;
        setBusy(false);
        statusLine_->showInfo(tr("Defaults restored. Save to apply them."));
    });
    connect(system_, &QCheckBox::toggled, this, &PreferencesDialog::updatePreview);
    connect(font_, &QFontComboBox::currentFontChanged, this, &PreferencesDialog::updatePreview);
    connect(size_, &QSpinBox::valueChanged, this, &PreferencesDialog::updatePreview);
    const auto appearanceChanged = [this] {
        if (auto* appearance = appearance_.data()) {
            const QPointer<PreferencesDialog> guard(this);
            const auto revision = appearanceRevision_;
            const bool valid = appearance->preview(theme_->currentData().toString());
            if (!guard)
                return;
            appearanceValid_ = valid;
            if (appearance_ && revision != appearanceRevision_) {
                const bool current = appearance_->preview(theme_->currentData().toString());
                if (!guard)
                    return;
                appearanceValid_ = current;
            }
        }
        apply_->setEnabled(!busy_ && ready_ && appearanceValid_);
    };
    connect(theme_, &QComboBox::currentIndexChanged, this, appearanceChanged);
    if (appearance_) {
        appearanceWarning_ = appearance_->currentWarning();
        forcedContrast_ = appearance_->forcedContrast();
        updateAppearanceStatus();
        const auto showAppearance = [this](const AppearanceLayout& value) {
            const QSignalBlocker themeBlocker(theme_);
            theme_->setCurrentIndex(qMax(0, theme_->findData(value.theme)));
        };
        showAppearance(appearance_->current());
        connect(appearance_, &AppearanceController::resolvedChoicesChanged, this, showAppearance);
        connect(appearance_, &AppearanceController::readyChanged, this, [this](bool ready) {
            ++appearanceRevision_;
            if (ready) {
                appearanceValid_ = appearance_->canSave();
                apply_->setEnabled(!busy_ && ready_ && appearanceValid_);
            }
        });
        connect(appearance_, &AppearanceController::warningChanged, this,
                [this](const QString& warning) {
                    appearanceWarning_ = warning;
                    updateAppearanceStatus();
                });
        connect(appearance_, &AppearanceController::accessibilityPolicyChanged, this,
                [this](bool forcedContrast, bool) {
                    forcedContrast_ = forcedContrast;
                    updateAppearanceStatus();
                });
        connect(appearance_, &AppearanceController::saveFinished, this,
                [this](bool success, const QString& message) {
                    if (!success) {
                        appearanceWarning_ = message;
                        updateAppearanceStatus();
                    }
                    if (!appearancePending_)
                        return;
                    appearancePending_ = false;
                    if (!success)
                        errors_.append(tr("Appearance: %1").arg(message));
                    finishRequests();
                });
        connect(retryAppearance_, &QPushButton::clicked, appearance_, &AppearanceController::retry);
    }
    appearanceChanged();
    connect(adapter, &EngineAdapter::editorPreferencesReady, this,
            [this](quint64 token, const EditorPreferences& value) {
                if (!token_ || token != token_)
                    return;
                token_ = 0;
                const auto validation = validateShortcuts(value.shortcuts, catalog_);
                if (!validation.ok())
                    errors_.append(
                        tr("SQL editor / Keyboard shortcuts: %1").arg(validation.message));
                else if (!saving_)
                    fill(value);
                if (advanceLoad())
                    finishRequests();
            });
    connect(adapter, &EngineAdapter::queryPreferencesReady, this,
            [this](quint64 token, const QueryPreferences& value) {
                if (!queryToken_ || token != queryToken_)
                    return;
                const QPointer<PreferencesDialog> guard(this);
                queryToken_ = 0;
                loadedQuery_ = value;
                if (!saving_)
                    fillQuery(value);
                else
                    confirmedSystemSchemaVisibility_ = value.showSystemSchemas;
                emit queryPreferencesConfirmed(value);
                if (guard && advanceLoad())
                    finishRequests();
            });
    connect(adapter, &EngineAdapter::historyPolicyReady, this,
            [this](quint64 token, const HistoryPolicy& value) {
                if (!historyToken_ || token != historyToken_)
                    return;
                historyToken_ = 0;
                if (!saving_)
                    fillHistory(value);
                emit historyPolicyConfirmed(value);
                if (advanceLoad())
                    finishRequests();
            });
    connect(adapter, &EngineAdapter::assistantEnabledReady, this,
            [this](quint64 token, bool enabled) {
                if (!assistantToken_ || token != assistantToken_)
                    return;
                assistantToken_ = 0;
                if (!saving_)
                    assistants_->setChecked(enabled);
                finishRequests();
            });
    connect(adapter, &EngineAdapter::recoveryFailed, this,
            [this](quint64 token, const QString& error) {
                if (!token)
                    return;
                QString section;
                if (token == token_) {
                    token_ = 0;
                    section = tr("SQL editor / Keyboard shortcuts");
                } else if (token == queryToken_) {
                    queryToken_ = 0;
                    section = tr("Results & execution");
                } else if (token == historyToken_) {
                    historyToken_ = 0;
                    section = tr("History & recovery");
                } else if (token == assistantToken_) {
                    assistantToken_ = 0;
                    section = tr("AI assistants");
                } else
                    return;
                errors_.append(tr("%1: %2").arg(section, error));
                if (advanceLoad())
                    finishRequests();
            });
    fill(EditorPreferences{});
    fillQuery(QueryPreferences{});
    fillHistory(HistoryPolicy{});
    setBusy(true);
    close->setFocus(Qt::OtherFocusReason);
    token_ = nextRequestToken();
    queryToken_ = nextRequestToken();
    historyToken_ = nextRequestToken();
    assistantToken_ = nextRequestToken();
    if (adapter_) {
        adapter_->getEditorPreferences(token_);
    } else {
        token_ = queryToken_ = historyToken_ = assistantToken_ = 0;
        errors_.append(tr("The settings service is not available."));
        finishRequests();
    }
}

void PreferencesDialog::addShortcuts(QFormLayout& keys) {
    auto* keyboard = keys.parentWidget();
    bool gridGroup = false;
    for (const auto& descriptor : catalog_) {
        if (descriptor.scope == ShortcutScope::ResultGrid && !std::exchange(gridGroup, true)) {
            auto* group = new design::Text(tr("Result grid"), keyboard);
            group->setObjectName("shortcutGroupResultGrid");
            group->setTextStyle(design::TextStyle::Headline);
            keys.addRow(group);
        }
        auto* key = new QKeySequenceEdit(keyboard);
        key->setObjectName("shortcut_" + descriptor.id);
        key->setAccessibleName(descriptor.label);
        key->setEnabled(descriptor.configurable);
        sequences_.append(key);
        auto* validation = new design::FieldValidation(key, keyboard);
        sequenceValidations_.append(validation);
        design::DialogSections::addDataRow(&keys, descriptor.label, validation);
        connect(key, &QKeySequenceEdit::keySequenceChanged, validation,
                [validation] { validation->setError({}); });
    }
}
void PreferencesDialog::updateAppearanceStatus() {
    QStringList messages;
    if (!appearanceWarning_.isEmpty()) {
        messages.append(appearanceWarning_);
    }
    if (forcedContrast_) {
        messages.append(tr("System high-contrast colors currently override theme "
                           "colors. Your choices are retained."));
    }
    appearanceStatus_->setText(messages.join(QLatin1Char('\n')));
    appearanceStatus_->setVisible(!messages.isEmpty());
    retryAppearance_->setVisible(!appearanceWarning_.isEmpty() && appearance_);
}

EditorPreferences PreferencesDialog::draft() const {
    EditorPreferences result;
    result.fontFamily = system_->isChecked() ? QString{} : font_->currentFont().family();
    result.fontSize = size_->value();
    result.formatIndent = static_cast<quint8>(formatIndent_->value());
    result.formatUppercaseKeywords = formatUppercase_->isChecked();
    for (qsizetype i = 0; i < catalog_.size(); ++i) {
        if (!catalog_[i].configurable)
            continue;
        const auto selected = sequences_[i]->keySequence();
        const auto normal =
            QKeySequence::fromString(catalog_[i].defaultSequence, QKeySequence::PortableText);
        if (selected != normal)
            result.shortcuts.append(
                {catalog_[i].id, selected.toString(QKeySequence::PortableText)});
    }
    return result;
}
void PreferencesDialog::fill(const EditorPreferences& value) {
    system_->setChecked(value.fontFamily.isEmpty());
    font_->setCurrentFont(
        value.fontFamily.isEmpty()
            ? design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced)
            : QFont(value.fontFamily));
    size_->setValue(value.fontSize);
    formatIndent_->setValue(value.formatIndent);
    formatUppercase_->setChecked(value.formatUppercaseKeywords);
    for (qsizetype i = 0; i < catalog_.size(); ++i) {
        QString sequence = catalog_[i].defaultSequence;
        for (const auto& custom : value.shortcuts)
            if (custom.command == catalog_[i].id)
                sequence = custom.sequence;
        sequences_[i]->setKeySequence(
            QKeySequence::fromString(sequence, QKeySequence::PortableText));
    }
    updatePreview();
}
void PreferencesDialog::updatePreview() {
    font_->setEnabled(!system_->isChecked());
    QFont selected =
        system_->isChecked()
            ? design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced)
            : font_->currentFont();
    selected.setPointSize(size_->value());
    preview_->SendScintilla(QsciScintillaBase::SCI_SETSCROLLWIDTH, 1UL);
    preview_->setEditorFont(selected);
    fitPreview();
}
void PreferencesDialog::fitPreview() {
    const auto lineHeight = preview_->SendScintilla(QsciScintillaBase::SCI_TEXTHEIGHT, 0UL);
    const auto* sideways = preview_->horizontalScrollBar();
    preview_->setFixedHeight(static_cast<int>(lineHeight) * preview_->lines() +
                             (sideways->maximum() > 0 ? sideways->sizeHint().height() : 0));
}
void PreferencesDialog::setBusy(bool busy) {
    if (busy)
        statusLine_->showProgress(saving_ ? tr("Saving settings…") : tr("Loading settings…"));
    else
        statusLine_->setBusy(false);
    busy_ = busy;
    pages_->setEnabled(!busy);
    reset_->setEnabled(!busy);
    apply_->setEnabled(!busy && ready_ && appearanceValid_);
}
bool PreferencesDialog::placeValidationError(const ShortcutValidation& validation) {
    for (auto* field : sequenceValidations_)
        field->setError({});
    if (validation.command < 0)
        return false;
    showPage(PreferencesPage::Keyboard);
    sequenceValidations_[validation.command]->setError(validation.message);
    sequences_[validation.command]->setFocus();
    return true;
}
ShortcutValidation PreferencesDialog::typingConflict(const QList<ShortcutOverride>& custom) const {
    for (const auto& shortcut : custom)
        for (qsizetype i = 0; i < catalog_.size(); ++i)
            if (catalog_[i].id == shortcut.command && catalog_[i].scope == ShortcutScope::Window)
                if (const auto error = EngineAdapter::shortcutBlocksTyping(shortcut.sequence);
                    !error.isEmpty())
                    return {error, i};
    return {};
}
void PreferencesDialog::apply() {
    if (busy_ || !ready_ || !appearanceValid_ || !adapter_)
        return;
    const auto value = draft();
    auto validation = validateShortcuts(value.shortcuts, catalog_);
    if (validation.ok())
        validation = typingConflict(value.shortcuts);
    if (!validation.ok()) {
        if (!placeValidationError(validation))
            statusLine_->showError(validation.message);
        return;
    }
    auto query = loadedQuery_;
    query.pageSize = quint32(pageSize_->value());
    query.timeoutSeconds = quint32(timeout_->value());
    query.connectionTimeoutSeconds = quint32(connectionTimeout_->value());
    query.showSystemSchemas = showSystemSchemas_->isChecked();
    savedNote_ = query == loadedQuery_ ? QString() : tr("The query settings apply to new queries.");
    HistoryPolicy history;
    history.enabled = recordHistory_->isChecked();
    history.maxAgeDays = quint32(historyDays_->value());
    history.maxRecords = quint32(historyRecords_->value());
    errors_.clear();
    saving_ = true;
    confirmedSystemSchemaVisibility_.reset();
    setBusy(true);
    const auto editorToken = token_ = nextRequestToken();
    const auto queryToken = queryToken_ = nextRequestToken();
    const auto historyToken = historyToken_ = nextRequestToken();
    const auto assistantToken = assistantToken_ = nextRequestToken();
    appearancePending_ = !appearance_.isNull();
    emit preferencesSaveSubmitted(editorToken);
    emit queryPreferencesSaveSubmitted(queryToken);
    adapter_->setEditorPreferences(value, editorToken);
    adapter_->setQueryPreferences(query, queryToken);
    adapter_->setHistoryPolicy(history, historyToken);
    adapter_->setAssistantEnabled(assistants_->isChecked(), assistantToken);
    if (appearance_)
        appearance_->applyPreview();
}
void PreferencesDialog::fillQuery(const QueryPreferences& value) {
    pageSize_->setValue(int(value.pageSize));
    timeout_->setValue(int(value.timeoutSeconds));
    connectionTimeout_->setValue(int(value.connectionTimeoutSeconds));
    showSystemSchemas_->setChecked(value.showSystemSchemas);
}
void PreferencesDialog::fillHistory(const HistoryPolicy& value) {
    recordHistory_->setChecked(value.enabled);
    historyDays_->setValue(value.maxAgeDays);
    historyRecords_->setValue(value.maxRecords);
}
bool PreferencesDialog::advanceLoad() {
    const QPointer<PreferencesDialog> guard(this);
    if (!saving_ && adapter_ && !token_) {
        if (queryToken_)
            adapter_->getQueryPreferences(queryToken_);
        else if (historyToken_)
            adapter_->getHistoryPolicy(historyToken_);
        else if (assistantToken_)
            adapter_->getAssistantEnabled(assistantToken_);
    }
    return !guard.isNull();
}
void PreferencesDialog::finishRequests() {
    if (token_ || queryToken_ || historyToken_ || assistantToken_ || appearancePending_)
        return;
    const bool saved = saving_;
    saving_ = false;
    if (!saved)
        ready_ = errors_.isEmpty();
    setBusy(false);
    if (!errors_.isEmpty()) {
        statusLine_->showError(errors_.join(QLatin1Char('\n')));
        return;
    }
    statusLine_->clearReport();
    if (saved) {
        if (confirmedSystemSchemaVisibility_)
            emit systemSchemaVisibilitySaved(*confirmedSystemSchemaVisibility_);
        markDraftClean();
        closeWithSuccess(tr("Settings saved"), savedNote_);
        return;
    }
    markDraftClean();
}
void PreferencesDialog::reject() {
    if (saving_) {
        statusLine_->showProgress(tr("Saving settings… Wait for storage to finish."));
        return;
    }
    DialogShell::reject();
}
void PreferencesDialog::closeEvent(QCloseEvent* event) {
    if (saving_) {
        statusLine_->showProgress(tr("Saving settings… Wait for storage to finish."));
        event->ignore();
        return;
    }
    DialogShell::closeEvent(event);
}
void PreferencesDialog::showPage(PreferencesPage page) {
    static_cast<QTabWidget*>(pages_)->setCurrentIndex(int(page));
}
void PreferencesDialog::setStatus(const QString& message) {
    if (message.isEmpty())
        statusLine_->clearReport();
    else
        statusLine_->showInfo(message);
}
}
