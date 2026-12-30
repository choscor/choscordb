#include <arm_acle.h>

#include "app/main_window.h"
#include "app/updater.h"
#include <QAction>
#include <QMenu>
#include <QMenuBar>
#include <QPointer>
#include <QStandardPaths>
#include <QTimer>
#import <Sparkle/Sparkle.h>

@interface ChoscorUpdaterDelegate : NSObject <SPUUpdaterDelegate> {
  @public
    QPointer<choscordb::MainWindow> window;
    QPointer<QAction> checkAction;
}
- (void)retryInstall;
@property(nonatomic, strong) SPUStandardUpdaterController* controller;
@property(nonatomic, copy) void (^installHandler)(void);
@end

@implementation ChoscorUpdaterDelegate
- (void)observeValueForKeyPath:(NSString*)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id>*)change
                       context:(void*)context {
    if ([keyPath isEqualToString:@"canCheckForUpdates"]) {
        if (checkAction)
            checkAction->setEnabled(self.installHandler != nil ||
                                    self.controller.updater.canCheckForUpdates);
    } else {
        [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
    }
}
- (BOOL)updater:(SPUUpdater*)updater
    shouldPostponeRelaunchForUpdate:(SUAppcastItem*)item
                 untilInvokingBlock:(void (^)(void))installHandler {
    (void)updater;
    (void)item;
    self.installHandler = installHandler;
    if (checkAction)
        checkAction->setEnabled(true);
    QTimer::singleShot(0, window, [self] { [self retryInstall]; });
    return YES;
}
- (void)retryInstall {
    if (!window || !self.installHandler)
        return;
    window->requestUpdateRestart([self] {
        auto handler = self.installHandler;
        self.installHandler = nil;
        if (checkAction)
            checkAction->setEnabled(self.controller.updater.canCheckForUpdates);
        if (handler)
            handler();
    });
}
- (void)dealloc {
    [self.controller.updater removeObserver:self forKeyPath:@"canCheckForUpdates"];
}
@end

namespace choscordb {
namespace {
class NativeUpdater final : public QObject {
  public:
    explicit NativeUpdater(MainWindow& window) : QObject(&window) {
        auto* menu = window.findChild<QMenu*>(QStringLiteral("helpMenu"));
        auto* anchor = window.findChild<QAction*>(QStringLiteral("exportDiagnostics"));
        Q_ASSERT(menu && anchor);
        auto* check = new QAction(tr("Check for updates…"), menu);
        menu->insertAction(anchor, check);
        menu->insertSeparator(anchor);
        check->setObjectName("checkForUpdates");
        check->setMenuRole(QAction::ApplicationSpecificRole);
        check->setIcon(MainWindow::applicationMenuIcon("arrow.triangle.2.circlepath"));
        check->setEnabled(false);
        delegate_ = [[ChoscorUpdaterDelegate alloc] init];
        delegate_->window = &window;
        delegate_->checkAction = check;
        delegate_.controller =
            [[SPUStandardUpdaterController alloc] initWithStartingUpdater:NO
                                                          updaterDelegate:delegate_
                                                       userDriverDelegate:nil];
        [delegate_.controller.updater
            addObserver:delegate_
             forKeyPath:@"canCheckForUpdates"
                options:(NSKeyValueObservingOptionInitial | NSKeyValueObservingOptionNew)
                context:nullptr];
        connect(check, &QAction::triggered, this, [this] {
            if (delegate_.installHandler)
                [delegate_ retryInstall];
            else
                [delegate_.controller checkForUpdates:nil];
        });
        [delegate_.controller startUpdater];
    }

  private:
    ChoscorUpdaterDelegate* delegate_;
};
}
void installNativeUpdater(MainWindow& window, bool isolated) {
    if (!isolated && !QStandardPaths::isTestModeEnabled() &&
        qEnvironmentVariable("QT_QPA_PLATFORM") != "offscreen")
        new NativeUpdater(window);
}
}
