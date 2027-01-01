#include "app/main_window.h"

#include "app/appearance_controller.h"
#include "app/connection_tone.h"
#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/navigator_controller.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/query_workspace_p.h"
#include "app/workspace_recovery.h"
#include "bridge/application_data.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "bridge/saved_sql.h"
#include "bridge/text_filter.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/field/focus_indicator.h"
#include "design_system/icons.h"
#include "design_system/menu/menu.h"
#include "design_system/navigation_profile_row/navigation_profile_row.h"
#include "design_system/save_file_dialog/save_file_dialog.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "models/navigator_model.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/sidebar_section/sidebar_section.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemModel>
#include <QAction>
#include <QClipboard>
#include <QDir>
#include <QDockWidget>
#include <QFileDialog>
#include <QFileInfo>
#include <QFontMetrics>
#include <QFutureWatcher>
#include <QGuiApplication>
#include <QHash>
#include <QHeaderView>
#include <QItemSelectionModel>
#include <QKeyEvent>
#include <QLabel>
#include <QLayout>
#include <QLineEdit>
#include <QMenu>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSet>
#include <QSignalBlocker>
#include <QStackedWidget>
#include <QTabWidget>
#include <QTableView>
#include <QTreeView>
#include <QTreeWidget>
#include <QtConcurrentRun>
#include <memory>
#include <utility>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
RecoveryHint connectionHint(const BridgeEvent& event) {
    return EngineAdapter::failureHint(event, RecoveryHint::CheckConnection);
}

}

MainWindow::PendingBrowse MainWindow::takePendingBrowse(const QString& profileId) {
    const auto pending = pendingBrowseProfiles_.take(profileId);
    if (navigatorController_ && pending.placeholder)
        navigatorController_->removePendingConnection(pending.placeholder);
    if (!reconnectingProfile_.isEmpty() && reconnectingProfile_ == profileId)
        finishReconnect(false);
    return pending;
}
MainWindow::PendingBrowse MainWindow::dropPendingBrowse(const QString& profileId) {
    auto pending = takePendingBrowse(profileId);
    if (pending.passwordSave)
        profileChanges_.remove(*pending.passwordSave);
    return pending;
}
void MainWindow::retirePendingBrowse(const QString& profileId) {
    if (const auto pending = dropPendingBrowse(profileId); pending.connection) {
        retiredBrowseConnections_.insert(*pending.connection);
        workspace_->abandonConnectionAttempt(*pending.connection);
    }
}
QString MainWindow::pendingProfile(quint64 connection) const {
    for (auto it = pendingBrowseProfiles_.cbegin(); it != pendingBrowseProfiles_.cend(); ++it)
        if (it->connection == connection)
            return it.key();
    return {};
}
void MainWindow::promptSaveSql(const QPointer<SqlEditor>& editor, const QString& title,
                               const QString& savedDirectory, bool closes) {
    const bool createDirectory = editor->filePath().isEmpty();
    const auto suggested = createDirectory
                               ? EngineAdapter::suggestedSqlPath(
                                     savedDirectory, editor->property("documentTitle").toString())
                               : editor->filePath();
    auto showDialog = [this, editor, title, suggested, closes] {
        if (!editor)
            return;
        const auto path = design::chooseSaveFile(this, title, suggested, QStringLiteral("sql"),
                                                 design::ReplaceQuestion::InPicker);
        if (path.isEmpty() || !editor)
            return;
        if (closes)
            closeAfterSave(editor);
        editor->saveFile(path);
    };
    if (!createDirectory) {
        showDialog();
        return;
    }
    auto* watcher = new QFutureWatcher<QString>(this);
    connect(watcher, &QFutureWatcher<QString>::finished, this,
            [this, watcher, savedDirectory, showDialog] {
                const auto error = watcher->result();
                watcher->deleteLater();
                if (!error.isEmpty()) {
                    reportFailure(
                        tr("Could not create the saved SQL directory %1").arg(savedDirectory),
                        error, RecoveryHint::CheckFile);
                    return;
                }
                showDialog();
            });
    watcher->setFuture(
        QtConcurrent::run([savedDirectory] { return prepareSavedSqlDirectory(savedDirectory); }));
}
void MainWindow::connectWorkspace(const Ui& ui, const QString& storagePath) {
    const auto newQuery = ui.newQuery;
    const auto open = ui.open;
    const auto save = ui.save;
    const auto saveAs = ui.saveAs;
    const auto newConnection = ui.newConnection;
    const auto addConnection = ui.addConnection;
    const auto savedConnections = ui.savedConnections;
    const auto tree = ui.tree;
    const auto run = ui.run;
    const auto runAll = ui.runAll;
    const auto cancel = ui.cancel;
    const auto cancelButton = ui.cancelButton;
    const auto querySettings = ui.querySettings;
    const auto grid = ui.result.grid;
    connect(completion_, &EditorCompletionController::partialCatalog, this,
            [resultFooter = ui.result.footer, partialShown = false](bool partial) mutable {
                if (resultFooter->state() == design::StatusLine::State::Error)
                    return;
                if (partial && !partialShown)
                    resultFooter->showNotice(
                        tr("Suggestions do not include every name, because this catalog is large."),
                        EngineAdapter::panelNoticeMs());
                partialShown = partial;
            });
    connect(newQuery, &QAction::triggered, this, [this] { addEditor(); });
    connect(addConnection, &QPushButton::clicked, this, [this, addConnection, newConnection] {
        auto* menu = new QMenu(addConnection);
        menu->setObjectName("navigatorAddMenu");
        menu->setAttribute(Qt::WA_DeleteOnClose);
        menu->addAction(newConnection);
        addConnectionChoices(menu);
        menu->addSeparator();
        if (!navigatorController_->addCurrentCreateMenu(menu)) {
            delete menu;
            newConnection->trigger();
            return;
        }
        design::popupContextMenu(*menu,
                                 addConnection->mapToGlobal(addConnection->rect().bottomLeft()));
    });
    connect(editors_, &QTabWidget::tabCloseRequested, this, &MainWindow::requestDocumentClose);
    connect(open, &QAction::triggered, this, [this] {
        if (!allowDocumentChange())
            return;
        const auto path = QFileDialog::getOpenFileName(this, tr("Open SQL file"), {},
                                                       tr("SQL files (*.sql);;All files (*)"));
        if (path.isEmpty())
            return;
        if (auto* editor = addEditor())
            editor->openFile(path);
    });
    const auto savedDirectory = connectSavedSql(ui, storagePath);
    connect(save, &QAction::triggered, this, [this, savedDirectory] {
        if (auto* object = currentObject()) {
            object->saveChanges();
            return;
        }
        auto* editor = qobject_cast<SqlEditor*>(editors_->currentWidget());
        if (!editor)
            return;
        if (!editor->filePath().isEmpty())
            editor->saveFile(editor->filePath());
        else
            promptSaveSql(editor, tr("Save SQL file"), savedDirectory);
    });
    connect(saveAs, &QAction::triggered, this, [this, savedDirectory] {
        auto* editor = qobject_cast<SqlEditor*>(editors_->currentWidget());
        if (!editor)
            return;
        promptSaveSql(editor, tr("Save SQL file as"), savedDirectory);
    });
    saveAndClose_ = [this, savedDirectory](SqlEditor* editor) {
        if (editor->filePath().isEmpty()) {
            promptSaveSql(editor, tr("Save SQL file"), savedDirectory, true);
            return;
        }
        closeAfterSave(editor);
        editor->saveFile(editor->filePath());
    };
    connect(run, &QAction::triggered, this, [this] { showScreen(Screen::Sql); });
    auto widgets = ui.result.workspaceWidgets(
        run, runAll, cancel, newConnection,
        [this] { return qobject_cast<SqlEditor*>(editors_->currentWidget()); }, this);
    widgets.storagePath = storagePath;
    widgets.header = ui.resultHeader;
    widgets.rowLimit = ui.rowLimit;
    widgets.safetyLevel = ui.safetyLevel;
    widgets.connectionTag = ui.connectionTag;
    widgets.statementResults = ui.statementResults;
    widgets.stopOnFirstError = ui.stopOnFirstError;
    widgets.explain = ui.explain;
    widgets.connectionToneLine = ui.connectionToneLine;
    workspace_ = new QueryWorkspace(std::move(widgets), this);
    preferences_->addGrid(workspace_);
    connect(workspace_, &QueryWorkspace::foreignKeyRequested, this, &MainWindow::openReferencedRow);
    const auto widths = resultColumnWidths_;
    struct GridFit {
        bool fitting = false;
        bool fitted = false;
    };
    const auto fit = std::make_shared<GridFit>();
    const auto columnName = [grid](int column) {
        return grid->model()
            ->headerData(column, Qt::Horizontal, ResultTableModel::HeaderNameRole)
            .toString();
    };
    connect(grid->horizontalHeader(), &QHeaderView::sectionResized, grid,
            [this, widths, fit, columnName](int column, int, int size) {
                if (fit->fitting)
                    return;
                const auto name = columnName(column);
                widths->user.removeIf([&name](const auto& entry) { return entry.first == name; });
                widths->user.append({name, static_cast<quint32>(size)});
                if (appearance_)
                    appearance_->scheduleSave();
            });
    connect(grid->model(), &QAbstractItemModel::modelReset, grid, [grid, widths, fit, columnName] {
        if (!grid->model()->columnCount()) {
            fit->fitted = false;
            return;
        }
        if (fit->fitted)
            return;
        fit->fitting = true;
        design::fitColumnsToContents(*grid);
        QHash<QString, quint32> remembered;
        for (const auto& [name, width] : std::as_const(widths->user))
            remembered.insert(name, width);
        for (int column = 0; column < grid->model()->columnCount(); ++column)
            if (const auto width = remembered.constFind(columnName(column));
                width != remembered.cend())
                grid->setColumnWidth(column, static_cast<int>(*width));
        fit->fitting = false;
        fit->fitted = true;
    });
    followExecutionPane(workspace_, ui.result.views);
    auto* toolbar = cancelButton->parentWidget();
    design::moveLostFocus(toolbar, [toolbar, tabs = QPointer<QTabWidget>(editors_)]() -> QWidget* {
        return tabs && toolbar->isVisible() ? tabs->currentWidget() : nullptr;
    });
    auto* objectExplorer = makeObjectExplorer();
    objectExplorer->hide();
    initialObjectExplorer_ = objectExplorer;
    connect(this, &MainWindow::objectContextSelected, this,
            [this, tree](quint64 connection, const QString& object, const QString& label,
                         const QString& kind) {
                openObjectTab(connection, object, label, kind,
                              tree->currentIndex().data(NavigatorModel::PropertiesRole).toList(),
                              EngineAdapter::objectKindTraits(kind).initialPane);
            });
    connect(workspace_, &QueryWorkspace::copyDiscarded, this, [this](const QString& profile) {
        discardedCopies_.insert(profile);
        workspace_->adapter()->deleteProfile(
            profile, trackProfileChange(tr("Could not delete the connection")));
    });
    connect(workspace_, &QueryWorkspace::openQueryRequested, this,
            &MainWindow::openConnectionQuery);
    connect(preferences_, &EditorPreferencesController::queryPreferencesSaveSubmitted, workspace_,
            &QueryWorkspace::trackQueryPreferencesSave);
    connect(preferences_, &EditorPreferencesController::queryPreferencesConfirmed, workspace_,
            &QueryWorkspace::applyQueryPreferences);
    const auto refreshProfiles = [this] {
        profileListToken_ = nextRequestToken();
        workspace_->adapter()->listProfiles(profileListToken_);
    };
    savedConnectionsList_ = savedConnections;
    connect(workspace_->adapter(), &EngineAdapter::profilesReady, this,
            [this, savedConnections](quint64 token, const QList<SavedProfile>& profiles,
                                     const QList<ProfileFolder>& folders) {
                if (token != profileListToken_)
                    return;
                QSet<QString> surviving(dataFiles_.keyBegin(), dataFiles_.keyEnd());
                for (const auto& profile : profiles)
                    surviving.insert(profile.id);
                for (const auto& id : selectedProfileIds_)
                    if (!surviving.contains(id))
                        retirePendingBrowse(id);
                for (auto it = selectedSessionIds_.begin(); it != selectedSessionIds_.end();)
                    if (!surviving.contains(it.key()))
                        it = selectedSessionIds_.erase(it);
                    else
                        ++it;
                selectedProfileIds_.intersect(surviving);
                savedConnections->showConnections(profiles, folders);
                for (const auto& profile : profiles) {
                    if (const auto tone = connectionTone(profile.tone))
                        savedConnections->connectionItem(profile.id)
                            ->setData(0, design::NavigationProfileDelegate::ToneRole, int(*tone));
                    for (const auto& live : workspace_->liveConnections()) {
                        const auto id = live.id;
                        if (workspace_->profileIdForConnection(id) == profile.id &&
                            navigatorController_)
                            navigatorController_->renameConnection(id, profile.name);
                    }
                    if (pendingBrowseProfiles_.contains(profile.id)) {
                        auto& pending = pendingBrowseProfiles_[profile.id];
                        if (pending.name != profile.name && navigatorController_) {
                            navigatorController_->removePendingConnection(pending.placeholder);
                            navigatorController_->setPendingConnection(pending.placeholder,
                                                                       profile.name);
                        }
                        pending.name = profile.name;
                    }
                }
                syncVisibleProfiles();
            });
    connect(workspace_->adapter(), &EngineAdapter::profileSaved, this,
            [this, refreshProfiles](quint64 token, const SavedProfile& profile, const QString&) {
                profileChanges_.remove(token);
                workspace_->refreshProfileTag(profile);
                if (scheduleTabTags_)
                    scheduleTabTags_();
                refreshProfiles();
            });
    connect(workspace_->adapter(), &EngineAdapter::profileDeleted, this,
            [this, refreshProfiles](quint64, const QString& id, const QString& warning) {
                if (!discardedCopies_.remove(id) || !warning.isEmpty())
                    offerDeleteUndo(id, warning);
                selectedProfileIds_.remove(id);
                selectedSessionIds_.remove(id);
                retirePendingBrowse(id);
                syncVisibleProfiles();
                refreshProfiles();
            });
    connect(workspace_->adapter(), &EngineAdapter::profileFoldersChanged, this,
            [this, refreshProfiles](quint64 token) {
                const auto change = profileChanges_.take(token);
                if (change.relists)
                    refreshProfiles();
                if (change.changed)
                    change.changed();
            });
    connectConnectionFolders(savedConnections);
    const auto selectProfile = [this](QTreeWidgetItem* item) {
        const auto profile = ConnectionTree::profile(*item);
        if (!selectedProfileIds_.remove(profile.id)) {
            browseProfile(profile);
            return;
        }
        selectedSessionIds_.remove(profile.id);
        retirePendingBrowse(profile.id);
        syncVisibleProfiles();
    };
    reconnectProfile_ = [this, savedConnections, selectProfile](const QString& id) {
        if (const auto file = EngineAdapter::dataFilePath(id); !file.isEmpty())
            return reopenDataFile(file);
        if (auto* item = savedConnections->connectionItem(id)) {
            savedConnections->setCurrentItem(item, 0, QItemSelectionModel::NoUpdate);
            if (!selectedProfileIds_.contains(id))
                selectProfile(item);
            return selectedProfileIds_.contains(id) || pendingBrowseProfiles_.contains(id);
        }
        reportFailure(tr("Could not find the saved connection"), {},
                      RecoveryHint::RestoreConnection);
        return false;
    };
    activateFocusedSavedProfile_ = [savedConnections] { savedConnections->chooseCurrent(); };
    savedConnections->installEventFilter(this);
    connect(savedConnections->selectionModel(), &QItemSelectionModel::selectionChanged, this,
            [this] { syncVisibleProfiles(); });
    connect(savedConnections, &ConnectionTree::connectionChosen, this, selectProfile);
    savedConnections->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(savedConnections, &QWidget::customContextMenuRequested, this,
            [this, savedConnections, selectProfile](const QPoint& position) {
                auto* item = savedConnections->itemAt(position);
                if (!item || !allowDocumentChange())
                    return;
                savedConnections->setCurrentItem(item, 0, QItemSelectionModel::NoUpdate);
                syncVisibleProfiles();
                if (!ConnectionTree::folderId(*item).isEmpty()) {
                    showConnectionFolderMenu(*savedConnections, *item, position);
                    return;
                }
                const auto profile = ConnectionTree::profile(*item);
                std::optional<quint64> session;
                for (const auto& live : workspace_->liveConnections())
                    if (workspace_->profileIdForConnection(live.id) == profile.id)
                        session = live.id;
                auto* menu = new QMenu(savedConnections);
                menu->setObjectName("savedConnectionMenu");
                menu->setAttribute(Qt::WA_DeleteOnClose);
                auto* connectAction = menu->addAction(tr("Connect"));
                connectAction->setObjectName("connectSavedConnection");
                connectAction->setEnabled(!session && !selectedProfileIds_.contains(profile.id) &&
                                          !pendingBrowseProfiles_.contains(profile.id));
                connect(connectAction, &QAction::triggered, this,
                        [selectProfile, item] { selectProfile(item); });
                auto* disconnectAction = menu->addAction(tr("Disconnect"));
                disconnectAction->setObjectName("disconnectSavedConnection");
                disconnectAction->setEnabled(session.has_value());
                connect(disconnectAction, &QAction::triggered, this, [this, session] {
                    if (session)
                        workspace_->disconnectConnection(*session);
                });
                menu->addSeparator();
                const QList<QPair<QString, QString>> management = {{"edit", tr("Edit…")},
                                                                   {"test", tr("Test connection")},
                                                                   {"duplicate", tr("Duplicate")},
                                                                   {"delete", tr("Delete…")}};
                for (const auto& entry : management) {
                    if (entry.first == QStringLiteral("delete")) {
                        addFolderChoices(menu, profile);
                        menu->addSeparator();
                    }
                    auto* action = menu->addAction(entry.second);
                    action->setObjectName(entry.first + "SavedConnection");
                    connect(action, &QAction::triggered, this,
                            [this, profile, operation = entry.first] {
                                if (operation == QStringLiteral("delete"))
                                    return deleteSavedConnection(profile);
                                workspace_->manageSavedProfile(profile.id, operation);
                            });
                }
                design::popupContextMenu(*menu,
                                         savedConnections->viewport()->mapToGlobal(position));
            });
    connect(workspace_, &QueryWorkspace::connectionNotice, this,
            [this](const QString& notice) { reportNotice(notice); });
    connect(workspace_, &QueryWorkspace::connectionReady, this, [this](quint64 id) {
        const auto profileId = workspace_->profileIdForConnection(id);
        if (profileId.isEmpty())
            return;
        settleConnectFailure(profileId);
        if (reconnectingProfile_ == profileId)
            finishReconnect(true);
        sessionProfileIds_.insert(id, profileId);
        if (retiredBrowseConnections_.contains(id))
            return;
        bool selectedAttempt = false;
        if (pendingBrowseProfiles_.contains(profileId) &&
            (!pendingBrowseProfiles_.value(profileId).connection ||
             pendingBrowseProfiles_.value(profileId).connection == id)) {
            takePendingBrowse(profileId);
            selectedAttempt = true;
        } else if (pendingBrowseProfiles_.contains(profileId)) {
            return;
        }
        if (!selectedProfileIds_.contains(profileId))
            return;
        if (!selectedAttempt && selectedSessionIds_.contains(profileId))
            return;
        selectedSessionIds_.insert(profileId, id);
        browsingConnection_ = id;
        syncVisibleProfiles();
        emit browsingConnectionChanged(id);
    });
    connect(
        workspace_->adapter(), &EngineAdapter::eventReady, this,
        [this](const BridgeEvent& event) {
            const auto kind = fromRust(event.kind);
            const bool failed = kind == "connection_failed";
            if (failed || kind == "disconnected")
                if (const auto profileId = pendingProfile(event.id); !profileId.isEmpty()) {
                    const auto name = pendingBrowseProfiles_.value(profileId).name;
                    dropPendingBrowse(profileId);
                    selectedProfileIds_.remove(profileId);
                    syncVisibleProfiles();
                    const auto* item = savedConnectionsList_->connectionItem(profileId);
                    if (failed && item && EngineAdapter::asksForPassword(event))
                        askForPassword(ConnectionTree::profile(*item),
                                       EngineAdapter::passwordPrompt(
                                           query_workspace_detail::failureText(event)));
                    else if (failed && dataFiles_.contains(profileId))
                        reportFailure(tr("Could not open %1").arg(name),
                                      query_workspace_detail::failureText(event),
                                      EngineAdapter::failureHint(event, RecoveryHint::CheckFile));
                    else if (failed)
                        reportConnectFailure(profileId,
                                             EngineAdapter::failureMessage(
                                                 tr("Could not connect to %1").arg(name),
                                                 query_workspace_detail::failureText(event),
                                                 connectionHint(event)));
                    else
                        reportFailure(tr("The connection closed before it was ready"), {},
                                      RecoveryHint::ReconnectManually);
                }
            if (failed) {
                retiredBrowseConnections_.remove(event.id);
            } else if (kind == "disconnected") {
                const auto profileId = sessionProfileIds_.take(event.id);
                retiredBrowseConnections_.remove(event.id);
                if (!profileId.isEmpty() && selectedSessionIds_.value(profileId) == event.id) {
                    selectedSessionIds_.remove(profileId);
                    selectedProfileIds_.remove(profileId);
                    syncVisibleProfiles();
                }
            }
        },
        Qt::DirectConnection);
    connect(workspace_->adapter(), &EngineAdapter::profileFailed, this,
            [this](quint64 token, const QString& error) {
                if (token == profileListToken_)
                    reportFailure(tr("Could not load the saved connections"), error,
                                  RecoveryHint::Retry);
            });
    connect(workspace_->adapter(), &EngineAdapter::profileConnectFailed, this,
            [this](const QString& error) {
                if (!submittingBrowseProfile_ || submittingBrowseProfileId_.isEmpty()) {
                    reportFailure(tr("Could not connect"), error, RecoveryHint::CheckConnection);
                    return;
                }
                submissionError_ = error;
            });
    connect(findChild<QAction*>("refreshSidebar"), &QAction::triggered, this, refreshProfiles);
    refreshProfiles();
    connect(querySettings, &QAction::triggered, this,
            [this] { preferences_->open(PreferencesPage::Results); });
    preferences_->initialize(workspace_->adapter());
}
}
