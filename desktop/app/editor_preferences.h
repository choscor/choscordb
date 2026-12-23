#pragma once
#include "models/shortcut_catalog.h"
#include "widgets/preferences_dialog/preferences_dialog.h"
#include <QHash>
#include <QKeySequence>
#include <QObject>
#include <QPointer>
#include <QSet>
class QAction;
namespace choscordb {
class MainWindow;
class PreferencesDialog;
class AppearanceController;
class SqlEditor;
class QueryWorkspace;
class EditorPreferencesController final : public QObject {
    Q_OBJECT
  public:
    explicit EditorPreferencesController(MainWindow* window);
    void addAction(const QString& id, QAction* action, bool configurable = true);
    void addEditor(SqlEditor* editor);
    void addGrid(QueryWorkspace* grid);
    void initialize(EngineAdapter* adapter);
    void setAppearanceController(AppearanceController* appearance);
    void open(PreferencesPage page);
    const EditorPreferences& preferences() const { return preferences_; }
    QList<ShortcutDescriptor> catalog() const;

  signals:
    void queryPreferencesSaveSubmitted(quint64 token);
    void queryPreferencesConfirmed(const choscordb::QueryPreferences& preferences);
    void historyPolicyConfirmed(const choscordb::HistoryPolicy& policy);
    void systemSchemaVisibilitySaved(bool visible);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    void apply(const EditorPreferences& value);
    void applyFont(SqlEditor* editor);
    void applyGridShortcuts(QueryWorkspace* grid);
    QKeySequence effectiveSequence(const ShortcutDescriptor& descriptor) const;
    MainWindow* window_;
    QPointer<EngineAdapter> adapter_;
    QPointer<PreferencesDialog> dialog_;
    QPointer<AppearanceController> appearance_;
    void yieldDefaults(const QList<ShortcutOverride>& custom);
    QList<ShortcutDescriptor> catalog_;
    QStringList displacedDefaults_;
    QSet<quint64> pendingSaves_;
    QHash<QString, QAction*> actions_;
    QList<QPointer<SqlEditor>> editors_;
    QList<QPointer<QueryWorkspace>> grids_;
    EditorPreferences preferences_;
    bool loading_ = true;
    QString loadNotice_;
};
}
