#include "screens/screen_stage.h"

#include "app/appearance_controller.h"
#include "app/object_explorer.h"
#include "app/query_workspace.h"
#include "bridge/diagnostics_service.h"
#include "bridge/engine_adapter.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/history_row/history_row.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "design_system/spinner/spinner.h"
#include "design_system/theme_manager.h"
#include "main_window_ready.h"
#include "screen_state_checks.h"
#include "widgets/connection_tree/connection_tree.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAction>
#include <QApplication>
#include <QDialog>
#include <QDir>
#include <QLabel>
#include <QListWidget>
#include <QPainter>
#include <QPushButton>
#include <QSignalSpy>
#include <QTabWidget>
#include <QTableView>
#include <QtTest>
#include <utility>

namespace choscordb::test {
namespace {
constexpr int steadyPictures = 5;
constexpr auto schemaSql =
    "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT UNIQUE, "
    "plan TEXT NOT NULL, created_at DATE, total_spent NUMERIC);\n"
    "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER NOT NULL REFERENCES "
    "customers(id), status TEXT NOT NULL DEFAULT 'open', placed_at DATE);\n"
    "CREATE INDEX orders_by_status ON orders(status, placed_at);\n"
    "CREATE VIEW open_orders AS SELECT id, customer_id FROM orders WHERE status = 'open';\n"
    "INSERT INTO customers VALUES "
    "(1,'Olivia Rhye','olivia@acme.test','Pro','2026-09-12',128.00),"
    "(2,'Phoenix Baker','phoenix@acme.test','Team','2026-09-12',249.00),"
    "(3,'Lana Steiner','lana@acme.test','Pro','2026-09-11',128.00),"
    "(4,'Demi Wilkinson','demi@acme.test','Starter','2026-09-11',0.00),"
    "(5,'Nguyễn Thị Lựu','luu@acme.test','Team','2026-09-10',NULL);\n"
    "INSERT INTO orders VALUES (1,1,'open','2026-10-01'),(2,1,'paid','2026-10-02'),"
    "(3,3,'open','2026-10-02')";
}

bool waitUntil(const std::function<bool()>& ready) {
    return QTest::qWaitFor(ready, 10'000);
}

ScreenStage::ScreenStage(const QString& theme, QSize size)
    : theme_(theme), size_(size), previousDirectory_(QDir::currentPath()) {}

ScreenStage::~ScreenStage() {
    closeDialog();
    if (window_)
        for (auto* editor : window_->findChildren<SqlEditor*>())
            editor->setModified(false);
    window_.reset();
    QDir::setCurrent(previousDirectory_);
}

QueryWorkspace& ScreenStage::workspace() {
    return *window_->findChild<QueryWorkspace*>();
}

SqlEditor* ScreenStage::editor() {
    return qobject_cast<SqlEditor*>(window_->findChild<QTabWidget*>("editorTabs")->currentWidget());
}

ObjectExplorer* ScreenStage::explorer() {
    const auto views = window_->findChildren<ObjectExplorer*>();
    const auto shown = std::ranges::find_if(views, [](auto* view) { return view->isVisible(); });
    return shown == views.end() ? nullptr : *shown;
}

QWidget& ScreenStage::surface() {
    return dialog_ ? static_cast<QWidget&>(*dialog_) : *window_;
}

QString ScreenStage::applyTheme() {
    window_->findChild<design::ThemeManager*>()->setReducedMotion(true);
    auto* appearance = window_->findChild<AppearanceController*>();
    QSignalSpy saved(appearance, &AppearanceController::saveFinished);
    if (!appearance->preview(theme_))
        return "The theme is not available: " + theme_;
    appearance->applyPreview();
    if (!waitUntil([&saved] { return !saved.isEmpty(); }) || !saved.first().first().toBool())
        return "The theme was not saved";
    return {};
}

QString ScreenStage::saveProfiles() {
    SavedProfile profile;
    profile.id = "commerce";
    profile.name = "Commerce";
    profile.path = "commerce.sqlite";
    workspace().adapter()->saveProfile(profile, 701);
    profile.id = "analytics";
    profile.name = "Analytics staging";
    profile.path = "analytics.sqlite";
    workspace().adapter()->saveProfile(profile, 702);
    auto* profiles = window_->findChild<ConnectionTree*>("savedConnections");
    if (!waitUntil([profiles] { return profiles->count() == 2; }))
        return "The saved connections did not appear";
    return {};
}

QString ScreenStage::prepare() {
    if (!directory_.isValid() || !QDir::setCurrent(directory_.path()))
        return "The temporary folder is not available";
    QApplication::setCursorFlashTime(0);
    diagnostics_ =
        std::make_unique<DiagnosticsService>(directory_.filePath("diagnostics"), "1.0.0");
    window_ = std::make_unique<MainWindow>(nullptr, directory_.filePath("settings.sqlite"),
                                           diagnostics_.get());
    window_->resize(size_);
    window_->show();
    window_->activateWindow();
    if (!waitUntil([this] { return mainWindowReady(*window_); }))
        return "The window did not become ready";
    if (auto error = applyTheme(); !error.isEmpty())
        return error;
    window_->resize(size_);
    if (auto error = saveProfiles(); !error.isEmpty())
        return error;
    QSignalSpy connected(&workspace(), &QueryWorkspace::connectionReady);
    auto* profiles = window_->findChild<ConnectionTree*>("savedConnections");
    QTreeWidgetItem* commerce = nullptr;
    for (int row = 0; row < profiles->count(); ++row)
        if (profiles->connectionItem(row)->data(0, Qt::UserRole).value<SavedProfile>().id ==
            "commerce")
            commerce = profiles->connectionItem(row);
    if (!commerce)
        return "The saved connection is missing";
    QTest::mouseClick(profiles->viewport(), Qt::LeftButton, Qt::NoModifier,
                      profiles->visualItemRect(commerce).center());
    if (!waitUntil([&connected] { return !connected.isEmpty(); }))
        return "The connection did not open";
    connection_ = connected.first().first().toULongLong();
    window_->openConnectionQuery(connection_);
    for (const auto& statement : QString(schemaSql).split(";\n"))
        if (auto error = runSql(statement); !error.isEmpty())
            return error;
    return {};
}

QString ScreenStage::runSql(const QString& sql) {
    auto* document = editor();
    if (!document)
        return "No SQL tab is open";
    auto* run = window_->findChild<QAction*>("runStatement");
    if (!waitUntil([run] { return run->isEnabled(); }))
        return "The Run command is not available";
    document->setText(sql);
    document->SendScintilla(QsciScintilla::SCI_GOTOPOS, 0);
    run->trigger();
    const auto ended = [this] {
        const auto state = workspace().executionState();
        return queryCompleted(state) || state == QueryState::Failed;
    };
    if (!waitUntil([&ended, run] { return ended() && run->isEnabled(); }))
        return "The query did not end: " + sql;
    return {};
}

QString ScreenStage::openTable(int pane) {
    emit window_->objectContextSelected(connection_, R"(["main","orders"])", "main.orders",
                                        "table");
    auto* object = explorer();
    if (!object)
        return "The table view did not open";
    const auto loaded = [object] { return !object->operationInFlight(); };
    if (!waitUntil(loaded))
        return "The table did not load";
    object->selectPane(pane);
    if (!waitUntil(loaded) || object->paneIndex() != pane)
        return "The table view did not load";
    return {};
}

QString ScreenStage::trigger(const QString& name) {
    auto* action = window_->findChild<QAction*>(name);
    if (!action)
        return "The command is missing: " + name;
    if (!action->isEnabled())
        return "The command is disabled: " + name;
    action->trigger();
    return {};
}

QString ScreenStage::showDialog(QDialog* dialog) {
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    if (!dialog->isVisible())
        dialog->open();
    if (!waitUntil([dialog] { return dialog->isVisible(); }))
        return "The dialog did not open";
    dialog_ = dialog;
    return {};
}

QString ScreenStage::adoptDialog() {
    if (!waitUntil([this] {
            auto* active = design::DialogPresentation::activeDialog(window_.get());
            return active && active != dialog_ && active->isVisible();
        }))
        return "No dialog opened";
    dialog_ = design::DialogPresentation::activeDialog(window_.get());
    return {};
}

QString ScreenStage::press(const QString& name) {
    auto* button = surface().findChild<QAbstractButton*>(name);
    if (!button)
        return "The button is missing: " + name;
    if (!waitUntil([button] { return button->isEnabled(); }))
        return "The button is disabled: " + name;
    button->click();
    return {};
}

void ScreenStage::closeDialog() {
    if (!dialog_)
        return;
    const QPointer<QDialog> closing = dialog_;
    dialog_.clear();
    closing->done(QDialog::Rejected);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
}

void ScreenStage::settle() {
    QCoreApplication::sendPostedEvents();
    QCoreApplication::processEvents();
    QCoreApplication::sendPostedEvents(nullptr, QEvent::LayoutRequest);
    QCoreApplication::processEvents();
}

void ScreenStage::fixTimes() {
    using design::RecentHistoryRowDelegate;
    for (auto* list : window_->findChildren<QListWidget*>())
        for (int row = 0; row < list->count(); ++row)
            if (auto* item = list->item(row);
                item->data(RecentHistoryRowDelegate::WhenRole).isValid())
                item->setData(RecentHistoryRowDelegate::WhenRole, "2026-10-02 09:30");
    static const QRegularExpression when(R"(\d{4}-\d{2}-\d{2} \d{2}:\d{2})");
    if (auto* search = qobject_cast<design::QuickSearchDialog*>(dialog_)) {
        auto rows = search->results();
        bool changed = false;
        for (auto& row : rows) {
            const auto context = row.context;
            row.context.replace(when, "2026-10-02 09:30");
            changed = changed || row.context != context;
        }
        if (changed)
            search->setResults(rows);
    }
    static const QRegularExpression elapsed(R"(\b\d+(?:\.\d+)? (ms|s)\b)");
    for (auto* label : window_->findChildren<QLabel*>())
        if (label->text().contains(elapsed))
            label->setText(label->text().replace(elapsed, "1 ms"));
}

QImage ScreenStage::picture() {
    QImage image;
    int same = 0;
    const bool still = waitUntil([this, &image, &same] {
        settle();
        fixTimes();
        const auto spinners = surface().findChildren<design::Spinner*>();
        if (std::ranges::any_of(spinners, &QWidget::isVisible))
            return false;
        const auto shown = surface().grab();
        QImage next(shown.size(), QImage::Format_RGB32);
        next.setDevicePixelRatio(shown.devicePixelRatio());
        next.fill(QColor(128, 128, 128));
        QPainter(&next).drawPixmap(0, 0, shown);
        same = next == image ? same + 1 : 0;
        image = std::move(next);
        return same == steadyPictures;
    });
    return still ? image : QImage();
}
}
