#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/navigator_controller.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "confirmation_checks.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "models/navigator_model.h"
#include "sharded_test_main.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemView>
#include <QAction>
#include <QCheckBox>
#include <QComboBox>
#include <QCompleter>
#include <QDialog>
#include <QEventLoop>
#include <QFormLayout>
#include <QHash>
#include <QKeySequenceEdit>
#include <QLabel>
#include <QPointer>
#include <QPushButton>
#include <QSignalSpy>
#include <QSpinBox>
#include <QTabWidget>
#include <QTableView>
#include <QTemporaryDir>
#include <QTimer>
#include <QTreeView>
#include <Qsci/qscilexer.h>
#include <QtTest>
static bool storeAppearanceText(const QString& path, const QString& text) {
    using namespace choscordb;
    bool connected = false, completed = false;
    EngineAdapter writer(nullptr, path);
    QSignalSpy storageOpened(&writer, &EngineAdapter::appearanceLayoutReady);
    if (!writer.getAppearanceLayout(901) ||
        !QTest::qWaitFor([&] { return !storageOpened.isEmpty(); }))
        return false;
    QObject::connect(&writer, &EngineAdapter::eventReady, &writer, [&](const BridgeEvent& event) {
        const auto kind = QString::fromUtf8(event.kind.data(), qsizetype(event.kind.size()));
        connected = connected || kind == "connected";
        completed = completed ||
                    (kind == "query_state" && (event.query_state == QueryStateDto::CompletedRows ||
                                               event.query_state == QueryStateDto::CompletedEmpty));
    });
    const auto connection = writer.connectSqlite(path);
    if (!connection || !QTest::qWaitFor([&] { return connected; }))
        return false;
    const auto query = writer.execute(
        *connection,
        QStringLiteral("INSERT INTO appearance_layout(singleton,value) VALUES(1,'%1')").arg(text));
    if (!query)
        return false;
    writer.fetchPage(*query);
    return QTest::qWaitFor([&] { return completed; });
}
class PreferencesWorkspaceTest : public QObject {
    Q_OBJECT
  private slots:
    void gridDefaultsDoNotReuseWindowKeysForOtherCommands() {
        choscordb::MainWindow window;
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        auto* form = dialog->findChild<QKeySequenceEdit*>("shortcut_grid_add_row")
                         ->parentWidget()
                         ->parentWidget()
                         ->findChild<QFormLayout*>();
        QVERIFY(form);
        QHash<QString, QString> windowKeys, gridKeys;
        for (auto* edit : dialog->findChildren<QKeySequenceEdit*>()) {
            if (!edit->objectName().startsWith("shortcut_") || edit->keySequence().isEmpty())
                continue;
            auto* label = qobject_cast<QLabel*>(form->labelForField(edit->parentWidget()));
            QVERIFY(label);
            (edit->objectName().startsWith("shortcut_grid_") ? gridKeys : windowKeys)
                .insert(edit->keySequence().toString(QKeySequence::PortableText),
                        label->text().remove('&'));
        }
        dialog->reject();
        QVERIFY(!gridKeys.isEmpty());
        QStringList reused;
        for (auto it = gridKeys.cbegin(); it != gridKeys.cend(); ++it)
            if (windowKeys.contains(it.key()) && windowKeys.value(it.key()) != it.value())
                reused << it.key();
        QVERIFY2(reused.isEmpty(), qPrintable(reused.join(", ")));
    }
    void everyWindowCommandWithAKeyIsInTheShortcutCatalog() {
        choscordb::MainWindow window;
        window.findChild<QAction*>("newQuery")->trigger();
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        QSet<QString> catalogued;
        for (auto* edit : dialog->findChildren<QKeySequenceEdit*>())
            if (edit->objectName().startsWith("shortcut_"))
                catalogued.insert(edit->keySequence().toString(QKeySequence::PortableText));
        dialog->reject();
        QStringList missing;
        for (auto* action : window.findChildren<QAction*>()) {
            if (action->shortcut().isEmpty() || action->menuRole() == QAction::QuitRole)
                continue;
            const auto key = action->shortcut().toString(QKeySequence::PortableText);
            if (!catalogued.contains(key))
                missing << action->text() + QLatin1Char('|') + key;
        }
        missing.removeDuplicates();
        QVERIFY2(missing.isEmpty(), qPrintable(missing.join(", ")));
    }
    void savedVisibilityUpdatesTwoRootsAndTheEditorsConnectionTarget() {
        using namespace choscordb;
        QTemporaryDir directory;
        MainWindow window(nullptr, directory.filePath("integration.sqlite"));
        auto* workspace = window.findChild<QueryWorkspace*>();
        QVERIFY(workspace);
        QSignalSpy profilesReady(workspace->adapter(), &EngineAdapter::profilesReady);
        window.show();
        QTRY_VERIFY(profilesReady.count() >= 1);
        auto* controller = window.findChild<NavigatorController*>();
        auto* tree = window.findChild<QTreeView*>("databaseNavigator");
        QVERIFY(workspace && controller && tree);
        auto* model = controller->model();
        QObject::disconnect(model, &NavigatorModel::childrenRequested, workspace->adapter(),
                            &EngineAdapter::loadMetadata);
        QSignalSpy ready(workspace, &QueryWorkspace::connectionReady);
        workspace->connectSqlite(":memory:");
        QTRY_COMPARE(ready.count(), 1);
        workspace->connectSqlite(":memory:");
        QTRY_COMPARE(ready.count(), 2);
        const auto first = ready.at(0).at(0).toULongLong();
        const auto second = ready.at(1).at(0).toULongLong();
        controller->setDriverResolver([first, second](quint64 connection) {
            return connection == first || connection == second ? QStringLiteral("postgres")
                                                               : QStringLiteral("sqlite");
        });
        QSignalSpy requests(model, &NavigatorModel::childrenRequested);
        int expectedRequests = 0;
        for (const auto connection : {first, second}) {
            QModelIndex root;
            for (int row = 0; row < model->rowCount(); ++row) {
                const auto candidate = model->index(row, 0);
                if (candidate.data(NavigatorModel::ConnectionRole).toULongLong() == connection)
                    root = candidate;
            }
            QVERIFY(root.isValid());
            model->refresh(root);
            ++expectedRequests;
            QTRY_COMPARE(requests.count(), expectedRequests);
            const auto databaseId = QStringLiteral("db-%1").arg(connection);
            QVERIFY(model->applyChildren(connection, {}, requests.last().at(2).toULongLong(),
                                         {{databaseId, "database", "database", "database", true}}));
            const auto database = model->index(0, 0, root);
            model->fetchMore(database);
            ++expectedRequests;
            QTRY_COMPARE(requests.count(), expectedRequests);
            const auto system =
                connection == first ? QStringLiteral("pg_catalog") : QStringLiteral("pg_temp_7");
            const auto ordinary =
                connection == first ? QStringLiteral("app_one") : QStringLiteral("app_two");
            QVERIFY(model->applyChildren(
                connection, databaseId, requests.last().at(2).toULongLong(),
                {{QStringLiteral("system-%1").arg(connection), system, system, "schema", false},
                 {QStringLiteral("app-%1").arg(connection), ordinary, ordinary, "schema", false}}));
        }
        controller->setVisibleConnections({first, second});
        auto* visible = tree->model();
        for (int row = 0; row < 2; ++row) {
            const auto database = visible->index(0, 0, visible->index(row, 0));
            QCOMPARE(visible->rowCount(database), 1);
        }
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        auto* checkbox = dialog->findChild<QCheckBox*>("preferencesShowSystemSchemas");
        QTRY_VERIFY(checkbox->isEnabled());
        checkbox->setChecked(true);
        dialog->findChild<QPushButton*>("preferencesApply")->click();
        QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
        for (int row = 0; row < 2; ++row) {
            const auto database = visible->index(0, 0, visible->index(row, 0));
            QCOMPARE(visible->rowCount(database), 2);
        }
        auto* newQuery = window.findChild<QAction*>("newQuery");
        QTRY_VERIFY(newQuery->isEnabled());
        newQuery->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<SqlEditor*>(tabs->currentWidget());
        QVERIFY(editor);
        editor->setConnectionTarget(first, "First");
        workspace->documentChanged();
        QCOMPARE(editor->connectionTarget().value_or(0), first);
        controller->setVisibleConnections({second});
        editor->setText("pg_cat");
        editor->SendScintilla(QsciScintilla::SCI_GOTOPOS, 6);
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        QCoreApplication::processEvents();
        auto* completion = window.findChild<EditorCompletionController*>();
        auto* completer = completion->findChild<QCompleter*>();
        window.findChild<QAction*>("completeSql")->trigger();
        QTRY_VERIFY2(completer->popup()->isVisible(),
                     qPrintable(QString("focus=%1 editorVisible=%2 target=%3 cursor=%4 rows=%5")
                                    .arg(editor->hasFocus())
                                    .arg(editor->isVisible())
                                    .arg(completer->widget() == editor)
                                    .arg(editor->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS))
                                    .arg(completer->popup()->model()->rowCount())));
        QVERIFY(completer->completionModel()->index(0, 0).data().toString().contains("pg_catalog"));
        window.findChild<QAction*>("preferences")->trigger();
        dialog = window.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        checkbox = dialog->findChild<QCheckBox*>("preferencesShowSystemSchemas");
        QTRY_VERIFY(checkbox->isEnabled());
        checkbox->setChecked(false);
        dialog->findChild<QPushButton*>("preferencesApply")->click();
        QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
        controller->setVisibleConnections({first, second});
        for (int row = 0; row < 2; ++row) {
            const auto database = visible->index(0, 0, visible->index(row, 0));
            QCOMPARE(visible->rowCount(database), 1);
        }
        window.findChild<QAction*>("completeSql")->trigger();
        QTRY_COMPARE(completer->completionModel()->rowCount(), 0);
        QVERIFY(!completer->popup()->isVisible());
        window.findChild<QAction*>("preferences")->trigger();
        dialog = window.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        checkbox = dialog->findChild<QCheckBox*>("preferencesShowSystemSchemas");
        QTRY_VERIFY(checkbox->isEnabled());
        checkbox->setChecked(true);
        workspace->adapter()->shutdown();
        dialog->findChild<QPushButton*>("preferencesApply")->click();
        QTRY_VERIFY(dialog->findChild<QPushButton*>("preferencesApply")->isEnabled());
        QVERIFY(dialog->isVisible());
        QVERIFY(!model->showSystemSchemas());
        for (int row = 0; row < 2; ++row) {
            const auto database = visible->index(0, 0, visible->index(row, 0));
            QCOMPARE(visible->rowCount(database), 1);
        }
        window.findChild<QAction*>("completeSql")->trigger();
        QTRY_COMPARE(completer->completionModel()->rowCount(), 0);
    }
    void systemSchemaVisibilityAppliesOnlyAfterSaveAndSurvivesRestart() {
        using namespace choscordb;
        QTemporaryDir directory;
        const auto path = directory.filePath("system-schema-visibility.sqlite");
        {
            MainWindow window(nullptr, path);
            window.show();
            auto* model = window.findChild<NavigatorModel*>();
            QVERIFY(model);
            QVERIFY(!model->showSystemSchemas());
            window.findChild<QAction*>("preferences")->trigger();
            auto* dialog = window.findChild<QDialog*>("preferencesDialog");
            QVERIFY(dialog);
            auto* checkbox = dialog->findChild<QCheckBox*>("preferencesShowSystemSchemas");
            QVERIFY(checkbox);
            QTRY_VERIFY(checkbox->isEnabled());
            QVERIFY(!checkbox->isChecked());
            checkbox->setChecked(true);
            const auto prompt = confirmNextPrompt();
            dialog->findChild<QPushButton*>("preferencesClose")->click();
            QCOMPARE(*prompt, QString("Discard changes?"));
            QVERIFY(!model->showSystemSchemas());
            QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
            window.findChild<QAction*>("preferences")->trigger();
            dialog = window.findChild<QDialog*>("preferencesDialog");
            QVERIFY(dialog);
            checkbox = dialog->findChild<QCheckBox*>("preferencesShowSystemSchemas");
            QTRY_VERIFY(checkbox->isEnabled());
            QVERIFY(!checkbox->isChecked());
            checkbox->setChecked(true);
            dialog->findChild<QPushButton*>("preferencesApply")->click();
            QTRY_VERIFY(model->showSystemSchemas());
            QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
            window.close();
        }
        MainWindow restarted(nullptr, path);
        restarted.show();
        auto* model = restarted.findChild<NavigatorModel*>();
        QVERIFY(model);
        QTRY_VERIFY(model->showSystemSchemas());
        restarted.findChild<QAction*>("preferences")->trigger();
        auto* dialog = restarted.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        auto* checkbox = dialog->findChild<QCheckBox*>("preferencesShowSystemSchemas");
        QTRY_VERIFY(checkbox->isEnabled());
        QVERIFY(checkbox->isChecked());
        dialog->findChild<QPushButton*>("preferencesReset")->click();
        QVERIFY(!checkbox->isChecked());
        dialog->findChild<QPushButton*>("preferencesApply")->click();
        QTRY_VERIFY(!model->showSystemSchemas());
    }
    void connectionTimeoutPreferencePersistsAcrossRestart() {
        using namespace choscordb;
        QTemporaryDir directory;
        const auto path = directory.filePath("connection-timeout.sqlite");
        {
            MainWindow window(nullptr, path);
            window.show();
            window.findChild<QAction*>("preferences")->trigger();
            auto* dialog = window.findChild<QDialog*>("preferencesDialog");
            QVERIFY(dialog);
            auto* timeout = dialog->findChild<QSpinBox*>("connectionTimeoutSeconds");
            QVERIFY(timeout);
            QTRY_VERIFY(timeout->isEnabled());
            QCOMPARE(timeout->value(), 20);
            timeout->setValue(27);
            auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
            QTRY_VERIFY(apply->isEnabled());
            apply->click();
            QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
            window.close();
        }
        MainWindow restarted(nullptr, path);
        restarted.show();
        restarted.findChild<QAction*>("preferences")->trigger();
        auto* dialog = restarted.findChild<QDialog*>("preferencesDialog");
        QVERIFY(dialog);
        auto* timeout = dialog->findChild<QSpinBox*>("connectionTimeoutSeconds");
        QVERIFY(timeout);
        QTRY_VERIFY(timeout->isEnabled());
        QCOMPARE(timeout->value(), 27);
    }
    void stopOnFirstErrorSurvivesRestartAndAPreferencesSave() {
        using namespace choscordb;
        QTemporaryDir directory;
        const auto path = directory.filePath("stop-on-first-error.sqlite");
        {
            MainWindow window(nullptr, path);
            window.show();
            auto* stop = window.findChild<QAction*>("stopOnFirstError");
            QVERIFY(stop);
            QTRY_VERIFY(stop->isEnabled());
            QVERIFY(stop->isChecked());
            stop->trigger();
            QVERIFY(!stop->isChecked());
            auto* workspace = window.findChild<QueryWorkspace*>();
            QTRY_VERIFY(!workspace->queryPreferences().stopOnFirstError);
            window.findChild<QAction*>("preferences")->trigger();
            auto* dialog = window.findChild<QDialog*>("preferencesDialog");
            QVERIFY(dialog);
            auto* timeout = dialog->findChild<QSpinBox*>("connectionTimeoutSeconds");
            QTRY_VERIFY(timeout->isEnabled());
            timeout->setValue(31);
            dialog->findChild<QPushButton*>("preferencesApply")->click();
            QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
            QTRY_COMPARE(workspace->queryPreferences().connectionTimeoutSeconds, quint32(31));
            QVERIFY(!workspace->queryPreferences().stopOnFirstError);
            QVERIFY(!stop->isChecked());
            window.close();
        }
        MainWindow restarted(nullptr, path);
        restarted.show();
        auto* stop = restarted.findChild<QAction*>("stopOnFirstError");
        QTRY_VERIFY(stop->isEnabled());
        QVERIFY(!stop->isChecked());
    }
    void themePopupRowsKeepTheirHeightAfterAThemeChange() {
        using namespace choscordb;
        MainWindow window;
        window.show();
        auto* appearance = window.findChild<AppearanceController*>();
        QTRY_VERIFY(appearance->isReady());
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        auto* select = dialog->findChild<QComboBox*>("appearanceTheme");
        QTRY_VERIFY(select->isEnabled());
        const auto rowTops = [select] {
            QTest::keyClick(select, Qt::Key_Down, Qt::AltModifier);
            QList<int> tops;
            if (!QTest::qWaitFor([select] { return select->view()->isVisible(); }))
                return tops;
            QTest::qWait(300);
            for (int row = 0; row < select->count(); ++row)
                tops.append(select->view()->visualRect(select->model()->index(row, 0)).top());
            return tops;
        };
        const auto before = rowTops();
        select->view()->setCurrentIndex(select->model()->index(2, 0));
        QTest::keyClick(select->view(), Qt::Key_Return);
        QTRY_VERIFY(!select->view()->isVisible());
        QCOMPARE(rowTops(), before);
        select->hidePopup();
        const auto discard = confirmNextPrompt();
        dialog->reject();
    }
    void theFirstPictureOfTheWindowHasTheSavedTheme() {
        using namespace choscordb;
        QTemporaryDir directory;
        const auto path = directory.filePath("dark.sqlite");
        {
            EngineAdapter writer(nullptr, path);
            AppearanceLayout dark;
            dark.theme = "dark";
            QSignalSpy saved(&writer, &EngineAdapter::appearanceLayoutReady);
            QVERIFY(writer.setAppearanceLayout(dark, 903));
            QTRY_COMPARE(saved.count(), 1);
        }
        MainWindow window(nullptr, path);
        window.open();
        QVERIFY(!window.isVisible());
        QTRY_VERIFY(window.isVisible());
        QCOMPARE(window.findChild<AppearanceController*>()->persisted().theme, QString("dark"));
        QVERIFY(design::resolvedThemeForWidget(window).appearance ==
                design::ResolvedAppearance::Dark);
    }
    void appearanceResetRequiresSaveAndSurvivesRestart_data() {
        QTest::addColumn<bool>("corrupt");
        QTest::addColumn<bool>("save");
        QTest::newRow("valid-close") << false << false;
        QTest::newRow("valid-save") << false << true;
        QTest::newRow("corrupt-close") << true << false;
        QTest::newRow("corrupt-save") << true << true;
    }
    void appearanceResetRequiresSaveAndSurvivesRestart() {
        using namespace choscordb;
        QFETCH(bool, corrupt);
        QFETCH(bool, save);
        QTemporaryDir directory;
        const auto path = directory.filePath("reset.sqlite");
        if (corrupt) {
            QVERIFY(storeAppearanceText(path, "{bad json"));
        } else {
            EngineAdapter writer(nullptr, path);
            AppearanceLayout initial;
            initial.theme = "dark";
            initial.width = 1100;
            initial.height = 760;
            QSignalSpy saved(&writer, &EngineAdapter::appearanceLayoutReady);
            QVERIFY(writer.setAppearanceLayout(initial, 902));
            QTRY_COMPARE(saved.count(), 1);
        }
        {
            MainWindow window(nullptr, path);
            window.show();
            auto* appearance = window.findChild<AppearanceController*>();
            QTRY_VERIFY(appearance->isReady());
            window.findChild<QAction*>("preferences")->trigger();
            auto* dialog = window.findChild<QDialog*>("preferencesDialog");
            auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
            QVERIFY(!dialog->findChild<QPushButton*>("appearanceReset"));
            auto* reset = dialog->findChild<QPushButton*>("preferencesReset");
            QTRY_VERIFY(reset->isEnabled());
            reset->click();
            QTRY_VERIFY(apply->isEnabled());
            if (save) {
                apply->click();
            } else {
                const auto discardPrompt = confirmNextPrompt();
                dialog->findChild<QPushButton*>("preferencesClose")->click();
            }
            QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
            window.close();
            QTRY_VERIFY(!window.isVisible());
        }
        MainWindow restarted(nullptr, path);
        auto* appearance = restarted.findChild<AppearanceController*>();
        QTRY_VERIFY(appearance->isReady());
        if (corrupt && !save) {
            QVERIFY(!appearance->currentWarning().isEmpty());
            QVERIFY(!appearance->canSave());
        } else {
            QVERIFY(appearance->currentWarning().isEmpty());
            QCOMPARE(appearance->persisted().theme, save ? QString("system") : QString("dark"));
            QCOMPARE(appearance->persisted().width, save ? quint32(1280) : quint32(1100));
        }
    }

    void brokenAppearanceRequiresExplicitRepair_data() {
        QTest::addColumn<QString>("payload");
        QTest::newRow("corrupt") << QString("{bad json");
        QTest::newRow("unsupported") << QString("{\"version\":2}");
    }
    void brokenAppearanceRequiresExplicitRepair() {
        using namespace choscordb;
        QFETCH(QString, payload);
        QTemporaryDir directory;
        const auto path = directory.filePath("broken-appearance.sqlite");
        QVERIFY(storeAppearanceText(path, payload));
        MainWindow window(nullptr, path);
        window.show();
        auto* appearance = window.findChild<AppearanceController*>();
        QTRY_VERIFY(appearance->isReady());
        QVERIFY(!appearance->currentWarning().isEmpty());
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
        QTRY_VERIFY(dialog->findChild<QSpinBox*>("preferencesFontSize")->isEnabled());
        QVERIFY(!apply->isEnabled());
        auto* warning = dialog->findChild<QLabel*>("appearanceStatus");
        QVERIFY(!warning->text().isEmpty());
        QSignalSpy saved(appearance, &AppearanceController::saveFinished);
        appearance->applyPreview();
        QTRY_COMPARE(saved.count(), 1);
        QVERIFY(!saved.first().first().toBool());
        QSignalSpy retried(appearance, &AppearanceController::readyChanged);
        dialog->findChild<QPushButton*>("appearanceRetry")->click();
        QTRY_COMPARE(retried.count(), 1);
        QVERIFY(!warning->text().isEmpty());
        QVERIFY(!apply->isEnabled());
        dialog->findChild<QPushButton*>("preferencesReset")->click();
        QTRY_VERIFY(warning->text().isEmpty());
        QTRY_VERIFY(apply->isEnabled());
        const auto discardPrompt = confirmNextPrompt();
        dialog->reject();
        QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
        window.close();
        QTRY_VERIFY(!window.isVisible());
    }

    void invalidThemeKeepsLastValidPreview() {
        choscordb::MainWindow window;
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        auto* theme = window.findChild<choscordb::design::ThemeManager*>();
        QTRY_VERIFY(appearance->isReady());
        QVERIFY(appearance->preview("dark"));
        QSignalSpy warning(appearance, &choscordb::AppearanceController::warningChanged);
        QVERIFY(!appearance->preview("sepia"));
        QCOMPARE(theme->mode(), choscordb::design::ThemeMode::Dark);
        QVERIFY(!warning.last().first().toString().isEmpty());
        appearance->cancelPreview();
        QCOMPARE(theme->mode(), choscordb::design::ThemeMode::System);
    }

    void aNewWindowFitsAScreenThatIsNarrowerThanItsDefault() {
        using namespace choscordb;
        MainWindow window;
        const auto available = window.screen()->availableGeometry();
        QVERIFY(available.width() < static_cast<int>(AppearanceLayout{}.width));
        window.show();
        QTRY_VERIFY(window.findChild<AppearanceController*>()->isReady());
        QCOMPARE(window.width(), std::max(available.width(), window.minimumWidth()));
        QCOMPARE(window.x(), available.left());
    }

    void themeOnlyApplyRetainsGeometry() {
        using namespace choscordb;
        QTemporaryDir directory;
        const auto path = directory.filePath("legacy.sqlite");
        AppearanceLayout legacy;
        legacy.theme = "dark";
        legacy.width = 960;
        legacy.height = 740;
        legacy.navigatorWidth = 300;
        legacy.editorResultsSplit = 600;
        {
            EngineAdapter adapter(nullptr, path);
            QSignalSpy saved(&adapter, &EngineAdapter::appearanceLayoutReady);
            QVERIFY(adapter.setAppearanceLayout(legacy, 910));
            QTRY_COMPARE(saved.count(), 1);
        }
        {
            MainWindow window(nullptr, path);
            window.show();
            auto* appearance = window.findChild<AppearanceController*>();
            auto* theme = window.findChild<design::ThemeManager*>();
            QTRY_VERIFY(appearance->isReady());
            QCOMPARE(appearance->persisted().editorResultsSplit, quint16(600));
            QCOMPARE(window.size(), QSize(960, 740));
            window.findChild<QAction*>("preferences")->trigger();
            auto* dialog = window.findChild<QDialog*>("preferencesDialog");
            auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
            QTRY_VERIFY(apply->isEnabled());
            auto* mode = dialog->findChild<QComboBox*>("appearanceTheme");
            mode->setCurrentIndex(mode->findData("light"));
            QCOMPARE(theme->mode(), design::ThemeMode::Light);
            QSignalSpy saved(appearance, &AppearanceController::saveFinished);
            apply->click();
            QTRY_COMPARE(saved.count(), 1);
            QVERIFY(saved.first().first().toBool());
            QCOMPARE(appearance->persisted().theme, QString("light"));
            QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
            window.findChild<QAction*>("preferences")->trigger();
            dialog = window.findChild<QDialog*>("preferencesDialog");
            mode = dialog->findChild<QComboBox*>("appearanceTheme");
            QTRY_VERIFY(dialog->findChild<QPushButton*>("preferencesApply")->isEnabled());
            mode->setCurrentIndex(mode->findData("dark"));
            const auto prompt = confirmNextPrompt();
            dialog->reject();
            QCOMPARE(*prompt, QString("Discard changes?"));
            QCOMPARE(theme->mode(), design::ThemeMode::Light);
            window.close();
            QTRY_VERIFY(!window.isVisible());
        }
        EngineAdapter restarted(nullptr, path);
        QSignalSpy loaded(&restarted, &EngineAdapter::appearanceLayoutReady);
        QVERIFY(restarted.getAppearanceLayout(911));
        QTRY_COMPARE(loaded.count(), 1);
        const auto value = qvariant_cast<AppearanceLayout>(loaded.first().at(2));
        QCOMPARE(value.theme, QString("light"));
        QCOMPARE(value.width, quint32(960));
        QCOMPARE(value.height, quint32(740));
    }

    void appearanceReadinessDuringPreviewKeepsSaveEnabled() {
        QTemporaryDir directory;
        choscordb::MainWindow window(nullptr, directory.filePath("preview-readiness.sqlite"));
        window.show();
        auto* appearance = window.findChild<choscordb::AppearanceController*>();
        QTRY_VERIFY(appearance->canSave());
        QSignalSpy reloaded(appearance, &choscordb::AppearanceController::readyChanged);
        bool readyDuringPreview = false;
        QObject notificationObserver;
        connect(appearance, &choscordb::AppearanceController::warningChanged, &notificationObserver,
                [&](const QString& message) {
                    if (message.isEmpty() || !reloaded.isEmpty())
                        return;
                    QEventLoop delivery;
                    connect(appearance, &choscordb::AppearanceController::readyChanged, &delivery,
                            &QEventLoop::quit);
                    QTimer::singleShot(5000, &delivery, &QEventLoop::quit);
                    delivery.exec();
                    readyDuringPreview = !reloaded.isEmpty();
                });
        appearance->retry();
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        QVERIFY(readyDuringPreview);
        QVERIFY(reloaded.last().first().toBool());
        QVERIFY(appearance->canSave());
        QTRY_VERIFY(dialog->findChild<QSpinBox*>("preferencesFontSize")->isEnabled());
        QVERIFY(dialog->findChild<QPushButton*>("preferencesApply")->isEnabled());
        dialog->close();
        window.close();
        QTRY_VERIFY(!window.isVisible());
    }

    void savedPreferencesSurviveDialogClosureAndRestart() {
        QTemporaryDir directory;
        const auto path = directory.filePath("preferences.sqlite");
        {
            choscordb::MainWindow window(nullptr, path);
            window.show();
            auto* tabs = window.findChild<QTabWidget*>("editorTabs");
            QTRY_VERIFY(tabs->isEnabled());
            window.findChild<QAction*>("preferences")->trigger();
            auto* dialog = window.findChild<QDialog*>("preferencesDialog");
            auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
            QTRY_VERIFY(apply->isEnabled());
            dialog->findChild<QSpinBox*>("preferencesFontSize")->setValue(19);
            dialog->findChild<QKeySequenceEdit*>("shortcut_find")
                ->setKeySequence(QKeySequence("Ctrl+J"));
            apply->click();
            delete dialog;
            QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
            window.findChild<QAction*>("newQuery")->trigger();
            auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
            QTRY_COMPARE(editor->lexer()->defaultFont().pointSize(), 19);
            auto* adapter = window.findChild<choscordb::EngineAdapter*>();
            choscordb::EditorPreferences stale;
            stale.fontSize = 35;
            emit adapter->editorPreferencesReady(123456, stale);
            emit adapter->editorPreferencesReady(quint64(1) << 56, stale);
            QCOMPARE(editor->lexer()->defaultFont().pointSize(), 19);
            window.close();
            QTRY_VERIFY(!window.isVisible());
        }
        choscordb::MainWindow restarted(nullptr, path);
        restarted.show();
        auto* tabs = restarted.findChild<QTabWidget*>("editorTabs");
        QTRY_VERIFY(tabs->isEnabled());
        QTRY_VERIFY(restarted.findChild<QAction*>("newQuery")->isEnabled());
        restarted.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        QTRY_COMPARE(editor->lexer()->defaultFont().pointSize(), 19);
        QCOMPARE(restarted.findChild<QAction*>("command_find")->shortcut(), QKeySequence("Ctrl+J"));
        restarted.findChild<QAction*>("preferences")->trigger();
        auto* dialog = restarted.findChild<QDialog*>("preferencesDialog");
        auto* appearance = restarted.findChild<choscordb::AppearanceController*>();
        QTRY_VERIFY2(
            dialog->findChild<QPushButton*>("preferencesApply")->isEnabled(),
            qPrintable(QString("%1 | %2 | appearance ready=%3, save=%4 | dialog enabled=%5, "
                               "save explicitly disabled=%6")
                           .arg(dialog->findChild<QLabel*>("preferencesStatus")->text(),
                                appearance->currentWarning())
                           .arg(appearance->isReady())
                           .arg(appearance->canSave())
                           .arg(dialog->isEnabled())
                           .arg(dialog->findChild<QPushButton*>("preferencesApply")
                                    ->testAttribute(Qt::WA_ForceDisabled))));
        QVERIFY(dialog->grab().save("native-preferences.png"));
        dialog->close();
        restarted.close();
        QTRY_VERIFY(!restarted.isVisible());
    }
    void gridShortcutOverrideReachesEveryGridAndSurvivesRestart() {
        QTemporaryDir directory;
        const auto path = directory.filePath("preferences.sqlite");
        const auto gridActions = [](choscordb::MainWindow& window, const QString& label) {
            QList<QAction*> found;
            for (auto* grid : window.findChildren<QTableView*>())
                for (auto* action : grid->actions())
                    if (action->text() == label)
                        found.append(action);
            return found;
        };
        const auto addRowKeys = [&gridActions](choscordb::MainWindow& window) {
            QList<QKeySequence> keys;
            for (auto* action : gridActions(window, "Add row"))
                keys.append(action->shortcut());
            return keys;
        };
        const QKeySequence custom("Ctrl+J");
        {
            choscordb::MainWindow window(nullptr, path);
            window.show();
            QTRY_VERIFY(window.findChild<QTabWidget*>("editorTabs")->isEnabled());
            window.findChild<QAction*>("preferences")->trigger();
            const QPointer<QDialog> dialog = window.findChild<QDialog*>("preferencesDialog");
            auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
            QTRY_VERIFY(apply->isEnabled());
            auto* heading = dialog->findChild<QLabel*>("shortcutGroupResultGrid");
            QVERIFY(heading);
            QCOMPARE(heading->text(), QString("Result grid"));
            for (const char* id :
                 {"grid_add_row", "grid_duplicate_row", "grid_delete_rows", "grid_restore_rows",
                  "grid_set_null", "grid_edit_cell", "grid_apply_edits", "grid_discard_edits"})
                QVERIFY2(
                    dialog->findChild<QKeySequenceEdit*>(QString("shortcut_") + id)->isEnabled(),
                    id);
            QVERIFY(!dialog->findChild<QKeySequenceEdit*>("shortcut_grid_copy")->isEnabled());
            dialog->findChild<QKeySequenceEdit*>("shortcut_grid_add_row")->setKeySequence(custom);
            dialog->findChild<QKeySequenceEdit*>("shortcut_grid_set_null")
                ->setKeySequence(QKeySequence("Ctrl+K"));
            apply->click();
            QTRY_VERIFY(!dialog || !dialog->isVisible());
            auto* sql = window.findChild<choscordb::QueryWorkspace*>();
            QSignalSpy connected(sql, &choscordb::QueryWorkspace::connectionReady);
            sql->connectSqlite(":memory:");
            QTRY_COMPARE(connected.count(), 1);
            const auto connection = connected.at(0).at(0).toULongLong();
            emit window.objectContextSelected(connection, R"(["main","first"])", "first", "table");
            QTRY_VERIFY(sql->navigationAllowed());
            emit window.objectContextSelected(connection, R"(["main","second"])", "second",
                                              "table");
            const auto keys = addRowKeys(window);
            QCOMPARE(keys.size(), 3);
            QCOMPARE(keys, QList<QKeySequence>({custom, custom, custom}));
            window.close();
            QTRY_VERIFY(!window.isVisible());
        }
        choscordb::MainWindow restarted(nullptr, path);
        restarted.show();
        QTRY_VERIFY(restarted.findChild<QTabWidget*>("editorTabs")->isEnabled());
        QTRY_COMPARE(addRowKeys(restarted), QList<QKeySequence>(3, custom));
        const auto setNulls = gridActions(restarted, "Set NULL");
        QCOMPARE(setNulls.size(), 3);
        for (auto* setNull : setNulls)
            QCOMPARE(setNull->shortcuts(), QList<QKeySequence>({QKeySequence("Ctrl+K"),
                                                                QKeySequence(Qt::Key_Backspace)}));
        restarted.close();
        QTRY_VERIFY(!restarted.isVisible());
    }
    void shutdownRejectsLateProfileMutations() {
        choscordb::EngineAdapter adapter;
        QSignalSpy failed(&adapter, &choscordb::EngineAdapter::profileFailed);
        adapter.beginShutdown();
        choscordb::SavedProfile profile;
        profile.id = "closing-profile";
        profile.name = "Closing profile";
        profile.path = ":memory:";
        adapter.saveProfile(profile, 501);
        adapter.duplicateProfile(profile.id, "Copy", 502);
        adapter.deleteProfile(profile.id, 503);
        QCOMPARE(failed.count(), 3);
        for (const auto& event : failed)
            QVERIFY(event.at(1).toString().contains("closing"));
    }
    void conflictingStoredShortcutsAtStartupShowANoticeNotAModal() {
        using namespace choscordb;
        QTemporaryDir directory;
        const auto path = directory.filePath("integration.sqlite");
        {
            MainWindow window(nullptr, path);
            auto* adapter = window.findChild<QueryWorkspace*>()->adapter();
            QSignalSpy saved(adapter, &EngineAdapter::editorPreferencesReady);
            EditorPreferences preferences;
            preferences.shortcuts = {{"run_statement", "Ctrl+Shift+F9"},
                                     {"run_all", "Ctrl+Shift+F9"}};
            QVERIFY(adapter->setEditorPreferences(preferences, 77));
            QTRY_VERIFY(std::any_of(saved.cbegin(), saved.cend(), [](const QList<QVariant>& args) {
                return args.at(0).toULongLong() == 77;
            }));
        }
        MainWindow window(nullptr, path);
        window.show();
        auto* toast = window.findChild<ToastRegion*>("toastRegion");
        QVERIFY(toast);
        QTRY_VERIFY(toast->text().contains("conflict"));
    }
    void shutdownRejectsSettingsAfterItsFlushBarrier() {
        choscordb::EngineAdapter adapter;
        QSignalSpy saved(&adapter, &choscordb::EngineAdapter::editorPreferencesReady);
        QSignalSpy closed(&adapter, &choscordb::EngineAdapter::shutdownReady);
        choscordb::EditorPreferences preferences;
        preferences.fontSize = 21;
        QVERIFY(adapter.setEditorPreferences(preferences, 42));
        adapter.beginShutdown();
        QVERIFY(!adapter.setEditorPreferences(preferences, 43));
        QTRY_COMPARE(closed.count(), 1);
        QCOMPARE(saved.count(), 1);
        QCOMPARE(saved.first().at(0).toULongLong(), quint64(42));
    }
    void customizedAndDisabledUndoAffectActualKeyboardInput_data() {
        QTest::addColumn<QString>("binding");
        QTest::newRow("native-collision") << QString("Ctrl+U");
        QTest::newRow("multi-chord") << QString("Ctrl+J, Ctrl+U");
    }
    void customizedAndDisabledUndoAffectActualKeyboardInput() {
        QFETCH(QString, binding);
        choscordb::MainWindow window;
        window.show();
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        window.findChild<QAction*>("preferences")->trigger();
        auto* dialog = window.findChild<QDialog*>("preferencesDialog");
        auto* apply = dialog->findChild<QPushButton*>("preferencesApply");
        QTRY_VERIFY(apply->isEnabled());
        dialog->findChild<QKeySequenceEdit*>("shortcut_undo")
            ->setKeySequence(QKeySequence(binding));
        apply->click();
        QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        editor->setText("SELECT 1");
        editor->setCursorPosition(0, 8);
        QTest::keyClicks(editor, ";");
        QCOMPARE(editor->text(), QString("SELECT 1;"));
        QTest::keySequence(editor, QKeySequence::Undo);
        QCOMPARE(editor->text(), QString("SELECT 1;"));
        QTest::keySequence(editor, QKeySequence(binding));
        QCOMPARE(editor->text(), QString("SELECT 1"));
        window.findChild<QAction*>("preferences")->trigger();
        dialog = window.findChild<QDialog*>("preferencesDialog");
        apply = dialog->findChild<QPushButton*>("preferencesApply");
        QTRY_VERIFY(apply->isEnabled());
        dialog->findChild<QKeySequenceEdit*>("shortcut_undo")->setKeySequence({});
        apply->click();
        QTRY_VERIFY(!window.findChild<QDialog*>("preferencesDialog"));
        window.activateWindow();
        editor->setFocus();
        QTRY_VERIFY(editor->hasFocus());
        editor->setCursorPosition(0, 8);
        QTest::keyClicks(editor, ";");
        QTest::keySequence(editor, QKeySequence::Undo);
        QCOMPARE(editor->text(), QString("SELECT 1;"));
    }
    void confirmedPreferencesReachExistingAndNewEditors() {
        choscordb::MainWindow window;
        window.show();
        auto* tabs = window.findChild<QTabWidget*>("editorTabs");
        QTRY_VERIFY(window.findChild<QAction*>("newQuery")->isEnabled());
        window.findChild<QAction*>("newQuery")->trigger();
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        auto* preferences = window.findChild<QAction*>("preferences");
        QVERIFY(preferences);
        preferences->trigger();
        auto* apply = window.findChild<QPushButton*>("preferencesApply");
        QVERIFY(apply);
        QTRY_VERIFY(apply->isEnabled());
        editor->setText("SELECT 1");
        window.findChild<QSpinBox*>("preferencesFontSize")->setValue(23);
        window.findChild<QKeySequenceEdit*>("shortcut_find")
            ->setKeySequence(QKeySequence("Ctrl+J"));
        apply->click();
        QTRY_COMPARE(editor->lexer()->defaultFont().pointSize(), 23);
        QCOMPARE(editor->text(), QString("SELECT 1"));
        QCOMPARE(window.findChild<QAction*>("command_find")->shortcut(), QKeySequence("Ctrl+J"));
        auto* newQuery = window.findChild<QAction*>("newQuery");
        QVERIFY(newQuery != nullptr);
        newQuery->trigger();
        auto* next = qobject_cast<choscordb::SqlEditor*>(tabs->currentWidget());
        QVERIFY(next != nullptr);
        QVERIFY(next != editor);
        QCOMPARE(next->lexer()->defaultFont().pointSize(), 23);
    }
};
int main(int argc, char** argv) {
    return runShardedTests<PreferencesWorkspaceTest>(argc, argv);
}
#include "preferences_workspace_test.moc"
