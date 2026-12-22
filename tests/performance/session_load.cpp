#include "session_load.h"
#include "app/main_window.h"
#include "app/query_workspace.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "process_memory.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QDialog>
#include <QScrollBar>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>
#include <algorithm>

namespace {
constexpr int OpenTabs = 30, WarmCycles = 50, Cycles = 120, Scrolls = 10;
constexpr int Rows = 1000, StuckMs = 60000;
}

SessionLoad::SessionLoad(choscordb::MainWindow& window, int minutes, Hooks hooks, QObject* parent)
    : QObject(parent), window_(window), workspace_(window.findChild<choscordb::QueryWorkspace*>()),
      tabs_(window.findChild<QTabWidget*>("editorTabs")),
      grid_(window.findChild<QTableView*>("queryResults")), minutes_(minutes),
      hooks_(std::move(hooks)) {
    connect(grid_->model(), &QAbstractItemModel::modelReset, this, [this] {
        if (waitingRows_)
            QTimer::singleShot(0, this, [this] { rowsShown(); });
    });
    auto* watchdog = new QTimer(this);
    connect(watchdog, &QTimer::timeout, this, [this] {
        if (progress_.elapsed() > StuckMs)
            finish("The session made no progress for one minute");
    });
    watchdog->start(StuckMs / 6);
}
void SessionLoad::start() {
    const auto connection = workspace_->selectedConnection();
    elapsed_.start();
    progress_.start();
    if (!connection) {
        finish("The session has no connection");
        return;
    }
    connection_ = *connection;
    step("session-open-tab", &SessionLoad::openTab);
}
void SessionLoad::step(const char* phase, void (SessionLoad::*action)()) {
    QTimer::singleShot(0, this, [this, phase, action] {
        if (finished_)
            return;
        hooks_.phase(QString::fromLatin1(phase));
        QTimer::singleShot(0, this, [this, action] {
            if (!finished_)
                (this->*action)();
        });
    });
}
void SessionLoad::openTab() {
    const int before = tabs_->count();
    window_.openConnectionQuery(connection_);
    auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs_->currentWidget());
    if (tabs_->count() != before + 1 || !editor) {
        finish("The session could not open a tab");
        return;
    }
    editor->setText(QStringLiteral("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n "
                                   "WHERE x<%1) SELECT x + %2 AS id, printf('%080d', x) AS name, "
                                   "x * 1.25 AS amount, NULL AS note FROM n")
                        .arg(Rows)
                        .arg(cycle_ * Rows));
    step("session-run", &SessionLoad::runQuery);
}
void SessionLoad::runQuery() {
    auto* run = window_.findChild<QAction*>("runStatement");
    if (!run->isEnabled()) {
        finish("The session could not run a query");
        return;
    }
    waitingRows_ = true;
    run->trigger();
}
void SessionLoad::rowsShown() {
    const auto* model = grid_->model();
    if (!waitingRows_ || model->rowCount() != Rows ||
        model->data(model->index(0, 0)).toLongLong() != cycle_ * Rows + 1)
        return;
    waitingRows_ = false;
    scrolls_ = 0;
    step("session-scroll", &SessionLoad::scrollGrid);
}
void SessionLoad::scrollGrid() {
    auto* bar = grid_->verticalScrollBar();
    bar->setValue(bar->maximum() * ++scrolls_ / Scrolls);
    if (scrolls_ < Scrolls)
        step("session-scroll", &SessionLoad::scrollGrid);
    else
        step("session-switch-tab", &SessionLoad::switchTab);
}
void SessionLoad::switchTab() {
    tabs_->setCurrentIndex(0);
    step("session-switch-tab", &SessionLoad::returnToTab);
}
void SessionLoad::returnToTab() {
    tabs_->setCurrentIndex(tabs_->count() - 1);
    step("session-quick-search", &SessionLoad::openQuickSearch);
}
void SessionLoad::openQuickSearch() {
    step("session-quick-search", &SessionLoad::typeQuickSearch);
    window_.findChild<QAction*>("quickSwitch")->trigger();
}
void SessionLoad::typeQuickSearch() {
    auto* search = window_.findChild<choscordb::design::QuickSearchDialog*>();
    if (!search || !search->isVisible()) {
        finish("The session could not open quick search");
        return;
    }
    emit search->queryChanged("select");
    step("session-quick-search", &SessionLoad::closeDialogs);
}
void SessionLoad::openSettings() {
    step("session-settings", &SessionLoad::closeDialogs);
    window_.findChild<QAction*>("preferences")->trigger();
}
void SessionLoad::closeDialogs() {
    bool settings = false;
    for (auto* dialog : window_.findChildren<QDialog*>())
        if (dialog->isVisible()) {
            settings |= !qobject_cast<choscordb::design::QuickSearchDialog*>(dialog);
            dialog->reject();
        }
    if (!settings && cycle_ % 10 == 0)
        step("session-settings", &SessionLoad::openSettings);
    else
        step("session-close-tab", &SessionLoad::closeTab);
}
void SessionLoad::closeTab() {
    if (tabs_->count() > OpenTabs) {
        auto* editor = qobject_cast<choscordb::SqlEditor*>(tabs_->widget(1));
        if (editor)
            editor->setModified(false);
        const int before = tabs_->count();
        emit tabs_->tabCloseRequested(1);
        if (tabs_->count() != before - 1) {
            finish("The session could not close a tab");
            return;
        }
    }
    step("session-idle", &SessionLoad::endCycle);
}
void SessionLoad::endCycle() {
    progress_.restart();
    ++cycle_;
    if (!warm_ && cycle_ >= WarmCycles) {
        warm_ = true;
        if (!sample("warm"))
            return;
    }
    const bool more =
        minutes_ > 0 ? elapsed_.elapsed() < qint64(minutes_) * 60000 : cycle_ < Cycles;
    if (more || !warm_) {
        step("session-open-tab", &SessionLoad::openTab);
        return;
    }
    if (sample("end"))
        finish({});
}
bool SessionLoad::sample(const QString& name) {
    const auto resident = currentResidentBytes();
    if (!resident) {
        finish("Current resident memory sampling is unavailable");
        return false;
    }
    report_["session_" + name + "_rss_bytes"] = double(*resident);
    report_["session_" + name + "_objects"] = window_.findChildren<QObject*>().size();
    return true;
}
void SessionLoad::finish(const QString& error) {
    if (finished_)
        return;
    finished_ = true;
    report_["session_cycles"] = double(cycle_);
    report_["session_ms"] = double(elapsed_.elapsed());
    hooks_.done(error, report_);
}
