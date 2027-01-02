#pragma once
#include "design_system/dialog_shell/dialog_shell.h"
#include "models/shortcut_catalog.h"
#include <QPointer>
#include <optional>
class QCheckBox;
class QFontComboBox;
class QFormLayout;
class QKeySequenceEdit;
class QLabel;
class QPushButton;
class QSpinBox;
class QDoubleSpinBox;
class QComboBox;
namespace choscordb {
enum class PreferencesPage { Appearance, Editor, Results, Connections, History, Keyboard };
namespace design {
class FieldValidation;
class StatusLine;
}
class SqlEditor;
class AppearanceController;
class PreferencesDialog final : public DialogShell {
    Q_OBJECT
  public:
    explicit PreferencesDialog(EngineAdapter* adapter, QList<ShortcutDescriptor> catalog,
                               QWidget* parent = nullptr,
                               AppearanceController* appearance = nullptr);
    void showPage(PreferencesPage page);

  signals:
    void preferencesSaveSubmitted(quint64 token);
    void queryPreferencesSaveSubmitted(quint64 token);
    void queryPreferencesConfirmed(const choscordb::QueryPreferences& preferences);
    void historyPolicyConfirmed(const choscordb::HistoryPolicy& policy);
    void systemSchemaVisibilitySaved(bool visible);

  protected:
    void reject() override;
    void closeEvent(QCloseEvent* event) override;

  private:
    void setStatus(const QString& message);
    EditorPreferences draft() const;
    void fill(const EditorPreferences& preferences);
    void updatePreview();
    void fitPreview();
    void addShortcuts(QFormLayout& keys);
    void updateAppearanceStatus();
    void apply();
    void setBusy(bool busy);
    void finishRequests();
    void fillQuery(const QueryPreferences& value);
    void fillHistory(const HistoryPolicy& value);
    bool advanceLoad();
    bool placeValidationError(const ShortcutValidation& validation);
    [[nodiscard]] ShortcutValidation typingConflict(const QList<ShortcutOverride>& custom) const;
    design::StatusLine* statusLine_;
    QLabel* status_;
    QPointer<EngineAdapter> adapter_;
    QPointer<AppearanceController> appearance_;
    QList<ShortcutDescriptor> catalog_;
    QList<QKeySequenceEdit*> sequences_;
    QList<design::FieldValidation*> sequenceValidations_;
    QFontComboBox* font_;
    QCheckBox* system_;
    QSpinBox* size_;
    QSpinBox* formatIndent_ = nullptr;
    QCheckBox* formatUppercase_ = nullptr;
    QSpinBox *pageSize_, *timeout_, *connectionTimeout_;
    QDoubleSpinBox *historyDays_, *historyRecords_;
    QCheckBox* recordHistory_;
    QCheckBox* showSystemSchemas_;
    QCheckBox* assistants_;
    QueryPreferences loadedQuery_;
    QString savedNote_;
    SqlEditor* preview_;
    QWidget* pages_;
    QLabel* appearanceStatus_ = nullptr;
    QString appearanceWarning_;
    bool forcedContrast_ = false;
    QComboBox* theme_ = nullptr;
    QPushButton *apply_ = nullptr, *reset_ = nullptr, *retryAppearance_ = nullptr;
    quint64 token_ = 0, queryToken_ = 0, historyToken_ = 0, assistantToken_ = 0;
    quint64 appearanceRevision_ = 0;
    bool appearancePending_ = false;
    QStringList errors_;
    std::optional<bool> confirmedSystemSchemaVisibility_;
    bool busy_ = false, ready_ = false, saving_ = false, appearanceValid_ = true;
};
}
