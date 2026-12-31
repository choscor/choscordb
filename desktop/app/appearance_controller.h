#pragma once
#include "app/result_column_widths.h"
#include "bridge/appearance_session.h"
#include "bridge/engine_adapter.h"
#include <QList>
#include <QObject>
#include <memory>
#include <optional>

class QAbstractButton;
class QAction;
class QDockWidget;
class QMainWindow;
class QStackedWidget;
class QSplitter;
class QTimer;

namespace choscordb {
namespace design {
class ThemeManager;
}
struct SidebarLayout {
    QAction* visible = nullptr;
    QStackedWidget* panels = nullptr;
    QList<QAbstractButton*> tabs;
};
class AppearanceController final : public QObject {
    Q_OBJECT
  public:
    AppearanceController(design::ThemeManager* theme, EngineAdapter* adapter, QMainWindow* window,
                         QDockWidget* navigator, QSplitter* workspace, SidebarLayout sidebar,
                         std::shared_ptr<ResultColumnWidths> columnWidths);
    [[nodiscard]] AppearanceLayout persisted() const { return persisted_; }
    [[nodiscard]] AppearanceLayout current() const;
    [[nodiscard]] bool isReady() const { return session_.status().loaded; }
    [[nodiscard]] bool canSave() const { return session_.status().can_save; }
    [[nodiscard]] QString currentWarning() const {
        return bridge_detail::fromRust(session_.status().warning);
    }
    [[nodiscard]] bool forcedContrast() const;
    [[nodiscard]] bool reducedMotion() const;
    [[nodiscard]] bool preview(const QString& theme);
    void cancelPreview();
    void applyPreview();
    void reset();
    void stageReset();
    void resetLayout();
    void retry();
    [[nodiscard]] bool flush();
    void scheduleSave();
    void stopAutomaticSaves();
  signals:
    void warningChanged(const QString& warning);
    void saveFinished(bool success, const QString& message);
    void readyChanged(bool ready);
    void resolvedChoicesChanged(const choscordb::AppearanceLayout& appearance);
    void accessibilityPolicyChanged(bool forcedContrast, bool reducedMotion);
    void flushReady();
    void flushFailed(const QString& message);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    void apply(const AppearanceLayout& value, bool includeLayout);
    void run(const AppearanceSession::Step& step, const AppearanceLayout& reply = {},
             const std::optional<AppearanceLayout>& layout = std::nullopt);
    void submit(AppearanceSession::Request request, const std::optional<AppearanceLayout>& layout);
    design::ThemeManager* theme_;
    EngineAdapter* adapter_;
    QMainWindow* window_;
    QDockWidget* navigator_;
    QSplitter* workspace_;
    SidebarLayout sidebar_;
    std::shared_ptr<ResultColumnWidths> columnWidths_;
    QTimer* saveTimer_;
    AppearanceLayout persisted_;
    AppearanceSession session_;
    quint64 token_ = 0;
    bool applying_ = false;
    bool defaultSidebar_ = false;
    bool sidebarResizePending_ = false;
};
}
