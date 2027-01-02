#include "app/main_window.h"
#include "app/assistant_questions.h"

#include "app/appearance_controller.h"
#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/object_data_workspace.h"
#include "app/object_explorer.h"
#include "app/object_kind_icon.h"
#include "app/object_structure_mode.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "bridge/object_title.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/icons.h"
#include "design_system/platform_accessibility.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QApplication>
#include <QCloseEvent>
#include <QFileInfo>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
#include <QPointer>
#include <QPushButton>
#include <QStackedWidget>
#include <QStyleHints>
#include <QTabWidget>
#include <QTimer>
#include <memory>
#include <optional>
#include <utility>

int qInitResources_resources();

namespace choscordb {
namespace {
void keepMenuItemsInTheirMenus(const QMenuBar& bar) {
    QList<QMenu*> menus;
    for (auto* action : bar.actions())
        if (action->menu())
            menus.append(action->menu());
    for (int index = 0; index < menus.size(); ++index)
        for (auto* action : menus[index]->actions()) {
            if (action->menu())
                menus.append(action->menu());
            if (action->menuRole() == QAction::TextHeuristicRole)
                action->setMenuRole(QAction::NoRole);
        }
}
}

MainWindow::MainWindow(QWidget* parent, const QString& storagePath, DiagnosticsService* diagnostics)
    : QMainWindow(parent), pinStore_(storagePath), diagnostics_(diagnostics) {
    ::qInitResources_resources();
    theme_ = new design::ThemeManager(this);
    theme_->setSystemPalette(qApp->palette());
    theme_->setSystemAppearance(qApp->styleHints()->colorScheme() == Qt::ColorScheme::Dark
                                    ? design::ResolvedAppearance::Dark
                                    : design::ResolvedAppearance::Light);
    theme_->installOn(qApp);
    platformAccessibility_ = new design::PlatformAccessibilityMonitor(theme_, this);
    connect(qApp->styleHints(), &QStyleHints::colorSchemeChanged, theme_,
            [this](Qt::ColorScheme scheme) {
                theme_->setSystemAppearance(scheme == Qt::ColorScheme::Dark
                                                ? design::ResolvedAppearance::Dark
                                                : design::ResolvedAppearance::Light);
            });
    preferences_ = new EditorPreferencesController(this);
    completion_ = new EditorCompletionController(objectKindIcon, this);
    setWindowTitle(tr("ChoscorDB"));
#ifdef Q_OS_MACOS
    setWindowFlag(Qt::NoTitleBarBackgroundHint);
    connect(theme_, &design::ThemeManager::themeChanged, this, [this] { updateNativeTitleBar(); });
#endif
    setWindowIcon(design::themedIcon(design::Icon::AppMark, theme_->resolvedTheme().colors.brand,
                                     design::dimension(design::Dimension::Icon)));
    const auto ui = buildUi();
#ifdef Q_OS_MACOS
    keepOneFullScreenItem();
    nameSettingsItem();
#endif
    arrangeMenus(ui);
    connectWorkspace(ui, storagePath);
    connect(savedConnectionsList_, &ConnectionTree::contentsReplaced, this,
            &MainWindow::nameConnectionsOfTabs);
    connectDiagnostics();
    showInternalFaults();
    new AssistantQuestions(this, workspace_->adapter());
    connectLifecycle(ui, storagePath);
    if (recovery_)
        recovery_->start();
    connectNavigator(ui);
    followChosenArea();
    connectDataFiles();
    connectDatabaseJobs();
    initializePins(ui);
    keepMenuItemsInTheirMenus(*menuBar());
    constructing_ = false;
    showScreen(Screen::Start);
    syncTabCommands();
}
void MainWindow::requestUpdateRestart(std::function<void()> install) {
    if (!install || databaseClosePending_)
        return;
    updateInstall_ = std::move(install);
    close();
}
void MainWindow::finishClose(QCloseEvent* event) {
    if (updateInstall_) {
        event->ignore();
        setEnabled(false);
        QTimer::singleShot(0, this, std::move(updateInstall_));
        updateInstall_ = {};
    } else {
        event->accept();
    }
}
bool MainWindow::keepModifiedDocument(SqlEditor& editor) {
    ConfirmationDialog box(QMessageBox::Warning, tr("Save changes?"),
                           tr("The changes in this query are not saved."), QMessageBox::Cancel,
                           this);
    auto* discard =
        box.addActionButton(tr("Discard changes"), ConfirmationDialog::Consequence::Destructive);
    auto* save = box.addActionButton(tr("Save"), ConfirmationDialog::Consequence::Safe);
    const QPointer<SqlEditor> document(&editor);
    box.exec();
    if (!document)
        return true;
    if (box.clickedButton() == save)
        saveAndClose_(document);
    return box.clickedButton() != discard;
}
void MainWindow::closeAfterSave(SqlEditor* editor) {
    connect(
        editor, &SqlEditor::fileSaved, this,
        [this, editor](const QString&, const QString& error) {
            if (!error.isEmpty())
                return;
            QMetaObject::invokeMethod(
                this,
                [this, saved = QPointer<SqlEditor>(editor)] {
                    if (saved)
                        closeDocument(saved);
                },
                Qt::QueuedConnection);
        },
        Qt::SingleShotConnection);
}
void MainWindow::closeDocument(QWidget* document) {
    auto* editor = qobject_cast<SqlEditor*>(document);
    if (editor && editor->isModified() && keepModifiedDocument(*editor))
        return;
    if (!allowDocumentChange())
        return;
    const bool focused = focusWidget() && document->isAncestorOf(focusWidget());
    editors_->removeTab(editors_->indexOf(document));
    document->deleteLater();
    if (!editors_->count())
        showScreen(Screen::Start);
    if (focused)
        (editors_->count() ? editors_->currentWidget() : screens_->currentWidget())->setFocus();
    if (recovery_)
        recovery_->changed();
}
void MainWindow::showPendingChanges(ObjectExplorer* explorer) {
    if (explorer->hasPendingChanges())
        editors_->setCurrentWidget(explorer);
}
void MainWindow::requestDocumentClose(int index) {
    if (!allowDocumentChange())
        return;
    auto* closing = editors_->widget(index);
    if (auto* object = qobject_cast<ObjectExplorer*>(closing)) {
        showPendingChanges(object);
        object->resolvePendingChanges([this, tab = QPointer<QWidget>(closing)](bool resolved) {
            if (resolved && tab)
                closeDocument(tab);
        });
    } else
        closeDocument(closing);
}
bool MainWindow::resolveObjectChanges() {
    struct Outcome {
        std::optional<bool> resolved;
        bool waiting = false;
    };
    for (int i = 0; i < editors_->count(); ++i) {
        auto* object = qobject_cast<ObjectExplorer*>(editors_->widget(i));
        if (!object)
            continue;
        showPendingChanges(object);
        const auto outcome = std::make_shared<Outcome>();
        object->resolvePendingChanges([this, outcome](bool resolved) {
            outcome->resolved = resolved;
            if (!outcome->waiting)
                return;
            if (resolved)
                close();
            else
                updateInstall_ = {};
        });
        if (outcome->resolved == true)
            continue;
        outcome->waiting = !outcome->resolved;
        if (!outcome->waiting)
            updateInstall_ = {};
        return false;
    }
    return true;
}
void MainWindow::closeEvent(QCloseEvent* event) {
    if (!resolveObjectChanges()) {
        event->ignore();
        return;
    }
    if (appearance_ && !appearanceCloseApproved_ && !appearance_->flush()) {
        event->ignore();
        return;
    }
    if (databaseCloseApproved_) {
        finishClose(event);
        return;
    }
    if (databaseClosePending_) {
        event->ignore();
        return;
    }
    if (recovery_ && !recoveryCloseApproved_) {
        event->ignore();
        recovery_->requestClose();
        return;
    }
    if (!recovery_) {
        for (int i = 0; i < editors_->count(); ++i) {
            auto* editor = qobject_cast<SqlEditor*>(editors_->widget(i));
            if (editor && editor->isModified()) {
                if (!ConfirmationDialog::confirm(this, tr("Discard changes?"),
                                                 tr("The changes in the workspace are not saved."),
                                                 tr("Discard changes"),
                                                 ConfirmationDialog::Consequence::Destructive)) {
                    updateInstall_ = {};
                    appearanceCloseApproved_ = false;
                    event->ignore();
                    return;
                }
                break;
            }
        }
    }
    if (workspace_ && !workspace_->confirmShutdown()) {
        updateInstall_ = {};
        appearanceCloseApproved_ = false;
        recoveryCloseApproved_ = false;
        if (recovery_)
            recovery_->cancelClose();
        event->ignore();
        return;
    }
    if (workspace_) {
        databaseClosePending_ = true;
        if (appearance_)
            appearance_->stopAutomaticSaves();
        setEnabled(false);
        event->ignore();
        workspace_->beginShutdown();
        return;
    }
    finishClose(event);
}
void MainWindow::finishReconnect(bool connected) {
    reconnectingProfile_.clear();
    auto* explorer = std::exchange(reconnectingExplorer_, nullptr).data();
    if (!explorer)
        return;
    explorer->showNotice(connected ? tr("Connected. Select the object tab to load fresh metadata.")
                                   : QString());
    const auto context =
        EngineAdapter::parseObjectTabContext(explorer->property("objectProfileId").toString());
    if (const auto live = workspace_->liveConnectionForProfile(context.profileId);
        connected && live && explorer->needsConnection())
        switchDatabaseOfTab(*explorer, live->id);
}
bool MainWindow::allowDocumentChange() {
    const auto reason = tr("Database work is running in this workspace. Wait until it ends, or "
                           "stop it first.");
    if (!workspace_ || workspace_->navigationAllowed()) {
        clearNotice(reason);
        return true;
    }
    reportNotice(reason);
    return false;
}
bool MainWindow::showScreen(Screen screen) {
    if (screen == Screen::History) {
        findChild<QAction*>("showHistory")->trigger();
        return true;
    }
    if (!screens_)
        return false;
    if (screen == Screen::Object) {
        if (lastObjectTab_ && editors_->indexOf(lastObjectTab_) >= 0) {
            if (!allowDocumentChange())
                return false;
            editors_->setCurrentWidget(lastObjectTab_);
            screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
            return true;
        }
        for (int i = 0; i < editors_->count(); ++i) {
            if (qobject_cast<ObjectExplorer*>(editors_->widget(i))) {
                if (!allowDocumentChange())
                    return false;
                editors_->setCurrentIndex(i);
                screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
                return true;
            }
        }
        if (!allowDocumentChange())
            return false;
        screens_->setCurrentIndex(static_cast<int>(Screen::Object));
        return true;
    }
    if (screen == Screen::Sql && editors_->count() &&
        !qobject_cast<SqlEditor*>(editors_->currentWidget())) {
        if (lastSqlDocument_ && editors_->indexOf(lastSqlDocument_) >= 0) {
            if (!allowDocumentChange())
                return false;
            editors_->setCurrentWidget(lastSqlDocument_);
            screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
            lastSqlDocument_->setFocus();
            return true;
        }
        bool foundSql = false;
        for (int i = 0; i < editors_->count(); ++i) {
            if (qobject_cast<SqlEditor*>(editors_->widget(i))) {
                foundSql = true;
                if (!allowDocumentChange())
                    return false;
                editors_->setCurrentIndex(i);
                break;
            }
        }
        if (!foundSql) {
            addEditor();
            return true;
        }
    }
    if (screens_->currentIndex() != static_cast<int>(screen) && !allowDocumentChange())
        return false;
    if (screen == Screen::Sql && !editors_->count()) {
        addEditor();
        return true;
    }
    enterScreen(screen);
    return true;
}
void MainWindow::enterScreen(Screen screen) {
    screens_->setCurrentIndex(static_cast<int>(screen));
    if (screen == Screen::Sql && editors_->currentWidget())
        editors_->currentWidget()->setFocus();
}
void MainWindow::markPendingChanges(ObjectExplorer* explorer, QueryWorkspace* results,
                                    ObjectStructureMode* structure) {
    const auto mark = [this, explorer, results, structure] {
        const int index = editors_->indexOf(explorer);
        if (index < 0)
            return;
        const QString dot = QStringLiteral(" •");
        auto title = editors_->tabText(index);
        if (title.endsWith(dot))
            title.chop(dot.size());
        const bool pending = results->hasPendingEdits() || structure->hasPendingChanges();
        editors_->setTabText(index, pending ? title + dot : title);
    };
    connect(results, &QueryWorkspace::pendingEditsChanged, explorer, mark);
    connect(structure, &ObjectStructureMode::pendingChangesChanged, explorer, mark);
}
ObjectExplorer* MainWindow::makeObjectExplorer() {
    auto* explorer = new ObjectExplorer(workspace_->adapter(), this);
    explorer->setConnectionNameResolver([this, explorer] {
        return savedConnectionName(
            EngineAdapter::parseObjectTabContext(explorer->property("objectProfileId").toString())
                .profileId);
    });
    auto* objectData = new ObjectDataWorkspace(workspace_, explorer);
    preferences_->addGrid(objectData->results());
    explorer->installDataWidget(objectData);
    connect(explorer, &ObjectExplorer::dataRequested, objectData, &ObjectDataWorkspace::openObject);
    connect(objectData, &ObjectDataWorkspace::foreignKeyRequested, this,
            &MainWindow::openReferencedRow);
    auto* structure = explorer->structureMode();
    structure->setDriverResolver(
        [this](quint64 connection) { return workspace_->driverForConnection(connection); });
    const auto syncStructureShortcuts = [structure, grid = objectData->results()] {
        structure->setShortcuts(grid->gridShortcutKeys(QueryWorkspace::GridCommand::ApplyEdits),
                                grid->gridShortcutKeys(QueryWorkspace::GridCommand::DiscardEdits));
    };
    syncStructureShortcuts();
    connect(objectData->results(), &QueryWorkspace::gridShortcutsChanged, structure,
            syncStructureShortcuts);
    connect(explorer, &ObjectExplorer::structureChanged, this,
            &MainWindow::refreshNavigatorAfterChange);
    connect(explorer, &ObjectExplorer::relatedTableActivated, this,
            [this](quint64 connection, const QString& objectId, const QString& label) {
                openObjectTab(connection, objectId, label, QStringLiteral("table"), {});
            });
    connect(explorer, &ObjectExplorer::objectChanged, objectData, [explorer, objectData] {
        objectData->invalidate(explorer->objectId(), explorer->needsConnection());
    });
    connect(explorer, &ObjectExplorer::paneChanged, this, [this](int) {
        if (recovery_)
            recovery_->changed();
    });
    connect(objectData, &ObjectDataWorkspace::busyChanged, explorer,
            &ObjectExplorer::setOperationBusy);
    markPendingChanges(explorer, objectData->results(), structure);
    connect(explorer, &ObjectExplorer::triggerScriptRequested, this,
            [this, explorer](quint64 connection, TriggerScriptRequest request) {
                request.driver = workspace_->driverForConnection(connection);
                const auto plan = EngineAdapter::triggerScript(request);
                if (!plan.error.isEmpty())
                    explorer->showError(plan.error);
                else if (openGeneratedSql_)
                    openGeneratedSql_(connection, plan.sql);
            });
    connect(explorer, &ObjectExplorer::reconnectRequested, this,
            [this, explorer] { reconnectObjectTab(explorer); });
    return explorer;
}
void MainWindow::rebindObjectTab(ObjectExplorer& explorer, quint64 target) {
    const auto reboundContext = objectContext(target);
    for (int i = 0; i < editors_->count(); ++i) {
        auto* existing = qobject_cast<ObjectExplorer*>(editors_->widget(i));
        if (!existing || existing == &explorer ||
            existing->property("objectProfileId").toString() != reboundContext ||
            existing->property("objectType") != explorer.property("objectType") ||
            existing->property("objectId") != explorer.property("objectId"))
            continue;
        if (!allowDocumentChange())
            return;
        editors_->setCurrentWidget(existing);
        existing->selectPane(explorer.paneIndex());
        editors_->removeTab(editors_->indexOf(&explorer));
        explorer.deleteLater();
        if (recovery_)
            recovery_->changed();

        return;
    }
    explorer.setProperty("objectProfileId", reboundContext);
    explorer.setProperty("objectConnection", QVariant::fromValue<qulonglong>(target));
    explorer.openObject(target, explorer.property("objectId").toString(),
                        explorer.property("objectLabel").toString(),
                        explorer.property("objectType").toString());
    if (recovery_)
        recovery_->changed();
}
void MainWindow::reconnectObjectTab(ObjectExplorer* explorer) {
    const auto context =
        EngineAdapter::parseObjectTabContext(explorer->property("objectProfileId").toString());
    const auto profileId = context.profileId;
    const auto own = explorer->property("objectConnection").toULongLong();
    std::optional<quint64> target = browsingConnection_;
    if (context.session && workspace_->connectionAvailable(own)) {
        target = own;
    } else if (!context.session) {
        const auto live = workspace_->liveConnectionForProfile(profileId);
        target = live ? std::optional<quint64>(live->id) : std::nullopt;
    }
    if (target && switchDatabaseOfTab(*explorer, *target))
        return;
    if (target) {
        rebindObjectTab(*explorer, *target);
        return;
    }
    if (!context.session && !profileId.isEmpty() && reconnectProfile_) {
        if (reconnectProfile_(profileId)) {
            if (reconnectingExplorer_ && reconnectingExplorer_ != explorer)
                finishReconnect(false);
            reconnectingProfile_ = profileId;
            reconnectingExplorer_ = explorer;
            if (selectedSessionIds_.contains(profileId))
                finishReconnect(true);
            else
                explorer->showNotice(tr("Reconnecting the saved connection…"), true);
        }
    } else {
        reportNotice(tr("Select a live connection in the sidebar, then choose Reconnect again."));
    }
}
int MainWindow::objectTabIndex(const QString& context, const QString& objectId,
                               const QString& kind) const {
    for (int i = 0; i < editors_->count(); ++i) {
        const auto* explorer = qobject_cast<ObjectExplorer*>(editors_->widget(i));
        if (explorer && explorer->property("objectId").toString() == objectId &&
            explorer->property("objectType").toString() == kind &&
            explorer->property("objectProfileId").toString() == context)
            return i;
    }
    return -1;
}
bool MainWindow::objectStillOpening(quint64 connection, const QString& objectId,
                                    const QString& kind, int pane) const {
    if (workspace_->navigationAllowed() ||
        screens_->currentIndex() != static_cast<int>(Screen::Sql))
        return false;
    const auto* current = qobject_cast<ObjectExplorer*>(editors_->currentWidget());
    const auto context = objectContext(connection);
    return current && editors_->currentIndex() == objectTabIndex(context, objectId, kind) &&
           (pane < 0 || pane == current->paneIndex());
}
ObjectExplorer* MainWindow::openObjectTab(quint64 connection, const QString& objectId,
                                          const QString& label, const QString& kind,
                                          const QVariantList& properties, int pane) {
    if (!allowDocumentChange() || objectId.isEmpty())
        return nullptr;
    const auto context = objectContext(connection);
    if (const int open = objectTabIndex(context, objectId, kind); open >= 0) {
        auto* explorer = qobject_cast<ObjectExplorer*>(editors_->widget(open));
        editors_->setCurrentIndex(open);
        screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
        explorer->setProperty("objectConnection", QVariant::fromValue<qulonglong>(connection));
        explorer->setProperty("objectLabel", label);
        explorer->openObject(connection, objectId, label, kind, properties);
        if (pane >= 0)
            explorer->selectPane(pane);
        if (recovery_)
            recovery_->changed();
        recordQuickObjectVisit(connection, objectId);
        return explorer;
    }
    auto* explorer = initialObjectExplorer_;
    initialObjectExplorer_ = nullptr;
    if (!explorer)
        explorer = makeObjectExplorer();
    explorer->setProperty("objectProfileId", context);
    explorer->setProperty("objectConnection", QVariant::fromValue<qulonglong>(connection));
    explorer->setProperty("objectId", objectId);
    explorer->setProperty("objectType", kind);
    explorer->setProperty("objectLabel", label);
    explorer->openObject(connection, objectId, label, kind, properties);
    const auto icon =
        design::themedIcon(objectKindIcon(kind), theme_->resolvedTheme().colors.textSubtle,
                           design::dimension(design::Dimension::Icon));
    const int index = editors_->addTab(explorer, icon, objectTabTitle(objectId, label));
    editors_->setCurrentIndex(index);
    screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
    if (pane >= 0)
        explorer->selectPane(pane);
    if (recovery_)
        recovery_->changed();
    recordQuickObjectVisit(connection, objectId);
    return explorer;
}
void MainWindow::openReferencedRow(quint64 connection, const QString& objectId,
                                   const QString& label, const QString& filter) {
    if (!allowDocumentChange() || objectId.isEmpty() || filter.isEmpty())
        return;
    auto* explorer = makeObjectExplorer();
    explorer->setProperty("objectProfileId", objectContext(connection));
    explorer->setProperty("objectConnection", QVariant::fromValue<qulonglong>(connection));
    explorer->setProperty("objectId", objectId);
    explorer->setProperty("objectType", QStringLiteral("table"));
    explorer->setProperty("objectLabel", label);
    auto* objectData = explorer->findChild<ObjectDataWorkspace*>();
    objectData->setInitialFilter(filter);
    explorer->openObject(connection, objectId, label, QStringLiteral("table"));
    const auto icon = design::themedIcon(objectKindIcon(QStringLiteral("table")),
                                         theme_->resolvedTheme().colors.textSubtle,
                                         design::dimension(design::Dimension::Icon));
    editors_->setCurrentIndex(editors_->addTab(explorer, icon, objectTabTitle(objectId, label)));
    screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
    explorer->selectPane(5);
    if (recovery_)
        recovery_->changed();
    recordQuickObjectVisit(connection, objectId);
}
void MainWindow::openConnectionQuery(quint64 connection) {
    const auto label = workspace_->liveConnectionLabel(connection);
    if (!label || !allowDocumentChange())
        return;
    auto* editor = addEditor();
    if (!editor)
        return;
    const auto profileId = workspace_->profileIdForConnection(connection);
    editor->setConnectionTarget(connection, *label);
    editor->setProfileId(profileId);
    workspace_->documentChanged();
    if (!profileId.isEmpty())
        showSession(profileId, connection);
    editor->setFocus(Qt::OtherFocusReason);
}
void MainWindow::editorTargetChanged(SqlEditor& editor) {
    if (workspace_)
        editor.setDriver(workspace_->driverForConnection(editor.connectionTarget().value_or(0)));
    if (workspace_ && editors_->currentWidget() == &editor)
        workspace_->documentChanged();
    if (scheduleTabTags_)
        scheduleTabTags_();
}
int MainWindow::nextDocumentNumber() const {
    QStringList titles;
    for (int index = 0; index < editors_->count(); ++index)
        titles.append(editors_->widget(index)->property("documentTitle").toString());
    return EngineAdapter::nextDocumentNumber(titles, documentNumber_);
}
QString MainWindow::newDocumentTitle() {
    documentNumber_ = nextDocumentNumber();
    return tr("Untitled query %1").arg(documentNumber_);
}
void MainWindow::inheritTarget(SqlEditor* editor) {
    const auto chosen = chosenInSidebar();
    const auto chosenLabel = chosen ? workspace_->liveConnectionLabel(*chosen) : std::nullopt;
    if (chosen && chosenLabel) {
        editor->setConnectionTarget(chosen, *chosenLabel);
        editor->setProfileId(workspace_->profileIdForConnection(*chosen));
    } else if (const auto* previous = qobject_cast<SqlEditor*>(editors_->currentWidget())) {
        editor->setConnectionTarget(previous->connectionTarget(), previous->targetLabel());
        editor->setProfileId(previous->property("profileId").toString());
    } else if (const auto* object = qobject_cast<ObjectExplorer*>(editors_->currentWidget())) {
        const auto id = object->property("objectConnection").toULongLong();
        if (const auto label = workspace_->liveConnectionLabel(id)) {
            editor->setConnectionTarget(id, *label);
            editor->setProfileId(workspace_->profileIdForConnection(id));
        }
    } else {
        auto target = browsingConnection_.value_or(0);
        if (!browsingConnection_ && workspace_->liveConnections().size() == 1)
            target = workspace_->liveConnections().constFirst().id;
        if (const auto label = workspace_->liveConnectionLabel(target)) {
            editor->setConnectionTarget(target, *label);
            editor->setProfileId(workspace_->profileIdForConnection(target));
        }
    }
}
SqlEditor* MainWindow::addEditor() {
    if (!allowDocumentChange())
        return nullptr;
    auto* editor = new SqlEditor;
    editor->setContextActions(editorContextActions_);
    preferences_->addEditor(editor);
    connect(editor, &SqlEditor::connectionTargetChanged, this,
            [this, editor] { editorTargetChanged(*editor); });
    connect(editor, &SqlEditor::textChanged, this, &MainWindow::refreshQuickSearchIfOpen);
    const auto title = newDocumentTitle();
    editor->setProperty("documentTitle", title);
    if (workspace_)
        inheritTarget(editor);
    const int index = editors_->addTab(
        editor,
        design::themedIcon(design::Icon::Code, theme_->resolvedTheme().colors.textSubtle,
                           design::dimension(design::Dimension::Icon)),
        title);
    editors_->setCurrentIndex(index);
    if (!constructing_ && screens_ &&
        (screens_->currentIndex() == static_cast<int>(Screen::Sql) || allowDocumentChange()))
        enterScreen(Screen::Sql);
    connect(editor, &SqlEditor::modificationChanged, this, [this, editor](bool modified) {
        auto title = editor->filePath().isEmpty() ? editor->property("documentTitle").toString()
                                                  : QFileInfo(editor->filePath()).fileName();
        if (title.isEmpty())
            title = tr("Untitled query");
        editors_->setTabText(editors_->indexOf(editor), title + (modified ? " •" : ""));
    });
    connect(editor, &SqlEditor::fileOpened, this,
            [this, editor](const QString& path, const QString& error) {
                if (!error.isEmpty()) {
                    if (editor->property("savedSqlOpen").toBool())
                        return;
                    reportFailure(tr("Could not open the file"), error, RecoveryHint::CheckFile);
                } else
                    editors_->setTabText(editors_->indexOf(editor), QFileInfo(path).fileName());
            });
    connect(editor, &SqlEditor::fileSaved, this,
            [this, editor](const QString& path, const QString& error) {
                if (!error.isEmpty()) {
                    reportFailure(tr("Could not save the file"), error, RecoveryHint::CheckFile);
                } else {
                    editors_->setTabText(editors_->indexOf(editor),
                                         QFileInfo(path).fileName() +
                                             (editor->isModified() ? " •" : ""));
                    if (refreshSavedFiles_)
                        refreshSavedFiles_();
                }
            });
    if (recovery_) {
        recovery_->watchEditor(editor);
        recovery_->changed();
    }
    return editor;
}
}
