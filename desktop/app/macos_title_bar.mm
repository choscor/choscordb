#include "app/main_window.h"
#include "design_system/theme_manager.h"
#import <AppKit/AppKit.h>
#include <QApplication>
#include <QShowEvent>
#include <QTranslator>

namespace choscordb {
namespace {
class ApplicationMenuNames final : public QTranslator {
  public:
    using QTranslator::QTranslator;
    bool isEmpty() const override { return false; }
    QString translate(const char* context, const char* source, const char*, int) const override {
        const bool settings = qstrcmp(context, "MAC_APPLICATION_MENU") == 0 &&
                              QByteArrayView(source).startsWith("Preferences");
        return settings ? MainWindow::tr("Settings…") : QString();
    }
};
}

void MainWindow::showEvent(QShowEvent* event) {
    QMainWindow::showEvent(event);
    updateNativeTitleBar();
}

void MainWindow::keepOneFullScreenItem() {
    [[NSUserDefaults standardUserDefaults] registerDefaults:@{
        @"NSFullScreenMenuItemEverywhere" : @NO
    }];
}

void MainWindow::nameSettingsItem() {
    [[maybe_unused]] static const bool installed =
        QCoreApplication::installTranslator(new ApplicationMenuNames(qApp));
}

QIcon MainWindow::applicationMenuIcon(const QString& symbol) {
    if (@available(macOS 26.0, *))
        return QIcon::fromTheme(symbol);
    return {};
}

void MainWindow::updateNativeTitleBar() {
    if (QApplication::platformName() != QStringLiteral("cocoa") ||
        !testAttribute(Qt::WA_WState_Created)) {
        return;
    }
    NSWindow* window = [reinterpret_cast<NSView*>(winId()) window];
    if (!window) {
        return;
    }
    const auto color = theme_->resolvedTheme().colors.canvas;
    window.styleMask &= ~NSWindowStyleMaskFullSizeContentView;
    window.titleVisibility = NSWindowTitleVisible;
    window.titlebarAppearsTransparent = YES;
    window.titlebarSeparatorStyle = NSTitlebarSeparatorStyleNone;
    window.backgroundColor = [NSColor colorWithSRGBRed:color.redF()
                                                 green:color.greenF()
                                                  blue:color.blueF()
                                                 alpha:1.0];
    window.appearance = [NSAppearance
        appearanceNamed:theme_->resolvedTheme().appearance == design::ResolvedAppearance::Dark
                            ? NSAppearanceNameDarkAqua
                            : NSAppearanceNameAqua];
}

}
