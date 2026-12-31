#include "app/appearance_controller.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "design_system/theme_manager.h"
#include <QAbstractButton>
#include <QAction>
#include <QDockWidget>
#include <QEvent>
#include <QGuiApplication>
#include <QMainWindow>
#include <QMouseEvent>
#include <QScreen>
#include <QSplitter>
#include <QStackedWidget>
#include <QTimer>
#include <QWindow>
#include <algorithm>
#include <utility>

namespace choscordb {
namespace {
using Event = AppearanceSession::Event;
using bridge_detail::fromRust;
AppearanceLayout defaultLayout() {
    return AppearanceLayout{};
}
design::ThemeMode themeMode(const QString& value) {
    if (value == "dark")
        return design::ThemeMode::Dark;
    if (value == "light")
        return design::ThemeMode::Light;
    return design::ThemeMode::System;
}
QRect fitScreen(QRect requested, const QScreen& screen, const QMargins& frame) {
    const QRect available = screen.availableGeometry().marginsRemoved(frame);
    const QRect desktop = screen.availableVirtualGeometry().marginsRemoved(frame);
    if (requested.width() > available.width() &&
        (requested.left() < desktop.left() || requested.right() > desktop.right())) {
        requested.setWidth(available.width());
        requested.moveLeft(available.left());
    }
    requested.setHeight(std::min(requested.height(), available.height()));
    requested.moveTop(
        std::clamp(requested.top(), available.top(), available.bottom() - requested.height() + 1));
    return requested;
}
}

AppearanceController::AppearanceController(design::ThemeManager* theme, EngineAdapter* adapter,
                                           QMainWindow* window, QDockWidget* navigator,
                                           QSplitter* workspace, SidebarLayout sidebar,
                                           std::shared_ptr<ResultColumnWidths> columnWidths)
    : QObject(window), theme_(theme), adapter_(adapter), window_(window), navigator_(navigator),
      workspace_(workspace), sidebar_(std::move(sidebar)), columnWidths_(std::move(columnWidths)),
      saveTimer_(new QTimer(this)) {
    connect(theme_, &design::ThemeManager::accessibilityPolicyChanged, this,
            &AppearanceController::accessibilityPolicyChanged);
    saveTimer_->setSingleShot(true);
    saveTimer_->setInterval(EngineAdapter::layoutSaveDelayMs());
    connect(saveTimer_, &QTimer::timeout, this, [this] { run(session_.step(Event::SaveLayout)); });
    connect(workspace_, &QSplitter::splitterMoved, this, [this] { scheduleSave(); });
    connect(navigator_, &QDockWidget::visibilityChanged, this, [this] { scheduleSave(); });
    connect(sidebar_.panels, &QStackedWidget::currentChanged, this, [this] { scheduleSave(); });
    navigator_->installEventFilter(this);
    connect(theme_, &design::ThemeManager::themeChanged, this, [this] { scheduleSave(); });
    window_->installEventFilter(this);
    connect(adapter_, &EngineAdapter::appearanceLayoutReady, this,
            [this](quint64 token, bool hasSaved, const AppearanceLayout& value) {
                if (token_ != token)
                    return;
                token_ = 0;
                run(session_.replied(hasSaved), value);
            });
    connect(adapter_, &EngineAdapter::recoveryFailed, this,
            [this](quint64 token, const QString& error) {
                if (token_ != token)
                    return;
                token_ = 0;
                run(session_.failed(error));
            });
    run(session_.step(Event::Load));
}

void AppearanceController::run(const AppearanceSession::Step& step, const AppearanceLayout& reply,
                               const std::optional<AppearanceLayout>& layout) {
    if (step.adopt_reply)
        persisted_ = reply;
    else if (step.adopt_defaults)
        persisted_ = defaultLayout();
    const bool restoresLayout = step.restore == AppearanceSession::Restore::ThemeAndLayout;
    if (restoresLayout)
        defaultSidebar_ = step.adopt_defaults || step.save_finished;
    if (step.restore != AppearanceSession::Restore::Nothing)
        apply(persisted_, restoresLayout);
    if (step.ready_changed)
        emit readyChanged(step.ready);
    if (step.choices_loaded)
        emit resolvedChoicesChanged(persisted_);
    if (step.warning_changed)
        emit warningChanged(fromRust(step.warning));
    if (step.save_finished)
        emit saveFinished(step.saved, fromRust(step.save_message));
    if (step.timer == AppearanceSession::Timer::Start)
        saveTimer_->start();
    else if (step.timer == AppearanceSession::Timer::Stop)
        saveTimer_->stop();
    submit(step.submit, layout);
    if (step.flush == AppearanceSession::Flush::Ready)
        emit flushReady();
    else if (step.flush == AppearanceSession::Flush::Failed)
        emit flushFailed(fromRust(step.flush_error));
}

bool AppearanceController::forcedContrast() const {
    return theme_->forcedContrast();
}

bool AppearanceController::reducedMotion() const {
    return theme_->reducedMotion();
}

AppearanceLayout AppearanceController::current() const {
    auto result = persisted_;
    result.theme = theme_->mode() == design::ThemeMode::Dark    ? QStringLiteral("dark")
                   : theme_->mode() == design::ThemeMode::Light ? QStringLiteral("light")
                                                                : QStringLiteral("system");
    result.navigatorWidth = static_cast<quint32>(
        std::max(navigator_->width(), design::layoutMetrics().minimumNavigatorWidth));
    const auto sizes = workspace_->sizes();
    if (sizes.size() >= 2)
        result.editorResultsSplit =
            AppearanceSession::editorSplit(sizes[0], sizes[1], result.editorResultsSplit);
    result.navigatorVisible = sidebar_.visible->isChecked();
    result.sidebarTab = static_cast<quint8>(sidebar_.panels->currentIndex());
    result.resultColumnWidths = columnWidths_->user;
    result.historyVisible = false;
    const auto geometry = window_->normalGeometry();
    result.x = geometry.x();
    result.y = geometry.y();
    result.width = static_cast<quint32>(
        std::max(geometry.width(), design::layoutMetrics().minimumWorkspaceWidth));
    result.height = static_cast<quint32>(
        std::max(geometry.height(), design::layoutMetrics().minimumWorkspaceHeight));
    result.maximized = window_->isMaximized();
    if (const auto* screen = window_->screen(); screen && !screen->name().isEmpty()) {
        result.hasScreenName = true;
        result.screenName = screen->name();
    }
    return result;
}
bool AppearanceController::preview(const QString& mode) {
    const auto step = session_.preview(mode);
    if (step.accepted)
        theme_->setMode(themeMode(mode));
    run(step);
    return step.accepted;
}
void AppearanceController::cancelPreview() {
    run(session_.step(Event::CancelPreview));
}
void AppearanceController::applyPreview() {
    run(session_.step(Event::ApplyPreview));
}
void AppearanceController::stageReset() {
    const auto step = session_.step(Event::PreviewReset);
    if (step.accepted) {
        theme_->setMode(design::ThemeMode::System);
        emit resolvedChoicesChanged(current());
    }
    run(step);
}
void AppearanceController::reset() {
    run(session_.step(Event::Reset));
}
void AppearanceController::resetLayout() {
    const auto step = session_.step(Event::ResetLayout);
    if (!step.accepted) {
        run(step);
        return;
    }
    auto value = current();
    defaultSidebar_ = true;
    const auto defaults = defaultLayout();
    value.navigatorWidth = defaults.navigatorWidth;
    value.editorResultsSplit = defaults.editorResultsSplit;
    value.historyHeight = defaults.historyHeight;
    value.navigatorVisible = defaults.navigatorVisible;
    value.historyVisible = defaults.historyVisible;
    value.sidebarTab = defaults.sidebarTab;
    value.resultColumnWidths = defaults.resultColumnWidths;
    value.x = defaults.x;
    value.y = defaults.y;
    value.width = defaults.width;
    value.height = defaults.height;
    value.maximized = false;
    value.hasScreenName = false;
    value.screenName.clear();
    apply(value, true);
    run(step, {}, value);
}
void AppearanceController::retry() {
    run(session_.step(Event::Load));
}
void AppearanceController::apply(const AppearanceLayout& value, bool includeLayout) {
    applying_ = true;
    theme_->setMode(themeMode(value.theme));
    if (includeLayout) {
        if (!value.maximized && window_->isMaximized())
            window_->showNormal();
        const QRect requested(value.x, value.y, static_cast<int>(value.width),
                              static_cast<int>(value.height));
        const auto screens = QGuiApplication::screens();
        const auto target =
            std::find_if(screens.cbegin(), screens.cend(), [&](const QScreen* screen) {
                return screen->availableGeometry().intersects(requested);
            });
        if (target != screens.cend()) {
            const auto* handle = window_->windowHandle();
            window_->setGeometry(
                fitScreen(requested, **target, handle ? handle->frameMargins() : QMargins{}));
        }
        sidebar_.visible->setChecked(value.navigatorVisible);
        sidebar_.tabs.at(value.sidebarTab)->click();
        columnWidths_->user = value.resultColumnWidths;
        window_->resizeDocks({navigator_}, {static_cast<int>(value.navigatorWidth)},
                             Qt::Horizontal);

        workspace_->setSizes({static_cast<int>(value.editorResultsSplit),
                              1000 - static_cast<int>(value.editorResultsSplit)});
        if (value.maximized)
            window_->showMaximized();
    }
    applying_ = false;
}
void AppearanceController::stopAutomaticSaves() {
    run(session_.step(Event::Close));
}
void AppearanceController::scheduleSave() {
    if (!applying_)
        run(session_.step(Event::LayoutChanged));
}
void AppearanceController::submit(AppearanceSession::Request request,
                                  const std::optional<AppearanceLayout>& layout) {
    if (request == AppearanceSession::Request::None)
        return;
    token_ = nextRequestToken();
    if (request == AppearanceSession::Request::Load) {
        adapter_->getAppearanceLayout(token_);
    } else if (request == AppearanceSession::Request::Reset) {
        adapter_->resetAppearanceLayout(token_);
    } else {
        auto value = layout.value_or(current());
        if (session_.status().saves_defaults) {
            const auto selectedTheme = value.theme;
            value = defaultLayout();
            value.theme = selectedTheme;
        }
        adapter_->setAppearanceLayout(value, token_);
    }
}
bool AppearanceController::flush() {
    auto step = session_.step(Event::Flush);
    const bool ready = step.flush == AppearanceSession::Flush::Ready;
    if (ready)
        step.flush = AppearanceSession::Flush::Waiting;
    run(step);
    return ready;
}
bool AppearanceController::eventFilter(QObject* watched, QEvent* event) {
    if (defaultSidebar_ && watched == window_ && event->type() == QEvent::MouseButtonPress) {
        const auto* mouse = static_cast<QMouseEvent*>(event);
        const auto dock = navigator_->geometry();
        if (mouse->button() == Qt::LeftButton && mouse->position().y() >= dock.top() &&
            mouse->position().y() <= dock.bottom() && mouse->position().x() >= dock.right() &&
            mouse->position().x() <= dock.right() + design::spacing(design::Spacing::Four))
            defaultSidebar_ = false;
    }
    if (defaultSidebar_ && isReady() && !applying_ && !sidebarResizePending_ &&
        watched == window_ && event->type() == QEvent::Resize) {
        sidebarResizePending_ = true;
        QTimer::singleShot(0, this, [this] {
            sidebarResizePending_ = false;
            if (!defaultSidebar_)
                return;
            const int width = window_->width() <= design::layoutMetrics().narrowWorkspaceWidth
                                  ? design::layoutMetrics().narrowNavigatorWidth
                                  : static_cast<int>(defaultLayout().navigatorWidth);
            const bool wasApplying = applying_;
            applying_ = true;
            window_->resizeDocks({navigator_}, {width}, Qt::Horizontal);
            applying_ = wasApplying;
        });
    }
    if ((watched == navigator_ && event->type() == QEvent::Resize) ||
        (watched == window_ && (event->type() == QEvent::Move || event->type() == QEvent::Resize ||
                                event->type() == QEvent::WindowStateChange)))
        scheduleSave();
    return QObject::eventFilter(watched, event);
}
}
