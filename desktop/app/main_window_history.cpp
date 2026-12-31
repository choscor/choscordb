#include "app/main_window.h"

#include "app/editor_preferences.h"
#include "app/main_window_ui.h"
#include "app/query_workspace.h"
#include "app/workspace_recovery.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "bridge/text_filter.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/history_row/history_row.h"
#include "design_system/menu/menu.h"
#include "design_system/text/text.h"
#include "models/history_label.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/sidebar_section/sidebar_section.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QClipboard>
#include <QGuiApplication>
#include <QLabel>
#include <QListWidget>
#include <QMenu>
#include <QScrollBar>
#include <QStackedWidget>
#include <QTabWidget>
#include <functional>
#include <memory>
#include <utility>

namespace choscordb {
namespace {
constexpr int HistoryPanelIndex = 2;

QString historyPreview(const QString& sql, quint32 maxChars, bool markTruncation) {
    const auto preview = EngineAdapter::historySqlPreview(sql, maxChars);
    return preview.text + (markTruncation && preview.truncated ? QStringLiteral("…") : QString{});
}

SavedHistoryEntry entryOf(const QListWidgetItem& item) {
    return item.data(Qt::UserRole).value<SavedHistoryEntry>();
}

QListWidgetItem* historyItem(const SavedHistoryEntry& entry, const QString& connection,
                             const QString& driver) {
    using Row = design::RecentHistoryRowDelegate;
    const auto preview = historyPreview(entry.sql, 100, false);
    const auto when = historyTimeLabel(entry);
    auto item = std::make_unique<QListWidgetItem>(
        QStringLiteral("%1\n%2 · %3 · %4").arg(preview, connection, when, entry.status));
    item->setData(Qt::UserRole, QVariant::fromValue(entry));
    item->setData(Row::SqlRole, preview);
    item->setData(Row::ConnectionRole, connection);
    item->setData(Row::WhenRole, when);
    item->setData(Row::StatusRole, entry.status);
    item->setData(Row::StatusLabelRole, EngineAdapter::historyStatusLabel(entry.status));
    item->setData(Row::DriverRole, driver);
    item->setToolTip(historyPreview(entry.sql, 2000, true));
    return item.release();
}

void showHistoryEntries(QListWidget& list, const QList<SavedHistoryEntry>& entries,
                        const ConnectionTree& connections,
                        const QHash<QString, QString>& profileNames) {
    const auto* current = list.currentItem();
    const auto currentId = current ? entryOf(*current).id : QString();
    const int scroll = list.verticalScrollBar()->value();
    list.clear();
    for (const auto& entry : entries) {
        const auto* saved = connections.connectionItem(entry.profileId);
        auto* item = historyItem(entry, historyConnectionLabel(entry, profileNames),
                                 saved ? ConnectionTree::profile(*saved).driver : QString());
        list.addItem(item);
        if (!currentId.isEmpty() && entry.id == currentId)
            list.setCurrentItem(item);
    }
    list.doItemsLayout();
    list.verticalScrollBar()->setValue(scroll);
}

void filterHistoryItems(QListWidget& list, const FilterField& search, design::Text& status) {
    const TextFilter query(search.text());
    bool anyMatch = false;
    for (int i = 0; i < list.count(); ++i) {
        auto* item = list.item(i);
        const bool matches = query.matches(item->text() + '\n' + entryOf(*item).sql);
        item->setHidden(!matches);
        anyMatch = anyMatch || matches;
    }
    if (list.count() > 0)
        presentPanel(&status, PanelKind::History,
                     {.loaded = true, .hasRows = anyMatch, .filtered = !query.blank()});
}
}

bool MainWindow::historyAvailable() const {
    return workspace_ && !databaseClosePending_ &&
           (!recovery_ || (recovery_->isReady() && !recovery_->isClosing()));
}

void MainWindow::connectHistory(const Ui& ui) {
    const auto sidebarPanels = ui.sidebarPanels;
    const auto historySearch = ui.historySearch;
    const auto historyStatus = ui.historyStatus;
    const auto historySection = ui.historySection;
    const auto historyItems = ui.historyItems;
    const auto clearHistory = ui.clearHistory;
    auto* adapter = workspace_->adapter();
    const auto listToken = std::make_shared<quint64>(0);
    const auto clearToken = std::make_shared<quint64>(0);
    const auto filterHistory = [historyItems, historySearch, historyStatus] {
        filterHistoryItems(*historyItems, *historySearch, *historyStatus);
    };
    connect(historySearch, &FilterField::filterChanged, this, filterHistory);
    const auto refresh = [this, historySection, listToken] {
        *listToken = nextRequestToken();
        if (workspace_->adapter()->listHistory(EngineAdapter::recentHistoryRows(), 0, *listToken))
            historySection->setBusy(
                true,
                EngineAdapter::panelPresentation(PanelKind::History, PanelState::Loading).message);
    };
    const auto refreshIfShown = [sidebarPanels, refresh] {
        if (sidebarPanels->currentIndex() == HistoryPanelIndex)
            refresh();
    };
    connect(sidebarPanels, &QStackedWidget::currentChanged, this, refreshIfShown);
    connect(preferences_, &EditorPreferencesController::historyPolicyConfirmed, this,
            refreshIfShown);
    connectHistoryRecordingNote(ui);
    connect(adapter, &EngineAdapter::historyCleared, this, [refreshIfShown, clearToken](quint64) {
        *clearToken = 0;
        refreshIfShown();
    });
    connect(adapter, &EngineAdapter::eventReady, this, [refreshIfShown](const BridgeEvent& event) {
        const auto kind = bridge_detail::fromRust(event.kind);
        if (kind == QStringLiteral("query_finished") || kind == QStringLiteral("query_failed"))
            refreshIfShown();
    });
    connectHistoryResults(ui, listToken, clearToken, filterHistory);
    connect(clearHistory, &QAbstractButton::clicked, this, [this, clearToken] {
        if (!ConfirmationDialog::confirm(
                this, tr("Clear history"),
                tr("Delete all stored query history? You cannot undo this."), tr("Clear history"),
                ConfirmationDialog::Consequence::Destructive))
            return;
        *clearToken = nextRequestToken();
        workspace_->adapter()->clearHistory(*clearToken);
    });
    const auto openItem = [this](QListWidgetItem* item) { openHistoryEntry(entryOf(*item)); };
    connect(historyItems, &QListWidget::itemClicked, this, openItem);
    connect(historyItems, &QListWidget::itemActivated, this, openItem);
    historyItems->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(historyItems, &QWidget::customContextMenuRequested, this,
            [this, historyItems](const QPoint& point) { showHistoryMenu(*historyItems, point); });
}

void MainWindow::connectHistoryResults(const Ui& ui, const std::shared_ptr<quint64>& listToken,
                                       const std::shared_ptr<quint64>& clearToken,
                                       const std::function<void()>& filterHistory) {
    const auto savedConnections = ui.savedConnections;
    const auto historyStatus = ui.historyStatus;
    const auto historySection = ui.historySection;
    const auto historyItems = ui.historyItems;
    const auto clearHistory = ui.clearHistory;
    connect(workspace_->adapter(), &EngineAdapter::historyListed, this,
            [this, historyItems, historyStatus, historySection, clearHistory, filterHistory,
             savedConnections, listToken](quint64 token, const QList<SavedHistoryEntry>& entries) {
                if (!token || token != *listToken)
                    return;
                historySection->setBusy(false);
                showHistoryEntries(*historyItems, entries, *savedConnections, savedProfileNames());
                clearHistory->setEnabled(!entries.isEmpty());
                presentPanel(historyStatus, PanelKind::History,
                             {.loaded = true, .hasRows = !entries.isEmpty()});
                filterHistory();
            });
    connect(workspace_->adapter(), &EngineAdapter::recoveryFailed, this,
            [this, historySection, historyStatus, listToken, clearToken](quint64 token,
                                                                         const QString& error) {
                if (token && token == *clearToken) {
                    *clearToken = 0;
                    reportFailure(tr("Could not clear the query history"), error,
                                  RecoveryHint::Retry);
                    return;
                }
                if (!token || token != *listToken)
                    return;
                historySection->setBusy(false);
                presentPanel(historyStatus, PanelKind::History, PanelState::Failed, error);
            });
}

void MainWindow::connectHistoryRecordingNote(const Ui& ui) {
    const auto note = ui.historyRecordingOff;
    connect(workspace_->adapter(), &EngineAdapter::historyPolicyReady, note,
            [note](quint64, const HistoryPolicy& policy) { note->setVisible(!policy.enabled); });
    connect(ui.sidebarPanels, &QStackedWidget::currentChanged, this, [this](int panel) {
        if (panel == HistoryPanelIndex)
            workspace_->adapter()->getHistoryPolicy(nextRequestToken());
    });
}

void MainWindow::showHistoryMenu(QListWidget& list, const QPoint& point) {
    const auto* item = list.itemAt(point);
    if (!item)
        return;
    const auto entry = entryOf(*item);
    QMenu menu(&list);
    menu.setObjectName("sidebarHistoryMenu");
    connect(menu.addAction(tr("Open in a new query")), &QAction::triggered, this,
            [this, entry] { openHistoryEntry(entry); });
    connect(menu.addAction(tr("Copy SQL")), &QAction::triggered, &list,
            [entry] { QGuiApplication::clipboard()->setText(entry.sql); });
    design::execContextMenu(menu, list.viewport()->mapToGlobal(point));
}

void MainWindow::openHistoryEntry(const SavedHistoryEntry& entry) {
    if (!historyAvailable()) {
        reportNotice(tr("The workspace is busy. Wait until it is ready, then open the entry."));
        return;
    }
    for (int i = 0; i < editors_->count(); ++i) {
        const auto* existing = qobject_cast<SqlEditor*>(editors_->widget(i));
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
        reportFailure(tr("Could not open the history entry"), {}, RecoveryHint::RetryFromHistory);
        editors_->removeTab(editors_->indexOf(editor));
        editor->deleteLater();
        if (!editors_->count())
            showScreen(Screen::Start);
        return;
    }
    editor->setProfileId(entry.profileId);
    std::optional<quint64> connection;
    QString label = entry.profileId.isEmpty() ? tr("Unavailable connection")
                                              : historyConnectionLabel(entry, {});
    if (const auto live = workspace_->liveConnectionForProfile(entry.profileId)) {
        connection = live->id;
        label = live->label;
    }
    editor->setConnectionTarget(connection, label);
    editor->setProperty("historyRecordId", entry.id);
    workspace_->documentChanged();
    editor->setProperty("documentTitle", tr("History query %1").arg(nextDocumentNumber_));
    editors_->setTabText(editors_->indexOf(editor),
                         editor->property("documentTitle").toString() + " •");
    if (recovery_)
        recovery_->changed();
}
}
