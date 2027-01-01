#include "app/main_window.h"

#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/main_window_widgets.h"
#include "app/navigator_controller.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "models/navigator_model.h"
#include "widgets/data_search_dialog/data_search_dialog.h"
#include "widgets/editor_completion/editor_completion.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/sidebar_section/sidebar_section.h"
#include "widgets/sql_editor/sql_editor.h"
#include "widgets/structure_editor_dialog/structure_editor_dialog.h"
#include "widgets/table_export_dialog/table_export_dialog.h"
#include "widgets/table_import_dialog/table_import_dialog.h"
#include <QAbstractItemModel>
#include <QAction>
#include <QApplication>
#include <QDockWidget>
#include <QItemSelectionModel>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QSignalBlocker>
#include <QStyle>
#include <QTabWidget>
#include <QTimer>
#include <QTreeView>
#include <algorithm>
#include <functional>
#include <memory>
#include <utility>
#include <vector>

namespace choscordb {
namespace {
CompletionService completionCatalog(QList<CompletionCandidate> items, CompletionSnapshot snapshot,
                                    const QueryWorkspace& workspace, quint64 connection) {
    const auto offset = static_cast<quint64>(items.size());
    items.reserve(items.size() + static_cast<qsizetype>(snapshot.objects.size()));
    for (auto& object : snapshot.objects)
        items.append(
            {std::move(object.name), std::move(object.qualifiedName), std::move(object.kind)});
    for (auto& relation : snapshot.structure.relations)
        relation.item += offset;
    snapshot.structure.driver = workspace.driverForConnection(connection);
    snapshot.structure.sqlMode = workspace.sqlModeForConnection(connection);
    return CompletionService(items, snapshot.partial, snapshot.structure);
}
}

void MainWindow::openTableImport(quint64 connection, TableImportRequest request,
                                 const QString& targetName, const QString& refreshObjectId) {
    request.driver = workspace_->driverForConnection(connection);
    auto* dialog = new TableImportDialog(workspace_->adapter(), connection, request,
                                         EngineAdapter::objectDisplayName(targetName), this);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    connect(dialog, &TableImportDialog::imported, this,
            [this, targetName](quint64 imported) { reloadObjectTabs(imported, targetName); });
    if (!refreshObjectId.isEmpty())
        connect(dialog, &TableImportDialog::imported, this,
                [this, refreshObjectId](quint64 imported) {
                    refreshNavigatorAfterChange(imported, refreshObjectId);
                });
    dialog->open();
}

void MainWindow::followChosenArea() {
    connect(workspace_, &QueryWorkspace::documentTargetChanged, this, [this] { showStart_(); });
    connect(workspace_, &QueryWorkspace::connectionReady, this, [this] { showStart_(); });
    connect(this, &MainWindow::browsingConnectionChanged, this,
            [this] { chosenArea_ = savedConnectionsList_; });
    connect(editors_, &QTabWidget::currentChanged, this, [this] { chosenArea_ = editors_; });
    connect(qApp, &QApplication::focusChanged, this, [this](QWidget*, QWidget* now) {
        if (now && editors_->isAncestorOf(now))
            chosenArea_ = editors_;
    });
}
void MainWindow::connectNavigator(const Ui& ui) {
    const auto newConnection = ui.newConnection;
    const auto refreshNavigator = ui.refreshNavigator;
    const auto filter = ui.filter;
    const auto tree = ui.tree;
    const auto objectsEmpty = ui.objectsEmpty;
    const auto objectSection = ui.objectSection;
    auto* navigatorController = new NavigatorController(workspace_->adapter(), tree, filter);
    navigatorController_ = navigatorController;
    auto* connectionsScroll = findChild<QScrollArea*>("connectionsScroll");
    const auto updateTreeHeight = [tree] {
        const auto* model = tree->model();
        if (!model)
            return;
        int rows = 0;
        std::vector<QModelIndex> pending{QModelIndex()};
        while (!pending.empty()) {
            const auto parent = pending.back();
            pending.pop_back();
            const int count = model->rowCount(parent);
            rows += count;
            for (int row = 0; row < count; ++row) {
                const auto index = model->index(row, 0, parent);
                if (tree->isExpanded(index))
                    pending.push_back(index);
            }
        }
        const int rowHeight = rows == 0
                                  ? 0
                                  : std::max(design::dimension(design::Dimension::Row),
                                             tree->sizeHintForIndex(model->index(0, 0)).height());
        tree->setFixedHeight(std::max(design::spacing(design::Spacing::Two),
                                      rows * rowHeight + 2 * tree->frameWidth()));
    };
    auto* treeHeightTimer = new QTimer(tree);
    treeHeightTimer->setSingleShot(true);
    treeHeightTimer->setInterval(0);
    connect(treeHeightTimer, &QTimer::timeout, tree, updateTreeHeight);
    const auto scheduleTreeHeight = [treeHeightTimer] {
        if (!treeHeightTimer->isActive())
            treeHeightTimer->start();
    };
    const auto revealCurrent = [tree, connectionsScroll, treeHeightTimer, updateTreeHeight] {
        const auto current = tree->currentIndex();
        if (!connectionsScroll || !current.isValid())
            return;
        if (treeHeightTimer->isActive()) {
            treeHeightTimer->stop();
            updateTreeHeight();
        }
        const auto row = tree->visualRect(current);
        const auto point = tree->viewport()->mapTo(connectionsScroll->widget(), row.center());
        connectionsScroll->ensureVisible(point.x(), point.y(), 0, row.height());
    };
    new main_window_detail::SidebarWidthObserver(tree->viewport(), scheduleTreeHeight);
    const auto scheduleRevealCurrent = [tree, revealCurrent] {
        QTimer::singleShot(0, tree, revealCurrent);
    };
    auto* treeModel = tree->model();
    connect(treeModel, &QAbstractItemModel::rowsInserted, tree, scheduleTreeHeight);
    connect(treeModel, &QAbstractItemModel::rowsRemoved, tree, scheduleTreeHeight);
    connect(treeModel, &QAbstractItemModel::modelReset, tree, scheduleTreeHeight);
    connect(treeModel, &QAbstractItemModel::layoutChanged, tree, scheduleTreeHeight);
    connect(treeModel, &QAbstractItemModel::dataChanged, tree, scheduleTreeHeight);
    const auto updateTreeHeightNow = [treeHeightTimer, updateTreeHeight] {
        treeHeightTimer->stop();
        updateTreeHeight();
    };
    connect(tree, &QTreeView::expanded, tree, updateTreeHeightNow);
    connect(tree, &QTreeView::collapsed, tree, updateTreeHeightNow);
    connect(navigatorController, &NavigatorController::selectedConnectionsChanged, tree,
            scheduleTreeHeight);
    connect(filter, &QLineEdit::textChanged, tree, scheduleTreeHeight);
    connect(tree->selectionModel(), &QItemSelectionModel::currentChanged, tree,
            scheduleRevealCurrent);
    scheduleTreeHeight();
    navigatorController->setDriverResolver(
        [this](quint64 connection) { return workspace_->driverForConnection(connection); });
    constexpr quint64 visibilityLoadToken = quint64(1) << 58;
    auto pendingVisibilityLoad = std::make_shared<bool>(true);
    connect(preferences_, &EditorPreferencesController::systemSchemaVisibilitySaved, this,
            [navigatorController, pendingVisibilityLoad](bool visible) {
                *pendingVisibilityLoad = false;
                navigatorController->setShowSystemSchemas(visible);
            });
    connect(workspace_->adapter(), &EngineAdapter::queryPreferencesReady, this,
            [navigatorController, pendingVisibilityLoad](quint64 token,
                                                         const QueryPreferences& preferences) {
                if (token != visibilityLoadToken || !*pendingVisibilityLoad)
                    return;
                *pendingVisibilityLoad = false;
                navigatorController->setShowSystemSchemas(preferences.showSystemSchemas);
            });
    workspace_->adapter()->getQueryPreferences(visibilityLoadToken);
    connect(navigatorController, &NavigatorController::objectActionRequested, this,
            &MainWindow::requestObjectAction);
    connect(navigatorController, &NavigatorController::objectScriptRequested, this,
            &MainWindow::copyObjectScript);
    connect(navigatorController, &NavigatorController::tableExportRequested, this,
            [this](quint64 connection, const QList<TableExportObject>& objects) {
                TableExportRequest request;
                request.driver = workspace_->driverForConnection(connection);
                request.objects = objects;
                auto* dialog =
                    new TableExportDialog(workspace_->adapter(), connection, request, this);
                dialog->setAttribute(Qt::WA_DeleteOnClose);
                dialog->open();
            });
    connect(navigatorController, &NavigatorController::tableImportRequested, this,
            &MainWindow::openTableImport);
    connect(navigatorController, &NavigatorController::tableDesignRequested, this,
            [this](quint64 connection, StructureTable table, const QString& targetName,
                   const QString& refreshObjectId) {
                table.driver = workspace_->driverForConnection(connection);
                auto* dialog = new StructureEditorDialog(workspace_->adapter(), connection, table,
                                                         targetName, this);
                dialog->setAttribute(Qt::WA_DeleteOnClose);
                connect(dialog, &StructureEditorDialog::applied, this,
                        [this, refreshObjectId](quint64 changed) {
                            refreshNavigatorAfterChange(changed, refreshObjectId);
                        });
                dialog->open();
            });
    connect(navigatorController, &NavigatorController::structureEditRequested, this,
            [this](quint64 connection, const QString& objectId, const QString& label,
                   const QString& kind, const QVariantList& properties) {
                if (auto* explorer = openObjectTab(connection, objectId, label, kind, properties,
                                                   int(ObjectInspectionPane::Columns)))
                    explorer->beginStructureEdit();
            });
    connect(workspace_->adapter(), &EngineAdapter::eventReady, this,
            &MainWindow::handleObjectActionEvent, Qt::DirectConnection);
    connect(navigatorController->model(), &NavigatorModel::childrenRequested, this,
            [this](quint64 connection, const QString& parent, quint64 token) {
                if (pendingObjectRefresh_ && pendingObjectRefresh_->connection == connection &&
                    pendingObjectRefresh_->parentObjectId == parent)
                    pendingObjectRefresh_->token = token;
            });
    connect(
        workspace_->adapter(), &EngineAdapter::metadataSubmissionFailed, this,
        [this](quint64 connection, const QString& parent, quint64 token, const QString& error) {
            if (!pendingObjectRefresh_ || pendingObjectRefresh_->connection != connection ||
                pendingObjectRefresh_->parentObjectId != parent ||
                (pendingObjectRefresh_->token != 0 && pendingObjectRefresh_->token != token))
                return;
            pendingObjectRefresh_.reset();
            syncObjectSectionBusy();
            reportError(
                tr("Object changed, but the navigator did not refresh. %1")
                    .arg(EngineAdapter::rowStatus(RowStatusCause::ChildrenFailed, error).message));
        });
    const auto updateObjectsEmpty = [this, tree, filter, objectsEmpty] {
        filter->setEnabled(!filter->text().isEmpty() || tree->model()->rowCount() > 0 ||
                           !selectedProfileIds_.isEmpty());
        presentPanel(objectsEmpty, PanelKind::Objects,
                     {.loaded = true,
                      .hasRows = tree->model()->rowCount() > 0,
                      .filtered = !filter->text().isEmpty(),
                      .disconnected = selectedProfileIds_.isEmpty()});
    };
    connect(tree->model(), &QAbstractItemModel::rowsInserted, objectsEmpty, updateObjectsEmpty);
    connect(tree->model(), &QAbstractItemModel::rowsRemoved, objectsEmpty, updateObjectsEmpty);
    connect(tree->model(), &QAbstractItemModel::modelReset, objectsEmpty, updateObjectsEmpty);
    connect(tree->model(), &QAbstractItemModel::layoutChanged, objectsEmpty, updateObjectsEmpty);
    connect(filter, &QLineEdit::textChanged, objectsEmpty, updateObjectsEmpty);
    connect(navigatorController, &NavigatorController::searchBusyChanged, objectsEmpty,
            updateObjectsEmpty);
    updateObjectsEmpty();
    connect(navigatorController, &NavigatorController::ddlRequested, this,
            [this](quint64 connection, const QString& objectId, const QString& label,
                   const QString& kind, const QVariantList& properties) {
                openObjectTab(connection, objectId, label, kind, properties, 3);
            });
    connect(navigatorController, &NavigatorController::diagramRequested, this,
            [this](quint64 connection, const QString& objectId, const QString& label,
                   const QString& kind, const QVariantList& properties) {
                openObjectTab(connection, objectId, label, kind, properties, 4);
            });
    objectSection_ = objectSection;
    connect(navigatorController, &NavigatorController::searchBusyChanged, this, [this](bool busy) {
        objectSearchBusy_ = busy;
        syncObjectSectionBusy();
    });
    connect(navigatorController, &NavigatorController::searchNoticeChanged, this,
            [this, shown = std::make_shared<QString>()](const QString& notice) {
                clearNotice(std::exchange(*shown, notice));
                if (!notice.isEmpty())
                    reportNotice(notice);
            });
    auto* refreshNavigatorAction = new QAction(tr("Refresh"), tree);
    refreshNavigatorAction->setObjectName("navigatorRefreshAction");
    refreshNavigatorAction->setEnabled(false);
    connect(findChild<QAction*>("refreshSidebar"), &QAction::triggered, refreshNavigatorAction,
            &QAction::trigger);
    auto* disconnectNavigatorAction = new QAction(tr("Disconnect"), tree);
    disconnectNavigatorAction->setObjectName("navigatorDisconnectAction");
    disconnectNavigatorAction->setEnabled(false);
    tree->addAction(newConnection);
    tree->addAction(refreshNavigatorAction);
    tree->addAction(disconnectNavigatorAction);
    connect(refreshNavigatorAction, &QAction::triggered, navigatorController,
            &NavigatorController::refreshCurrent);
    connect(disconnectNavigatorAction, &QAction::triggered, navigatorController,
            &NavigatorController::disconnectCurrent);
    connect(refreshNavigator, &QPushButton::clicked, refreshNavigatorAction, &QAction::trigger);
    const auto openNavigatorRow = [this](const QModelIndex& index) {
        activateNavigatorObject(index);
    };
    connect(tree, &QTreeView::clicked, this, openNavigatorRow);
    connect(tree, &QTreeView::activated, this, openNavigatorRow);
    new main_window_detail::ReturnActivatesRow(tree);
    connect(tree->selectionModel(), &QItemSelectionModel::currentChanged, this,
            [tree, refreshNavigator, refreshNavigatorAction,
             disconnectNavigatorAction](const QModelIndex&) {
                const auto current = tree->currentIndex();
                const bool canRefresh = current.isValid();
                const bool canDisconnect = EngineAdapter::objectKindTraits(
                                               current.data(NavigatorModel::KindRole).toString())
                                               .connection;
                refreshNavigator->setEnabled(canRefresh);
                refreshNavigatorAction->setEnabled(canRefresh);
                disconnectNavigatorAction->setEnabled(canDisconnect);
                tree->setAccessibleDescription(
                    current.isValid()
                        ? QObject::tr("Context actions are available in the navigator header.")
                        : QString{});
            });
    connect(navigatorController, &NavigatorController::disconnectRequested, workspace_,
            &QueryWorkspace::disconnectConnection);
    connect(navigatorController, &NavigatorController::generationFailed, this,
            [this](const QString& error) {
                reportFailure(tr("Could not generate the SQL"), error,
                              RecoveryHint::RefreshNavigator);
            });
    connect(navigatorController, &NavigatorController::loadFailed, this, &MainWindow::reportError);
    const auto openGeneratedSql = [this](quint64 connection, const QString& sql) {
        if (openConnectedSql(connection, sql, tr("Generated SQL %1").arg(nextDocumentNumber())))
            toast_->showToast(tr("SQL generated"), tr("Review the draft before running."),
                              ToastVariant::Success);
    };
    connect(navigatorController, &NavigatorController::sqlGenerated, this, openGeneratedSql);
    connect(navigatorController, &NavigatorController::dataSearchRequested, this,
            &MainWindow::searchData);
    openGeneratedSql_ = openGeneratedSql;

    auto catalogSize = std::make_shared<qsizetype>(0);
    const auto completionConnection = [this]() -> std::optional<quint64> {
        const auto* editor = qobject_cast<SqlEditor*>(editors_->currentWidget());
        const auto target = editor ? editor->connectionTarget() : std::nullopt;
        return target && workspace_->liveConnectionLabel(*target) ? target : std::nullopt;
    };
    auto rebuildCompletion = [this, completionConnection, catalogSize,
                              model = navigatorController->model()] {
        const auto connection = completionConnection();
        if (!connection) {
            completion_->setCatalog(CompletionService(savedSnippets_));
            return;
        }
        auto snapshot = model->completionSnapshot(*connection, CompletionService::limits());
        *catalogSize = static_cast<qsizetype>(snapshot.objects.size());
        completion_->setCatalog(
            completionCatalog(savedSnippets_, std::move(snapshot), *workspace_, *connection));
    };
    rebuildCompletion_ = rebuildCompletion;
    connect(completion_, &EditorCompletionController::loadsNeeded, navigatorController->model(),
            [completionConnection, model = navigatorController->model()](const QStringList& ids) {
                if (const auto connection = completionConnection())
                    model->loadObjects(*connection, ids);
            });
    connect(workspace_, &QueryWorkspace::documentTargetChanged, this, rebuildCompletion);
    scheduleTabTags_ = coalescedCall(this, [this] {
        syncDocumentTabTones();
        syncConnectionButton();
    });
    connect(workspace_, &QueryWorkspace::documentTargetChanged, this, scheduleTabTags_);
    connect(editors_, &QTabWidget::currentChanged, this, scheduleTabTags_);
    const auto rebuildLoadedCompletion = coalescedCall(this, rebuildCompletion);
    connect(navigatorController->model(), &NavigatorModel::completionChanged, this,
            [completionConnection, catalogSize, rebuildCompletion,
             rebuildLoadedCompletion](quint64 id) {
                if (completionConnection() != id)
                    return;
                if (*catalogSize < 2000)
                    rebuildCompletion();
                else
                    rebuildLoadedCompletion();
            });
    rebuildCompletion();
    connect(workspace_, &QueryWorkspace::connectionReady, navigatorController,
            [this, navigatorController](quint64 id) {
                navigatorController->addConnection(
                    id, workspace_->liveConnectionLabel(id).value_or(QString{}));
            });
    connect(workspace_, &QueryWorkspace::databaseSwitched, navigatorController,
            [this, navigatorController](quint64 id) {
                navigatorController->reloadConnection(
                    id, workspace_->liveConnectionLabel(id).value_or(QString{}));
            });
    connect(workspace_, &QueryWorkspace::connectionReady, this,
            &MainWindow::attachTabsToConnection);
}
SqlEditor* MainWindow::openConnectedSql(quint64 connection, const QString& sql,
                                        const QString& title) {
    if (databaseClosePending_ || !editors_->isEnabled() ||
        (recovery_ && (!recovery_->isReady() || recovery_->isClosing())))
        return nullptr;
    const auto label = workspace_->liveConnectionLabel(connection);
    if (!label) {
        reportFailure(tr("The selected connection is no longer available"), {},
                      RecoveryHint::ReconnectAndRefreshNavigator);
        return nullptr;
    }
    const auto bytes = sql.toUtf8();
    auto* editor = addEditor();
    if (!editor)
        return nullptr;
    if (!editor->restoreDocument(bytes, {}, 0, 0, true)) {
        editors_->removeTab(editors_->indexOf(editor));
        editor->deleteLater();
        reportFailure(tr("Could not open the generated SQL"), {}, RecoveryHint::RetryFromNavigator);
        return nullptr;
    }
    editor->setConnectionTarget(connection, *label);
    workspace_->documentChanged();
    editor->setProfileId(workspace_->profileIdForConnection(connection));
    editor->setProperty("documentTitle", title);
    editors_->setTabText(editors_->indexOf(editor), title + " •");
    editor->setFocus();
    if (recovery_)
        recovery_->changed();
    return editor;
}
void MainWindow::searchData(quint64 connection, const QList<DataSearchPathStep>& path) {
    const auto label = workspace_->liveConnectionLabel(connection);
    if (!label)
        return;
    if (!dataSearch_ || dataSearch_->connection() != connection) {
        delete dataSearch_;
        dataSearch_ = new DataSearchDialog(workspace_->adapter(), {connection, *label}, this);
        connect(dataSearch_, &DataSearchDialog::openRequested, this,
                [this](quint64 source, const QString& sql, const QString& title) {
                    if (openConnectedSql(source, sql, title))
                        findChild<QAction*>("runStatement")->trigger();
                });
    }
    dataSearch_->showScopes(EngineAdapter::dataSearchScopes(path));
}
void MainWindow::connectDatabaseJobs() {
    connect(workspace_, &QueryWorkspace::objectsChanged, this,
            [this](quint64 connection) { refreshNavigatorAfterChange(connection, {}); });
    connect(navigatorController_, &NavigatorController::tableCopyRequested, workspace_,
            &QueryWorkspace::copyTables);
}
void MainWindow::attachTabsToConnection(quint64 connection) {
    const auto profileId = workspace_->profileIdForConnection(connection);
    const auto label = workspace_->liveConnectionLabel(connection);
    if (profileId.isEmpty() || !label)
        return;
    const auto context = EngineAdapter::objectTabContext(profileId, connection);
    for (int i = 0; i < editors_->count(); ++i) {
        if (auto* editor = qobject_cast<SqlEditor*>(editors_->widget(i))) {
            const auto target = editor->connectionTarget();
            if (editor->property("profileId").toString() == profileId &&
                !(target && workspace_->connectionAvailable(*target)))
                editor->setConnectionTarget(connection, *label);
            continue;
        }
        auto* object = qobject_cast<ObjectExplorer*>(editors_->widget(i));
        if (!object || !object->needsConnection() ||
            object->property("objectProfileId").toString() != context)
            continue;
        object->setProperty("objectConnection", QVariant::fromValue<qulonglong>(connection));
        object->restoreObject(connection, object->property("objectId").toString(),
                              object->property("objectLabel").toString(),
                              object->property("objectType").toString());
        if (editors_->currentWidget() == object)
            object->activateRestoredObject();
    }
}

void MainWindow::activateNavigatorObject(const QModelIndex& current) {
    if (!current.isValid())
        return;
    auto object = current;
    auto kind = object.data(NavigatorModel::KindRole).toString();
    const auto selectedKind = kind;
    while (object.isValid() && !EngineAdapter::objectKindTraits(kind).navigationAnchor) {
        object = object.parent();
        kind = object.data(NavigatorModel::KindRole).toString();
    }
    if (!object.isValid())
        return;
    const auto connection = object.data(NavigatorModel::ConnectionRole);
    if (!connection.isValid())
        return;
    const auto browsed = connection.toULongLong();
    const auto browse = [this, browsed] {
        if (!allowDocumentChange())
            return false;
        browsingConnection_ = browsed;
        emit browsingConnectionChanged(browsed);
        return true;
    };
    if (!EngineAdapter::objectKindTraits(kind).opensObjectTab)
        browse();
    else {
        auto* tree = findChild<QTreeView*>("databaseNavigator");
        const auto verifiedPinPane = tree ? tree->property("verifiedPinPane") : QVariant{};
        const bool verifiedPinTarget = verifiedPinPane.isValid() &&
                                       EngineAdapter::objectKindTraits(selectedKind).relation &&
                                       tree->property("verifiedPinParentId").toString() ==
                                           object.data(NavigatorModel::ObjectIdRole).toString();
        const auto pane = verifiedPinTarget
                              ? verifiedPinPane.toInt()
                              : EngineAdapter::objectKindTraits(selectedKind).detailPane;
        const auto objectId = object.data(NavigatorModel::ObjectIdRole).toString();
        if (!objectStillOpening(browsed, objectId, kind, pane) && browse())
            openObjectTab(browsed, objectId,
                          object.data(NavigatorModel::QualifiedNameRole).toString(), kind,
                          object.data(NavigatorModel::PropertiesRole).toList(), pane);
    }
}
void MainWindow::reloadObjectTabs(quint64 connection, const QString& name) {
    QString refused;
    for (int i = 0; i < editors_->count(); ++i)
        if (auto* object = qobject_cast<ObjectExplorer*>(editors_->widget(i));
            object && object->connection() == connection && !object->hasPendingChanges() &&
            object->property("objectLabel").toString() == name)
            refused = object->reload();
    if (!refused.isEmpty())
        reportNotice(refused);
}
void MainWindow::refreshNavigatorAfterChange(quint64 connection, const QString& objectId) {
    navigatorController_->model()->refreshObject(connection, objectId);
}
}
