#include "app/main_window.h"

#include "app/appearance_controller.h"
#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/main_window_widgets.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "bridge/text_filter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/history_row/history_row.h"
#include "design_system/menu/menu.h"
#include "design_system/text/text.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/history_dock/history_dock.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/search_panel/search_panel.h"
#include "widgets/sidebar_section/sidebar_section.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QClipboard>
#include <QDateTime>
#include <QDockWidget>
#include <QGuiApplication>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMessageBox>
#include <QPushButton>
#include <QSplitter>
#include <QStackedWidget>
#include <QTabWidget>
#include <QTimer>
#include <QToolBar>
#include <QWidget>
#include <memory>
#include <utility>

namespace choscordb {
namespace {
QString historyPreview(const QString& sql, quint32 maxChars, bool markTruncation) {
    const auto bytes = sql.toUtf8();
    const auto preview = history_sql_preview(bridge_detail::utf8View(bytes), maxChars);
    return bridge_detail::fromRust(preview.text) +
           (markTruncation && preview.truncated ? QStringLiteral("…") : QString{});
}
}

void MainWindow::connectLifecycle(const Ui& ui, const QString& storagePath) {
    const auto fileMenu = ui.fileMenu;
    const auto newQuery = ui.newQuery;
    const auto open = ui.open;
    const auto save = ui.save;
    const auto quit = ui.quit;
    const auto editMenu = ui.editMenu;
    const auto navigator = ui.navigator;
    const auto sidebarPanels = ui.sidebarPanels;
    const auto savedConnections = ui.savedConnections;
    const auto historySearch = ui.historySearch;
    const auto historyStatus = ui.historyStatus;
    const auto historySection = ui.historySection;
    const auto historyItems = ui.historyItems;
    const auto resetLayout = ui.resetLayout;
    const auto toolbar = ui.toolbar;
    const auto splitter = ui.splitter;
    const auto workspaceTabs = ui.workspaceTabs;
    const auto toolbarHost = ui.toolbarHost;
    const auto searchActions = ui.searchActions;
    const auto toast = ui.toast;
    if (!storagePath.isEmpty()) {
        recovery_ = new WorkspaceRecoveryController(editors_, [this] { return addEditor(); }, this);
        recovery_->setObjectFactory([this](const SavedWorkspaceTab& tab) -> QWidget* {
            auto* explorer = initialObjectExplorer_;
            initialObjectExplorer_ = nullptr;
            if (!explorer)
                explorer = makeObjectExplorer();
            explorer->setProperty("objectProfileId", tab.profileId);
            explorer->setProperty("objectConnection", QVariant::fromValue<qulonglong>(0));
            explorer->setProperty("objectId", tab.objectId);
            explorer->setProperty("objectType", tab.objectType);
            explorer->setProperty("objectLabel", tab.label);
            explorer->restoreObject(std::nullopt, tab.objectId, tab.label, tab.objectType);
            explorer->selectPane(int(EngineAdapter::savedObjectPane(tab.pane)));
            return explorer;
        });
        auto* recoveryMenu = new QMenu(tr("Workspace recovery"), fileMenu);
        recoveryMenu->setObjectName("workspaceRecoveryMenu");
        fileMenu->insertMenu(quit, recoveryMenu);
        auto* retry = recoveryMenu->addAction(tr("Retry workspace recovery"));
        retry->setObjectName("retryWorkspaceRecovery");
        auto* startNew = recoveryMenu->addAction(tr("Start new workspace"));
        startNew->setObjectName("startNewWorkspace");
        auto* discardClose = recoveryMenu->addAction(tr("Close without recovery"));
        discardClose->setObjectName("closeWithoutRecovery");
        auto* cancelClose = recoveryMenu->addAction(tr("Keep workspace open"));
        cancelClose->setObjectName("cancelRecoveryClose");
        auto* recoveryHeader = new QWidget;
        recoveryHeader->setObjectName("workspaceToolbar");
        auto* recoveryHeaderLayout = new QHBoxLayout(recoveryHeader);
        recoveryHeaderLayout->setContentsMargins(0, 0, 0, 0);
        recoveryHeaderLayout->setSpacing(0);
        recoveryHeaderLayout->addWidget(toolbarHost, 1);
        workspaceTabs->workspaceBar()->setHeader(recoveryHeader);
        for (auto* action : {retry, startNew, discardClose, cancelClose})
            action->setEnabled(false);
        const auto showRecovery = [toolbar, retry] {
            toolbar->setEnabled(false);
            retry->setEnabled(true);
        };
        const auto hideRecovery = [toolbar, toast, retry, startNew, discardClose, cancelClose] {
            toast->clearPinnedToast();
            for (auto* action : {retry, startNew, discardClose, cancelClose})
                action->setEnabled(false);
            toolbar->setEnabled(true);
        };
        connect(retry, &QAction::triggered, recovery_, &WorkspaceRecoveryController::retry);
        connect(startNew, &QAction::triggered, recovery_, &WorkspaceRecoveryController::startEmpty);
        connect(startNew, &QAction::triggered, this, [this, hideRecovery, workspaceTabs] {
            if (!recovery_->isReady())
                return;
            workspaceTabs->workspaceBar()->setProperty("recoveryActive", false);
            workspaceTabs->workspaceBar()->setHeaderVisible(
                qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr);
            hideRecovery();
        });
        connect(discardClose, &QAction::triggered, recovery_,
                &WorkspaceRecoveryController::closeWithoutRecovery);
        connect(cancelClose, &QAction::triggered, this, [this, hideRecovery, workspaceTabs] {
            updateInstall_ = {};
            appearanceCloseApproved_ = false;
            recovery_->cancelClose();
            workspaceTabs->workspaceBar()->setProperty("recoveryActive", false);
            workspaceTabs->workspaceBar()->setHeaderVisible(
                qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr);
            if (!editors_->count())
                screens_->setCurrentIndex(static_cast<int>(Screen::Start));
            hideRecovery();
        });
        connect(recovery_, &WorkspaceRecoveryController::mutationEnabled, this,
                [newQuery, open, save, editMenu, searchActions](bool enabled) {
                    editMenu->setEnabled(enabled);
                    for (auto* action : searchActions)
                        action->setEnabled(enabled);
                    newQuery->setEnabled(enabled);
                    open->setEnabled(enabled);
                    save->setEnabled(enabled);
                });
        connect(recovery_, &WorkspaceRecoveryController::restoreTabsRequested,
                workspace_->adapter(), &EngineAdapter::restoreWorkspaceTabs);
        connect(recovery_, &WorkspaceRecoveryController::saveTabsRequested, workspace_->adapter(),
                &EngineAdapter::saveWorkspaceTabs);
        connect(workspace_->adapter(), &EngineAdapter::workspaceTabsRestored, recovery_,
                &WorkspaceRecoveryController::restoredTabs);
        connect(workspace_->adapter(), &EngineAdapter::workspaceSaved, recovery_,
                &WorkspaceRecoveryController::saved);
        connect(workspace_->adapter(), &EngineAdapter::recoveryFailed, recovery_,
                &WorkspaceRecoveryController::failed);
        connect(recovery_, &WorkspaceRecoveryController::persistenceSucceeded, this,
                [this, hideRecovery, workspaceTabs] {
                    workspaceTabs->workspaceBar()->setProperty("recoveryActive", false);
                    workspaceTabs->workspaceBar()->setHeaderVisible(
                        qobject_cast<SqlEditor*>(editors_->currentWidget()) != nullptr);
                    hideRecovery();
                });
        connect(recovery_, &WorkspaceRecoveryController::errorOccurred, this,
                [this, showRecovery, toast, startNew, discardClose, cancelClose,
                 workspaceTabs](const QString& error, bool closing) {
                    if (closing && updateInstall_) {
                        updateInstall_ = {};
                        appearanceCloseApproved_ = false;
                        recoveryCloseApproved_ = false;
                        recovery_->cancelClose();
                        reportNotice(tr("Update postponed: %1").arg(error));
                        return;
                    }
                    const auto title = closing ? tr("Could not save workspace before closing")
                                       : recovery_->isReady()
                                           ? tr("Could not save workspace for recovery")
                                           : tr("Could not restore workspace");
                    toast->showPinnedToast(
                        title,
                        tr("Details: %1. Recovery actions: File → Workspace recovery.").arg(error),
                        ToastVariant::Danger);
                    startNew->setEnabled(!closing && !recovery_->isReady());
                    discardClose->setEnabled(closing);
                    cancelClose->setEnabled(closing);
                    showRecovery();
                    workspaceTabs->workspaceBar()->setProperty("recoveryActive", true);
                    screens_->setCurrentIndex(static_cast<int>(Screen::Sql));
                    workspaceTabs->workspaceBar()->setHeaderVisible(true);
                });
        connect(recovery_, &WorkspaceRecoveryController::closeReady, this, [this] {
            recoveryCloseApproved_ = true;
            QTimer::singleShot(0, this, [this] { close(); });
        });
        connect(recovery_, &WorkspaceRecoveryController::mutationEnabled, search_,
                &QWidget::setEnabled);
        connect(
            recovery_, &WorkspaceRecoveryController::restoreCompleted, this, [this](bool hasTabs) {
                screens_->setCurrentIndex(static_cast<int>(hasTabs ? Screen::Sql : Screen::Start));
                if (auto* object = qobject_cast<ObjectExplorer*>(editors_->currentWidget()))
                    object->activateRestoredObject();
            });
        recovery_->start();
    }
    history_ = new HistoryDock(workspace_->adapter(), this);
    auto filterHistory = [historyItems, historySearch, historyStatus] {
        const TextFilter query(historySearch->text());
        bool anyMatch = false;
        for (int i = 0; i < historyItems->count(); ++i) {
            auto* item = historyItems->item(i);
            const auto entryData = item->data(Qt::UserRole);
            const auto entry = entryData.value<SavedHistoryEntry>();
            const bool matches = query.matches(item->text() + '\n' + entry.sql);
            item->setHidden(!matches);
            anyMatch = anyMatch || matches;
        }
        if (historyItems->count() > 0)
            presentPanel(historyStatus, PanelKind::History,
                         {.loaded = true, .hasRows = anyMatch, .filtered = !query.blank()});
    };
    connect(historySearch, &FilterField::filterChanged, this, filterHistory);
    auto refreshRecentHistory = [this, historyStatus, historyItems, historySection] {
        if (!workspace_)
            return;
        historyItems->clear();
        historyStatus->hide();
        sidebarHistoryToken_ = nextRequestToken();
        if (!workspace_->adapter()->listHistory(EngineAdapter::recentHistoryRows(), 0,
                                                sidebarHistoryToken_))
            return;
        historySection->setBusy(
            true,
            EngineAdapter::panelPresentation(PanelKind::History, PanelState::Loading).message);
    };
    connect(sidebarPanels, &QStackedWidget::currentChanged, this,
            [refreshRecentHistory](int index) {
                if (index == 2)
                    refreshRecentHistory();
            });
    connect(workspace_->adapter(), &EngineAdapter::historyListed, this,
            [this, historyItems, historyStatus, historySection, filterHistory,
             savedConnections](quint64 token, const QList<SavedHistoryEntry>& entries) {
                if (token != sidebarHistoryToken_ || !token)
                    return;
                historySection->setBusy(false);
                historyItems->clear();
                for (const auto& entry : entries) {
                    const auto preview = historyPreview(entry.sql, 100, false);
                    const auto when = QDateTime::fromSecsSinceEpoch(entry.timestamp)
                                          .toLocalTime()
                                          .toString(QStringLiteral("yyyy-MM-dd HH:mm"));
                    QString profileName =
                        entry.profileId.isEmpty() ? tr("Unsaved connection") : entry.profileId;
                    QString driver;
                    for (int i = 0; i < savedConnections->count(); ++i) {
                        const auto profileData = savedConnections->item(i)->data(Qt::UserRole);
                        const auto profile = profileData.value<SavedProfile>();
                        if (profile.id == entry.profileId) {
                            profileName = profile.name;
                            driver = profile.driver;
                            break;
                        }
                    }
                    auto* item =
                        new QListWidgetItem(QStringLiteral("%1\n%2 · %3 · %4")
                                                .arg(preview, profileName, when, entry.status),
                                            historyItems);
                    item->setData(Qt::UserRole, QVariant::fromValue(entry));
                    item->setData(design::RecentHistoryRowDelegate::SqlRole, preview);
                    item->setData(design::RecentHistoryRowDelegate::ConnectionRole, profileName);
                    item->setData(design::RecentHistoryRowDelegate::WhenRole, when);
                    item->setData(design::RecentHistoryRowDelegate::StatusRole, entry.status);
                    item->setData(design::RecentHistoryRowDelegate::DriverRole, driver);
                    item->setToolTip(historyPreview(entry.sql, 2000, true));
                }
                presentPanel(historyStatus, PanelKind::History,
                             {.loaded = true, .hasRows = !entries.isEmpty()});
                filterHistory();
            });
    connect(workspace_->adapter(), &EngineAdapter::recoveryFailed, this,
            [this, historySection, historyStatus](quint64 token, const QString& error) {
                if (token != sidebarHistoryToken_)
                    return;
                historySection->setBusy(false);
                presentPanel(historyStatus, PanelKind::History, PanelState::Failed, error);
            });
    auto openHistoryItem = [this](QListWidgetItem* item) {
        const auto entryData = item->data(Qt::UserRole);
        const auto entry = entryData.value<SavedHistoryEntry>();
        sidebarHistoryOpen_ = true;
        emit history_->openRequested(entry);
        sidebarHistoryOpen_ = false;
    };
    connect(historyItems, &QListWidget::itemClicked, this, openHistoryItem);
    connect(historyItems, &QListWidget::itemActivated, this, openHistoryItem);
    historyItems->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(historyItems, &QWidget::customContextMenuRequested, this,
            [historyItems, openHistoryItem](const QPoint& point) {
                auto* item = historyItems->itemAt(point);
                if (!item)
                    return;
                const auto entryData = item->data(Qt::UserRole);
                const auto sql = entryData.value<SavedHistoryEntry>().sql;
                QMenu menu(historyItems);
                menu.setObjectName("sidebarHistoryMenu");
                connect(menu.addAction(tr("Open in a new query")), &QAction::triggered,
                        historyItems, [item, openHistoryItem] { openHistoryItem(item); });
                connect(menu.addAction(tr("Copy SQL")), &QAction::triggered, historyItems,
                        [sql] { QGuiApplication::clipboard()->setText(sql); });
                design::execContextMenu(menu, historyItems->viewport()->mapToGlobal(point));
            });
    connect(preferences_, &EditorPreferencesController::historyPolicyConfirmed, history_,
            &HistoryDock::applyConfirmedPolicy);
    history_->hide();
    appearance_ = new AppearanceController(theme_, workspace_->adapter(), this, navigator, splitter,
                                           {findChild<QAction*>("toggleSidebar"),
                                            sidebarPanels,
                                            {findChild<QAbstractButton*>("sidebarConnections"),
                                             findChild<QAbstractButton*>("sidebarSaved"),
                                             findChild<QAbstractButton*>("sidebarHistory")}},
                                           resultColumnWidths_);
    preferences_->setAppearanceController(appearance_);
    connect(resetLayout, &QAction::triggered, appearance_, &AppearanceController::resetLayout);
    connect(appearance_, &AppearanceController::warningChanged, this,
            [this, shown = std::make_shared<QString>()](const QString& warning) {
                clearNotice(std::exchange(*shown, warning));
                if (!warning.isEmpty())
                    reportNotice(warning);
            });
    const auto closeNotice = std::make_shared<QString>();
    connect(appearance_, &AppearanceController::flushFailed, this,
            [this, closeNotice](const QString& error) {
                updateInstall_ = {};
                appearanceCloseApproved_ = false;
                *closeNotice = tr("Close postponed: %1").arg(error);
                reportNotice(*closeNotice);
            });
    connect(appearance_, &AppearanceController::flushReady, this, [this, closeNotice] {
        clearNotice(std::exchange(*closeNotice, {}));
        appearanceCloseApproved_ = true;
        QTimer::singleShot(0, this, [this] { close(); });
    });
    if (recovery_) {
        history_->setEnabled(recovery_->isReady() && !recovery_->isClosing());
        connect(recovery_, &WorkspaceRecoveryController::mutationEnabled, history_,
                &QWidget::setEnabled);
    }
    connect(history_, &HistoryDock::openRequested, this, [this](const SavedHistoryEntry& entry) {
        if (databaseClosePending_ ||
            (recovery_ && (!recovery_->isReady() || recovery_->isClosing()))) {
            reportNotice(tr("The workspace is busy. Wait until it is ready, then open the entry."));
            return;
        }
        for (int i = 0; sidebarHistoryOpen_ && i < editors_->count(); ++i) {
            auto* existing = qobject_cast<SqlEditor*>(editors_->widget(i));
            if (existing && !entry.id.isEmpty() &&
                existing->property("historyRecordId").toString() == entry.id) {
                if (!allowDocumentChange())
                    return;
                editors_->setCurrentIndex(i);
                showScreen(Screen::Sql);
                return;
            }
        }
        auto* editor = addEditor();
        if (!editor)
            return;
        if (!editor->restoreDocument(entry.sql.toUtf8(), {}, 0, 0, true)) {
            reportFailure(tr("Could not open the history entry"), {},
                          RecoveryHint::RetryFromHistory);
            editors_->removeTab(editors_->indexOf(editor));
            editor->deleteLater();
            if (!editors_->count())
                showScreen(Screen::Start);
            return;
        }
        editor->setProfileId(entry.profileId);
        std::optional<quint64> historyConnection;
        QString historyLabel =
            entry.profileId.isEmpty() ? tr("Unavailable connection") : entry.profileId;
        if (const auto live = workspace_->liveConnectionForProfile(entry.profileId)) {
            historyConnection = live->id;
            historyLabel = live->label;
        }
        editor->setConnectionTarget(historyConnection, historyLabel);
        editor->setProperty("historyRecordId", entry.id);
        workspace_->documentChanged();
        editor->setProperty("documentTitle", tr("History query %1").arg(nextDocumentNumber_));
        editors_->setTabText(editors_->indexOf(editor),
                             editor->property("documentTitle").toString() + " •");
        if (recovery_)
            recovery_->changed();
    });
    connect(workspace_->adapter(), &EngineAdapter::eventReady, this,
            [this, sidebarPanels, refreshRecentHistory](const BridgeEvent& event) {
                const auto kind = bridge_detail::fromRust(event.kind);
                if (history_->isVisible() && (kind == "query_finished" || kind == "query_failed"))
                    history_->refresh();
                if (sidebarPanels->currentIndex() == 2 &&
                    (kind == "query_finished" || kind == "query_failed"))
                    refreshRecentHistory();
            });
    connect(workspace_->adapter(), &EngineAdapter::historyCleared, this,
            [sidebarPanels, refreshRecentHistory](quint64) {
                if (sidebarPanels->currentIndex() == 2)
                    refreshRecentHistory();
            });
    connect(workspace_->adapter(), &EngineAdapter::shutdownReady, this, [this] {
        databaseClosePending_ = false;
        databaseCloseApproved_ = true;
        QTimer::singleShot(0, this, [this] { close(); });
    });
    connect(workspace_->adapter(), &EngineAdapter::shutdownFailed, this,
            [this](const QString& error, bool retryable) {
                QTimer::singleShot(0, this, [this, error, retryable] {
                    setEnabled(true);
                    if (updateInstall_) {
                        updateInstall_ = {};
                        databaseClosePending_ = false;
                        appearanceCloseApproved_ = false;
                        recoveryCloseApproved_ = false;
                        if (recovery_)
                            recovery_->cancelClose();
                        workspace_->cancelShutdown();
                        history_->setEnabled(true);
                        reportNotice(tr("Update postponed: %1").arg(error));
                        return;
                    }
                    ConfirmationDialog box(QMessageBox::Warning, tr("History could not be flushed"),
                                           error, QMessageBox::Cancel, this);
                    box.setTextFormat(Qt::PlainText);
                    auto* discard = box.addActionButton(
                        tr("Close without history"), ConfirmationDialog::Consequence::Destructive);
                    auto* retry = retryable
                                      ? box.addActionButton(tr("Retry"),
                                                            ConfirmationDialog::Consequence::Safe)
                                      : nullptr;
                    box.setDefaultButton(QMessageBox::Cancel);
                    box.exec();
                    if (retry && box.clickedButton() == retry) {
                        setEnabled(false);
                        workspace_->beginShutdown();
                    } else if (box.clickedButton() == discard) {
                        workspace_->shutdown();
                        databaseCloseApproved_ = true;
                        databaseClosePending_ = false;
                        QTimer::singleShot(0, this, [this] { close(); });
                    } else {
                        databaseClosePending_ = false;
                        appearanceCloseApproved_ = false;
                        recoveryCloseApproved_ = false;
                        if (recovery_)
                            recovery_->cancelClose();
                        workspace_->cancelShutdown();
                        history_->setEnabled(true);
                    }
                });
            });
}
}
