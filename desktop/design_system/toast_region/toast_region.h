#pragma once
#include "design_system/icons.h"

#include <QLabel>
#include <QPointer>
#include <deque>
#include <functional>
#include <optional>
#include <vector>
class QTimer;
class QDialog;
namespace choscordb::design {
class Button;
class Spinner;
}
class QProgressBar;
class QVariantAnimation;
namespace choscordb {
enum class ToastVariant { Success, Warning, Danger };
struct ToastAction {
    QString text;
    std::function<void()> run;
};
class ToastRegion final : public QLabel {
    Q_OBJECT
  public:
    explicit ToastRegion(QWidget* parent = nullptr);
    void attachTo(QWidget* host);
    void showToast(const QString& title, const QString& body, ToastVariant variant,
                   int durationMs = 10000);
    void showToast(const QString& title, const QString& body, ToastVariant variant,
                   const ToastAction& action, int durationMs = 10000);
    void withdrawToast(const QString& title, const QString& body);
    void showPinnedToast(const QString& title, const QString& body, ToastVariant variant);
    void showReplacingToast(const QString& title, const QString& body, ToastVariant variant);
    void clearReplacingToast(const QString& body);
    void clearPinnedToast();
    void showProgress(const QString& title, const QString& detail = {});
    void clearProgress(const QString& title);
    void clearNotice();

  protected:
    bool event(QEvent* event) override;
    void changeEvent(QEvent* event) override;
    void resizeEvent(QResizeEvent* event) override;
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    [[nodiscard]] static int leadingInset();
    void applyCardMargins(int bottomExtra);
    struct Notice {
        QString title;
        QString detail;
        ToastVariant variant = ToastVariant::Success;
        int durationMs = 0;
        bool progress = false;
        int count = 0;
        ToastAction action{};
    };
    void renderNotice(const Notice& notice);
    [[nodiscard]] Notice replacingNotice() const;
    [[nodiscard]] bool givesWay() const;
    [[nodiscard]] bool coveredByProblem();
    void refreshReplacingNotice();
    void display(const QString& text);
    void renderToast(const QString& title, const QString& body, ToastVariant variant,
                     int durationMs, const ToastAction& action = {});
    void applyVariantColors();
    void refreshColors();
    void renderProgress(const QString& title, const QString& detail);
    void clearContent();
    void clearVisibleNotice();
    void showNextNotice();
    void updateReadingPause();
    [[nodiscard]] int actionSpace() const;
    void runAction();
    void startReadingTimer(int durationMs);
    void dismissNotice();
    void placeOverlay();
    void placeActions();
    void stackOver(const QDialog* dialog);
    void openDetails();
    QPointer<QWidget> overlayHost_;
    QTimer* timer_;
    QLabel* icon_ = nullptr;
    design::Spinner* spinner_ = nullptr;
    design::Button* dismiss_ = nullptr;
    design::Button* action_ = nullptr;
    design::Button* details_ = nullptr;
    QPointer<QDialog> detailsDialog_;
    QPointer<QDialog> avoidedDialog_;
    QPointer<QDialog> noticeDialog_;
    QString fullTitle_;
    QColor titleColor_;
    QString fullBody_;
    QString fullContent_;
    QColor bodyColor_;
    QProgressBar* progress_ = nullptr;
    QVariantAnimation* fade_;
    bool dismissing_ = false;
    bool pinned_ = false;
    std::optional<Notice> currentNotice_;
    std::deque<Notice> queuedNotices_;
    std::vector<Notice> replacingNotices_;
    int readingTimeLeft_ = 0;
    bool hovered_ = false;
};
ToastRegion* windowToast(QWidget* context);
ToastRegion* progressToast(QWidget* host);
void clearProgressToast(QWidget* host);
}
