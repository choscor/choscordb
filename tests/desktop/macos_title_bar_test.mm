#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "design_system/theme_manager.h"
#include "widgets/connection_tree/connection_tree.h"
#import <AppKit/AppKit.h>
#include <QAccessible>
#include <QAction>
#include <QApplication>
#include <QDockWidget>
#include <QEventLoop>
#include <QTemporaryDir>
#include <QTimer>
#include <QWindow>
#include <QtTest>
#include <functional>

static bool contentClearsTitleBar(choscordb::MainWindow& window, NSWindow* native) {
    if (native.styleMask & NSWindowStyleMaskFullSizeContentView)
        return false;
    const int contentTop = window.centralWidget()->mapTo(&window, QPoint(0, 0)).y();
    const auto* navigator = window.findChild<QDockWidget*>("navigator");
    const int navigatorTop = navigator ? navigator->mapTo(&window, QPoint(0, 0)).y() : -1;
    return window.contentsMargins().top() == 0 && contentTop == 0 && navigatorTop == 0;
}

static QRect nativeContentGeometry(NSWindow* native) {
    const NSRect content = [native contentRectForFrameRect:native.frame];
    const CGFloat primaryHeight = NSScreen.screens.firstObject.frame.size.height;
    return QRect(qRound(content.origin.x),
                 qRound(primaryHeight - content.origin.y - content.size.height),
                 qRound(content.size.width), qRound(content.size.height));
}

static bool accessibleFramesMatchScreen(choscordb::MainWindow& window, NSWindow* native) {
    const QRect content = nativeContentGeometry(native);
    if (window.windowHandle()->geometry() != content)
        return false;
    auto* list = window.findChild<choscordb::ConnectionTree*>("savedConnections");
    auto* accessible = list ? QAccessible::queryAccessibleInterface(list) : nullptr;
    if (!accessible)
        return false;
    const QRect onScreen(content.topLeft() + list->mapTo(&window, QPoint(0, 0)), list->size());
    return accessible->rect() == onScreen;
}

static bool waitForNativeState(const std::function<bool()>& ready) {
    QEventLoop loop;
    QTimer poll;
    QTimer deadline;
    deadline.setSingleShot(true);
    QObject::connect(&poll, &QTimer::timeout, &loop, [&] {
        if (ready())
            loop.quit();
    });
    QObject::connect(&deadline, &QTimer::timeout, &loop, &QEventLoop::quit);
    poll.start(10);
    deadline.start(4000);
    bool settled = false;
    do {
        loop.exec();
        settled = ready();
    } while (!settled && deadline.isActive());
    return settled;
}

int main(int argc, char** argv) {
    QApplication app(argc, argv);
    QTemporaryDir storage;
    choscordb::MainWindow window(nullptr, storage.filePath("profiles.sqlite"));
    bool systemAddsMenuIcons = false;
    if (@available(macOS 26.0, *))
        systemAddsMenuIcons = true;
    for (const auto* name : {"aboutChoscorDB", "preferences", "quit"}) {
        const auto* action = window.findChild<QAction*>(name);
        if (!action || action->icon().isNull() == systemAddsMenuIcons) {
            qCritical("%s must have an icon only where macOS adds icons to the other items", name);
            return 1;
        }
    }
    window.show();
    window.activateWindow();
    window.raise();
    if (!QTest::qWaitForWindowActive(&window, 4000)) {
        qCritical("Native title bar test window must be active before transitions");
        return 1;
    }
    app.processEvents();
    NSMenu* applicationMenu = NSApp.mainMenu.itemArray.firstObject.submenu;
    if ([applicationMenu indexOfItemWithTitle:@"Settings…"] < 0) {
        qCritical("The application menu must use the same Settings label as the rest of the app");
        return 1;
    }
    NSWindow* native = [reinterpret_cast<NSView*>(window.winId()) window];
    auto* theme = window.findChild<choscordb::design::ThemeManager*>();
    if (!native || !theme) {
        return 1;
    }
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    if (!appearance || !waitForNativeState([&] { return appearance->canSave(); })) {
        qCritical("Appearance layout must load before the theme and layout checks");
        return 1;
    }
    for (const auto mode :
         {choscordb::design::ThemeMode::Dark, choscordb::design::ThemeMode::Light}) {
        theme->setMode(mode);
        app.processEvents();
        if (native.titleVisibility != NSWindowTitleVisible ||
            ![native.title isEqualToString:@"ChoscorDB"] || !native.titlebarAppearsTransparent ||
            native.titlebarSeparatorStyle != NSTitlebarSeparatorStyleNone) {
            qCritical("Native title must be visible, transparent, and have no content separator");
            return 1;
        }
        if (!contentClearsTitleBar(window, native)) {
            qCritical("Qt content must begin directly below the native title bar");
            return 1;
        }
        NSColor* color = [native.backgroundColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        const QColor expected(mode == choscordb::design::ThemeMode::Dark ? "#030303" : "#fbfbfb");
        if (qAbs(color.redComponent - expected.redF()) > 0.005 ||
            qAbs(color.greenComponent - expected.greenF()) > 0.005 ||
            qAbs(color.blueComponent - expected.blueF()) > 0.005 ||
            !(native.styleMask & NSWindowStyleMaskTitled) ||
            ![native standardWindowButton:NSWindowCloseButton]) {
            qCritical("Native title bar must follow theme and retain native window controls");
            return 1;
        }
    }
    window.resize(980, 640);
    app.processEvents();
    if (!contentClearsTitleBar(window, native)) {
        qCritical("Resized content must begin directly below the native title bar");
        return 1;
    }
    bool entered = false;
    auto* enteredState = &entered;
    bool exited = false;
    auto* exitedState = &exited;
    auto* center = [NSNotificationCenter defaultCenter];
    id enterObserver = [center addObserverForName:NSWindowDidEnterFullScreenNotification
                                           object:native
                                            queue:nil
                                       usingBlock:^(NSNotification*) {
                                         *enteredState = true;
                                       }];
    id exitObserver = [center addObserverForName:NSWindowDidExitFullScreenNotification
                                          object:native
                                           queue:nil
                                      usingBlock:^(NSNotification*) {
                                        *exitedState = true;
                                      }];
    window.showFullScreen();
    const bool fullScreenSafe = waitForNativeState([&] {
        return entered && (native.styleMask & NSWindowStyleMaskFullScreen) &&
               contentClearsTitleBar(window, native);
    });
    bool windowedSafe = false;
    if (fullScreenSafe) {
        window.showNormal();
        windowedSafe = waitForNativeState([&] {
            return exited && !(native.styleMask & NSWindowStyleMaskFullScreen) &&
                   contentClearsTitleBar(window, native);
        });
    }
    [center removeObserver:enterObserver];
    [center removeObserver:exitObserver];
    if (!fullScreenSafe || !windowedSafe) {
        qCritical(
            "Qt content must remain below the native title bar through full-screen "
            "transitions (fullSafe=%d, normalSafe=%d, mask=%lu, margin=%d, entered=%d, exited=%d)",
            fullScreenSafe, windowedSafe, static_cast<unsigned long>(native.styleMask),
            window.contentsMargins().top(), entered, exited);
        return 1;
    }
    QObject::disconnect(appearance, &choscordb::AppearanceController::flushReady, &window, nullptr);
    for (int attempt = 0; attempt < 2; ++attempt) {
        if (!waitForNativeState([&] { return appearance->flush(); })) {
            qCritical("Appearance layout must finish saving before the next layout reset");
            return 1;
        }
        appearance->resetLayout();
        const bool matched =
            waitForNativeState([&] { return accessibleFramesMatchScreen(window, native); });
        if (!matched) {
            const QRect qt = window.windowHandle()->geometry();
            const QRect content = nativeContentGeometry(native);
            qCritical("Qt geometry and accessible frames must match the native window after a "
                      "layout reset (attempt=%d, qt=%d,%d %dx%d, native=%d,%d %dx%d)",
                      attempt, qt.x(), qt.y(), qt.width(), qt.height(), content.x(), content.y(),
                      content.width(), content.height());
            return 1;
        }
    }
    window.windowHandle()->setFlags(window.windowHandle()->flags());
    app.processEvents();
    if (!native.titlebarAppearsTransparent ||
        native.titlebarSeparatorStyle != NSTitlebarSeparatorStyleNone) {
        qCritical("Native title bar must stay transparent with no content separator after Qt "
                  "reapplies window flags");
        return 1;
    }
    return 0;
}
