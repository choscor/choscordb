#include "design_system/theme_manager.h"
#include "design_system/control_style.h"

#include <QApplication>
#include <QGuiApplication>
#include <QStyleHints>
#include <QWidget>

namespace choscordb::design {
namespace {
Qt::ColorScheme nativeColorScheme(ThemeMode mode) {
    if (mode == ThemeMode::Dark)
        return Qt::ColorScheme::Dark;
    if (mode == ThemeMode::Light)
        return Qt::ColorScheme::Light;
    return Qt::ColorScheme::Unknown;
}
}

ThemeManager::ThemeManager(QObject* parent) : QObject(parent) {
    resolvedTheme_ = resolveTheme();
}

ThemeMode ThemeManager::mode() const {
    return mode_;
}
ResolvedTheme ThemeManager::resolvedTheme() const {
    return resolvedTheme_;
}
bool ThemeManager::forcedContrast() const {
    return forcedContrast_;
}
bool ThemeManager::reducedMotion() const {
    return reducedMotion_;
}

void ThemeManager::setMode(ThemeMode mode) {
    if (mode_ == mode) {
        return;
    }
    mode_ = mode;
    if (application_ != nullptr)
        application_->styleHints()->setColorScheme(nativeColorScheme(mode_));
    refreshTheme();
}

void ThemeManager::setSystemAppearance(ResolvedAppearance appearance) {
    if (systemAppearance_ == appearance) {
        return;
    }
    systemAppearance_ = appearance;
    if (mode_ == ThemeMode::System) {
        refreshTheme();
    }
}

void ThemeManager::setSystemPalette(const QPalette& palette) {
    if (systemPalette_ == palette) {
        return;
    }
    systemPalette_ = palette;
    if (forcedContrast_) {
        refreshTheme();
    }
}

void ThemeManager::setForcedContrast(bool enabled) {
    if (forcedContrast_ == enabled) {
        return;
    }
    forcedContrast_ = enabled;
    refreshTheme();
    emit accessibilityPolicyChanged(forcedContrast_, reducedMotion_);
}

void ThemeManager::setReducedMotion(bool enabled) {
    if (reducedMotion_ == enabled) {
        return;
    }
    reducedMotion_ = enabled;
    refreshTheme();
    emit accessibilityPolicyChanged(forcedContrast_, reducedMotion_);
}

void ThemeManager::applyTo(QApplication& application) const {
    application.setProperty("designTheme", QVariant::fromValue(resolvedTheme_));
    application.setProperty("forcedContrast", resolvedTheme_.forcedContrast);
    application.setPalette(applicationPalette(resolvedTheme_));
    application.setStyleSheet(applicationStyleSheet(resolvedTheme_));
    application.setFont(resolveTypography(TextStyle::Body));
}

void ThemeManager::applyTo(QWidget& topLevelWidget) const {
    topLevelWidget.setProperty("designTheme", QVariant::fromValue(resolvedTheme_));
    topLevelWidget.setProperty("forcedContrast", resolvedTheme_.forcedContrast);
    topLevelWidget.setFont(resolveTypography(TextStyle::Body));
    topLevelWidget.setStyleSheet(applicationStyleSheet(resolvedTheme_));
    topLevelWidget.setPalette(applicationPalette(resolvedTheme_));
}

void ThemeManager::installOn(QApplication* application) {
    application_ = application;
    if (application_ != nullptr &&
        !application_->property("designControlStyleInstalled").toBool()) {
        application_->setStyle(new ControlStyle);
        application_->setProperty("designControlStyleInstalled", true);
    }
    if (application_ != nullptr) {
        application_->styleHints()->setColorScheme(nativeColorScheme(mode_));
        applyTo(*application_);
    }
}

ResolvedTheme ThemeManager::resolveTheme() const {
    const auto appearance =
        mode_ == ThemeMode::System
            ? systemAppearance_
            : (mode_ == ThemeMode::Dark ? ResolvedAppearance::Dark : ResolvedAppearance::Light);
    return {appearance,
            forcedContrast_ ? resolveForcedContrastColors(systemPalette_)
                            : resolveColors(appearance),
            forcedContrast_, reducedMotion_};
}

void ThemeManager::refreshTheme() {
    const auto updated = resolveTheme();
    if (updated == resolvedTheme_) {
        return;
    }
    resolvedTheme_ = updated;
    if (application_ != nullptr) {
        QGuiApplication::setOverrideCursor(Qt::WaitCursor);
        applyTo(*application_);
        QGuiApplication::restoreOverrideCursor();
    }
    emit themeChanged(resolvedTheme_);
}

}
