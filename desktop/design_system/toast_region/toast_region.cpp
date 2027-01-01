#include "design_system/toast_region/toast_region.h"
#include "design_system/button/button.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/text_details_dialog.h"
#include "design_system/icons.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/spinner/spinner.h"
#include "design_system/status_line/status_line.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include <QAccessible>
#include <QDialog>
#include <QEvent>
#include <QHBoxLayout>
#include <QProgressBar>
#include <QPushButton>
#include <QStyle>
#include <QTimer>
#include <QVBoxLayout>
#include <QVariantAnimation>
#include <algorithm>
#include <limits>
#include <utility>
namespace choscordb {
namespace {
QString cardContent(const QString& title, const QString& body, const QColor& titleColor,
                    const design::Colors& colors) {
    auto heading = QStringLiteral("<span style=\"font-weight:500;color:%1\">%2</span>")
                       .arg(titleColor.name(), title.toHtmlEscaped());
    if (body.isEmpty())
        return heading;
    const auto description =
        design::composite(design::withOpacity(colors.textDefault, 0.7), colors.base);
    return heading + QStringLiteral("<br/><span style=\"color:%1\">%2</span>")
                         .arg(description.name(), body.toHtmlEscaped());
}
design::Button* createCardButton(const QString& text, const char* name, QWidget* card) {
    auto* button = new design::Button(text, card);
    button->setObjectName(name);
    button->setFocusPolicy(Qt::TabFocus);
    button->setVariant(design::ButtonVariant::Outline);
    button->setButtonSize(design::ButtonSize::Small);
    button->installEventFilter(card);
    button->hide();
    return button;
}
}
ToastRegion::ToastRegion(QWidget* parent)
    : QLabel(parent), timer_(new QTimer(this)), fade_(new QVariantAnimation(this)) {
    setObjectName("toastRegion");
    setProperty("designSurface", "banner");
    setAccessibleName(tr("Notifications"));
    setTextFormat(Qt::PlainText);
    setWordWrap(true);
    setIndent(0);
    setAlignment(Qt::AlignLeft | Qt::AlignTop);
    icon_ = new QLabel(this);
    icon_->setObjectName("toastIcon");
    icon_->setFixedSize(design::dimension(design::Dimension::Icon),
                        design::dimension(design::Dimension::Icon));
    icon_->hide();
    spinner_ = new design::Spinner(this);
    spinner_->setObjectName("toastSpinner");
    spinner_->setAccessibleName(tr("In progress"));
    spinner_->hide();
    dismiss_ = design::createDismissButton(tr("Dismiss notification"), this);
    dismiss_->setObjectName("toastDismiss");
    dismiss_->setFocusPolicy(Qt::TabFocus);
    dismiss_->installEventFilter(this);
    dismiss_->setFixedSize(dismiss_->sizeHint());
    connect(dismiss_, &QPushButton::clicked, this, &ToastRegion::dismissNotice);
    action_ = createCardButton({}, "toastAction", this);
    connect(action_, &QPushButton::clicked, this, &ToastRegion::runAction);
    applyCardMargins(0);
    details_ = createCardButton(tr("Details…"), "toastDetails", this);
    details_->setAccessibleName(tr("Read full notification details"));
    connect(details_, &QPushButton::clicked, this, &ToastRegion::openDetails);
    timer_->setSingleShot(true);
    connect(timer_, &QTimer::timeout, this, &ToastRegion::clearNotice);
    design::detail::applyPopoverShadow(this);
    fade_->setEasingCurve(design::motionSpec(design::Motion::Popup).easing);
    connect(fade_, &QVariantAnimation::valueChanged, this, [this](const QVariant& value) {
        design::detail::setPopoverOpacity(*this, value.toReal());
    });
    connect(fade_, &QVariantAnimation::finished, this, [this] {
        design::detail::setPopoverOpacity(*this, fade_->endValue().toReal());
        if (dismissing_) {
            clearContent();
            hide();
        }
    });
    progress_ = new QProgressBar(this);
    progress_->setObjectName("toastProgress");
    progress_->setRange(0, 0);
    progress_->setTextVisible(false);
    progress_->hide();
    hide();
}
int ToastRegion::leadingInset() {
    return design::spacing(design::Spacing::Four) + design::dimension(design::Dimension::Icon) +
           design::spacing(design::Spacing::Two);
}
void ToastRegion::applyCardMargins(int bottomExtra) {
    const int inset = design::spacing(design::Spacing::Four);
    const int edge = design::spacing(design::Spacing::Two);
    setContentsMargins(leadingInset(), inset, edge + dismiss_->width() + edge,
                       inset + bottomExtra + actionSpace());
}
void ToastRegion::applyVariantColors() {
    const auto& colors = design::resolvedThemeForWidget(*this).colors;
    const auto variant = property("variant").toString();
    bodyColor_ = colors.textDefault;
    if (variant == QLatin1String("progress")) {
        titleColor_ = colors.textDefault;
        return;
    }
    const bool success = variant == QLatin1String("success");
    const bool warning = variant == QLatin1String("warning");
    titleColor_ = success ? colors.textSuccess : warning ? colors.textWarning : colors.textDanger;
    const int size = design::dimension(design::Dimension::Icon);
    icon_->setPixmap(design::themedIcon(success   ? design::Icon::CheckCircle
                                        : warning ? design::Icon::Warning
                                                  : design::Icon::Error,
                                        titleColor_, size)
                         .pixmap(QSize(size, size)));
}
void ToastRegion::refreshColors() {
    const auto& colors = design::resolvedThemeForWidget(*this).colors;
    if (fullContent_.isEmpty() || bodyColor_ == colors.textDefault)
        return;
    applyVariantColors();
    fullContent_ = cardContent(fullTitle_, fullBody_, titleColor_, colors);
    setText(fullContent_);
    placeOverlay();
}
void ToastRegion::changeEvent(QEvent* event) {
    QLabel::changeEvent(event);
    if (event->type() == QEvent::PaletteChange || event->type() == QEvent::StyleChange)
        refreshColors();
}
void ToastRegion::resizeEvent(QResizeEvent* event) {
    QLabel::resizeEvent(event);
    const int inset = design::spacing(design::Spacing::Four);
    const int edge = design::spacing(design::Spacing::Two);
    dismiss_->move(qMax(0, width() - dismiss_->width() - edge), edge);
    icon_->move(inset, inset + design::spacing(design::Spacing::Half));
    spinner_->move(icon_->pos());
    placeActions();
}
void ToastRegion::placeActions() {
    const int bottom = height() - design::spacing(design::Spacing::Four);
    action_->move(contentsRect().left(), qMax(0, bottom - action_->height()));
    details_->move(contentsRect().left(), qMax(0, bottom - actionSpace() - details_->height()));
}
void ToastRegion::attachTo(QWidget* host) {
    if (!host)
        return;
    if (overlayHost_)
        overlayHost_->removeEventFilter(this);
    const bool visible = isVisible();
    setParent(host);
    overlayHost_ = host;
    host->installEventFilter(this);
    placeOverlay();
    if (visible)
        show();
}
bool ToastRegion::event(QEvent* event) {
    if (event->type() == QEvent::Enter)
        hovered_ = true;
    else if (event->type() == QEvent::Leave)
        hovered_ = false;
    const bool result = QLabel::event(event);
    if (event->type() == QEvent::Enter || event->type() == QEvent::Leave ||
        event->type() == QEvent::Show || event->type() == QEvent::Hide)
        updateReadingPause();
    return result;
}
void ToastRegion::startReadingTimer(int durationMs) {
    timer_->stop();
    readingTimeLeft_ = qMax(0, durationMs);
    timer_->setInterval(readingTimeLeft_);
    updateReadingPause();
}
void ToastRegion::updateReadingPause() {
    const bool paused = hovered_ || dismiss_->hasFocus() || details_->hasFocus() ||
                        action_->hasFocus() || (detailsDialog_ && detailsDialog_->isVisible()) ||
                        !isVisible();
    if (paused && timer_->isActive()) {
        readingTimeLeft_ = qMax(1, timer_->remainingTime());
        timer_->stop();
    } else if (!paused && readingTimeLeft_ > 0 && !timer_->isActive()) {
        timer_->start(readingTimeLeft_);
    }
}
bool ToastRegion::eventFilter(QObject* watched, QEvent* event) {
    if ((watched == dismiss_ || watched == details_ || watched == action_) &&
        (event->type() == QEvent::FocusIn || event->type() == QEvent::FocusOut))
        QTimer::singleShot(0, this, &ToastRegion::updateReadingPause);
    if ((watched == overlayHost_ && event->type() == QEvent::Resize) ||
        (watched == avoidedDialog_ && event->type() == QEvent::Hide))
        placeOverlay();
    return QLabel::eventFilter(watched, event);
}
void ToastRegion::placeOverlay() {
    if (!overlayHost_)
        return;
    const auto inset = design::spacing(design::Spacing::Eight);
    const int width = qMin(design::dimension(design::Dimension::ToastWidth),
                           qMax(1, overlayHost_->width() - 2 * inset));
    const int heightLimit = qMax(1, overlayHost_->height() - 2 * inset);
    setFixedWidth(width);
    setMinimumHeight(0);
    setMaximumHeight(QWIDGETSIZE_MAX);
    details_->hide();
    applyCardMargins(0);
    setText(fullContent_);
    const bool progressVisible = !progress_->isHidden();
    const int progressSpace = progressVisible ? design::spacing(design::Spacing::Eight) : 0;
    const auto measuredHeight = [this, progressSpace, progressVisible] {
        const auto textHeight =
            qMax(sizeHint().height(), heightForWidth(this->width())) + progressSpace;
        return progressVisible
                   ? qMax(textHeight, design::dimension(design::Dimension::ToastProgress))
                   : textHeight;
    };
    if (measuredHeight() > heightLimit) {
        details_->adjustSize();
        details_->show();
        applyCardMargins(details_->height() + design::spacing(design::Spacing::Two));
        auto title = fullTitle_;
        auto body = fullBody_;
        const auto& colors = design::resolvedThemeForWidget(*this).colors;
        const auto titleColor = titleColor_;
        const auto content = [&colors, &titleColor](const QString& title, const QString& body) {
            return cardContent(title, body, titleColor, colors);
        };
        setText(content(title, {}));
        if (measuredHeight() > heightLimit) {
            title = tr("Notification");
            body = fullTitle_ + QStringLiteral("\n") + fullBody_;
        }
        const auto prefix = [&body](qsizetype length) {
            if (length > 0 && length < body.size() && body.at(length - 1).isHighSurrogate())
                --length;
            return body.left(length) + QStringLiteral("…");
        };
        qsizetype low = 0;
        qsizetype high = body.size();
        while (low < high) {
            const auto middle = low + (high - low + 1) / 2;
            setText(content(title, prefix(middle)));
            if (measuredHeight() <= heightLimit)
                low = middle;
            else
                high = middle - 1;
        }
        setText(content(title, prefix(low)));
    }
    setFixedHeight(qMin(heightLimit, measuredHeight()));
    if (progressVisible) {
        const auto spacing = design::spacing(design::Spacing::Four);
        const auto progressHeight = design::spacing(design::Spacing::Two);
        const int detailsSpace = details_->isHidden() ? 0 : details_->height() + spacing;
        progress_->setGeometry(spacing, qMax(0, height() - spacing - progressHeight - detailsSpace),
                               qMax(1, this->width() - 2 * spacing), progressHeight);
    }
    placeActions();
    QRect card(qMax(0, overlayHost_->width() - this->width() - inset),
               qMax(0, overlayHost_->height() - this->height() - inset), this->width(),
               this->height());
    QList<QWidget*> obstacles;
    for (auto* line : overlayHost_->findChildren<design::StatusLine*>())
        obstacles.append(line);
    auto* dialog = design::DialogPresentation::activeDialog(overlayHost_);
    if (dialog)
        obstacles.append(dialog->findChildren<QWidget*>("dialogSectionsFooter"));
    if (avoidedDialog_ != dialog) {
        if (avoidedDialog_)
            avoidedDialog_->removeEventFilter(this);
        avoidedDialog_ = dialog;
        if (dialog)
            dialog->installEventFilter(this);
    }
    for (bool moved = true; moved && card.top() > 0;) {
        moved = false;
        for (const auto* obstacle : obstacles) {
            if (!obstacle->isVisibleTo(overlayHost_))
                continue;
            const QRect area(obstacle->mapTo(overlayHost_.data(), QPoint()), obstacle->size());
            if (!area.intersects(card))
                continue;
            card.moveBottom(qMax(card.height() - 1, area.top() - inset - 1));
            moved = true;
        }
    }
    move(card.topLeft());
    stackOver(dialog);
}
void ToastRegion::stackOver(const QDialog* dialog) {
    raise();
    if (dialog && dialog != noticeDialog_)
        if (auto* backdrop =
                overlayHost_->findChild<QWidget*>("modalBackdrop", Qt::FindDirectChildrenOnly))
            stackUnder(backdrop);
}
void ToastRegion::openDetails() {
    if (detailsDialog_) {
        detailsDialog_->raise();
        detailsDialog_->activateWindow();
        return;
    }
    auto* dialog =
        new design::TextDetailsDialog({.objectPrefix = QStringLiteral("toastDetails"),
                                       .title = tr("Notification details"),
                                       .dismissName = tr("Close notification details"),
                                       .textName = tr("Full notification details"),
                                       .text = fullTitle_ + QStringLiteral("\n\n") + fullBody_},
                                      overlayHost_ ? overlayHost_.data() : window());
    detailsDialog_ = dialog;
    connect(dialog, &QDialog::finished, this, [this] {
        detailsDialog_.clear();
        updateReadingPause();
    });
    dialog->open();
    updateReadingPause();
}
void ToastRegion::showToast(const QString& title, const QString& body, ToastVariant variant,
                            int durationMs) {
    showToast(title, body, variant, ToastAction{}, durationMs);
}
void ToastRegion::showToast(const QString& title, const QString& body, ToastVariant variant,
                            const ToastAction& action, int durationMs) {
    if (durationMs > 0) {
        const auto readingMs = qMin<qsizetype>(std::numeric_limits<int>::max(),
                                               2000 + (title.size() + body.size()) * 60);
        durationMs = variant == ToastVariant::Success
                         ? qMax(qMax(10000, durationMs), static_cast<int>(readingMs))
                         : 0;
    }
    const Notice notice{title, body, variant, durationMs, false, 0, action};
    const auto same = [&notice](const Notice& other) {
        return !notice.action.run && !other.progress && other.title == notice.title &&
               other.detail == notice.detail && other.variant == notice.variant;
    };
    if ((currentNotice_ && same(*currentNotice_)) ||
        std::any_of(queuedNotices_.begin(), queuedNotices_.end(), same))
        return;
    const bool replacingShown = currentNotice_ && currentNotice_->count > 0;
    if (pinned_ || (currentNotice_ && !dismissing_ && !replacingShown && !givesWay())) {
        queuedNotices_.push_back(notice);
        return;
    }
    currentNotice_ = notice;
    renderNotice(notice);
}
int ToastRegion::actionSpace() const {
    return action_->isHidden() ? 0 : action_->height() + design::spacing(design::Spacing::Three);
}
void ToastRegion::runAction() {
    if (!currentNotice_ || !currentNotice_->action.run)
        return;
    const auto run = std::exchange(currentNotice_->action.run, {});
    clearNotice();
    run();
}
void ToastRegion::renderToast(const QString& title, const QString& body, ToastVariant variant,
                              int durationMs, const ToastAction& action) {
    action_->setText(action.text);
    action_->adjustSize();
    action_->setVisible(!action.text.isEmpty());
    fullTitle_ = title;
    fullBody_ = body;
    progress_->hide();
    const char* name = variant == ToastVariant::Success   ? "success"
                       : variant == ToastVariant::Warning ? "warning"
                                                          : "danger";
    setProperty("variant", name);
    style()->unpolish(this);
    style()->polish(this);
    const auto& colors = design::resolvedThemeForWidget(*this).colors;
    applyVariantColors();
    spinner_->hide();
    icon_->show();
    setTextFormat(Qt::RichText);
    setAccessibleDescription(title + QStringLiteral(". ") + body);
    display(cardContent(title, body, titleColor_, colors));
    startReadingTimer(durationMs);
}
ToastRegion::Notice ToastRegion::replacingNotice() const {
    auto notice = replacingNotices_.back();
    notice.count = int(replacingNotices_.size());
    return notice;
}
bool ToastRegion::givesWay() const {
    return timer_->isActive() && currentNotice_ && !currentNotice_->action.run;
}
bool ToastRegion::coveredByProblem() {
    const bool success = !pinned_ && currentNotice_ && !dismissing_ && !currentNotice_->progress &&
                         currentNotice_->variant == ToastVariant::Success;
    if (!success ||
        (replacingNotices_.back().variant != ToastVariant::Danger && !timer_->isActive()))
        return false;
    if (currentNotice_->action.run)
        queuedNotices_.push_front(*currentNotice_);
    return true;
}
void ToastRegion::refreshReplacingNotice() {
    const bool showing = currentNotice_ && currentNotice_->count > 0 && !dismissing_;
    if (showing && replacingNotices_.empty()) {
        clearNotice();
        return;
    }
    if (showing || (!pinned_ && (!currentNotice_ || dismissing_) && queuedNotices_.empty() &&
                    !replacingNotices_.empty()))
        renderNotice(currentNotice_.emplace(replacingNotice()));
}
void ToastRegion::showReplacingToast(const QString& title, const QString& body,
                                     ToastVariant variant) {
    std::erase_if(replacingNotices_,
                  [&body](const Notice& notice) { return notice.detail == body; });
    replacingNotices_.push_back(Notice{title, body, variant, 0, false, 1});
    if (coveredByProblem())
        renderNotice(currentNotice_.emplace(replacingNotice()));
    else
        refreshReplacingNotice();
}
void ToastRegion::clearReplacingToast(const QString& body) {
    if (std::erase_if(replacingNotices_,
                      [&body](const Notice& notice) { return notice.detail == body; }) == 0)
        return;
    refreshReplacingNotice();
}
void ToastRegion::renderNotice(const Notice& notice) {
    if (notice.progress) {
        renderProgress(notice.title, notice.detail);
        return;
    }
    const auto title = notice.count > 1
                           ? tr("%1 · %n notices", nullptr, notice.count).arg(notice.title)
                           : notice.title;
    renderToast(title, notice.detail, notice.variant, notice.durationMs, notice.action);
}
void ToastRegion::showPinnedToast(const QString& title, const QString& body, ToastVariant variant) {
    if (!pinned_ && currentNotice_ && !dismissing_ && currentNotice_->count == 0)
        queuedNotices_.push_front(*currentNotice_);
    currentNotice_.reset();
    pinned_ = true;
    renderToast(title, body, variant, 0);
}
void ToastRegion::withdrawToast(const QString& title, const QString& body) {
    const auto same = [&title, &body](const Notice& notice) {
        return !notice.progress && notice.count == 0 && notice.title == title &&
               notice.detail == body;
    };
    std::erase_if(queuedNotices_, same);
    if (!pinned_ && currentNotice_ && !dismissing_ && same(*currentNotice_))
        showNextNotice();
}
void ToastRegion::clearPinnedToast() {
    if (!pinned_)
        return;
    pinned_ = false;
    showNextNotice();
}
void ToastRegion::showProgress(const QString& title, const QString& detail) {
    const Notice notice{title, detail, ToastVariant::Success, 0, true};
    if (pinned_ || (currentNotice_ && !currentNotice_->progress && !dismissing_ && !givesWay())) {
        for (auto& pending : queuedNotices_) {
            if (pending.progress && pending.title == title) {
                pending = notice;
                return;
            }
        }
        queuedNotices_.push_back(notice);
        return;
    }
    currentNotice_ = notice;
    renderProgress(title, detail);
}
void ToastRegion::clearProgress(const QString& title) {
    const auto same = [&title](const Notice& notice) {
        return notice.progress && notice.title == title;
    };
    std::erase_if(queuedNotices_, same);
    if (!pinned_ && currentNotice_ && !dismissing_ && same(*currentNotice_))
        showNextNotice();
}
void ToastRegion::showNextNotice() {
    if (currentNotice_ && currentNotice_->count > 0 && !replacingNotices_.empty()) {
        replacingNotices_.pop_back();
        std::erase_if(replacingNotices_,
                      [](const Notice& notice) { return notice.variant != ToastVariant::Danger; });
    }
    currentNotice_.reset();
    if (!queuedNotices_.empty()) {
        currentNotice_.emplace(std::move(queuedNotices_.front()));
        queuedNotices_.pop_front();
    } else if (!replacingNotices_.empty()) {
        currentNotice_.emplace(replacingNotice());
    }
    if (currentNotice_)
        renderNotice(*currentNotice_);
    else
        clearVisibleNotice();
}
void ToastRegion::renderProgress(const QString& title, const QString& detail) {
    fullTitle_ = title;
    fullBody_ = detail;
    const bool updating = isVisible() && !dismissing_ && !progress_->isHidden() &&
                          property("variant").toString() == QLatin1String("progress");
    setProperty("variant", "progress");
    style()->unpolish(this);
    style()->polish(this);
    const auto& colors = design::resolvedThemeForWidget(*this).colors;
    applyVariantColors();
    icon_->hide();
    action_->hide();
    spinner_->show();
    progress_->show();
    setTextFormat(Qt::RichText);
    const auto content = cardContent(title, detail, titleColor_, colors);
    setAccessibleDescription(title +
                             (detail.isEmpty() ? QString() : QStringLiteral(". ") + detail));
    if (updating) {
        fullContent_ = content;
        setText(content);
        placeOverlay();
    } else {
        display(content);
    }
}
void ToastRegion::display(const QString& text) {
    fullContent_ = text;
    noticeDialog_ = design::DialogPresentation::activeDialog(overlayHost_);
    readingTimeLeft_ = 0;
    timer_->stop();
    fade_->stop();
    dismissing_ = false;
    setText(text);
    setVisible(!text.isEmpty());
    if (!text.isEmpty())
        placeOverlay();
    if (!text.isEmpty())
        design::detail::setPopoverOpacity(*this, 1.0);
    QAccessibleEvent announcement(this, property("variant") == "danger"
                                            ? QAccessible::Alert
                                            : QAccessible::DescriptionChanged);
    QAccessible::updateAccessibility(&announcement);
}
void ToastRegion::clearNotice() {
    if (pinned_)
        return;
    showNextNotice();
}
void ToastRegion::dismissNotice() {
    if (pinned_)
        clearPinnedToast();
    else
        clearNotice();
}
void ToastRegion::clearContent() {
    fullContent_.clear();
    clear();
    progress_->hide();
    dismissing_ = false;
}
void ToastRegion::clearVisibleNotice() {
    readingTimeLeft_ = 0;
    timer_->stop();
    fade_->stop();
    if (isHidden()) {
        clearContent();
        return;
    }
    dismissing_ = true;
    const auto motion = design::motionSpec(design::Motion::Popup,
                                           design::resolvedThemeForWidget(*this).reducedMotion);
    fade_->setDuration(motion.durationMs);
    fade_->setStartValue(design::detail::popoverOpacity(*this));
    fade_->setEndValue(0.0);
    fade_->start();
}
ToastRegion* windowToast(QWidget* context) {
    if (!context)
        return nullptr;
    auto* host = context->window();
    while (auto* dialog = qobject_cast<QDialog*>(host)) {
        if (!dialog->parentWidget())
            break;
        auto* owner = dialog->parentWidget()->window();
        if (owner == host)
            break;
        host = owner;
    }
    auto* toast =
        host->findChild<ToastRegion*>(QStringLiteral("toastRegion"), Qt::FindDirectChildrenOnly);
    if (!toast) {
        toast = new ToastRegion(host);
        toast->attachTo(host);
    }
    auto* modal = design::DialogPresentation::activeDialog(host);
    QObject* popupOwner =
        modal && (context == modal || modal->isAncestorOf(context)) ? modal : nullptr;
    if (toast->property("embeddedPopupOwner").value<QObject*>() != popupOwner) {
        toast->setProperty("embeddedPopupOwner", QVariant::fromValue(popupOwner));
        if (popupOwner)
            QObject::connect(popupOwner, &QObject::destroyed, toast, [toast, popupOwner] {
                if (toast->property("embeddedPopupOwner").value<QObject*>() == popupOwner)
                    toast->setProperty("embeddedPopupOwner",
                                       QVariant::fromValue(static_cast<QObject*>(nullptr)));
            });
    }
    return toast;
}
ToastRegion* progressToast(QWidget* host) {
    if (!host)
        return nullptr;
    auto* toast =
        host->findChild<ToastRegion*>(QStringLiteral("progressToast"), Qt::FindDirectChildrenOnly);
    if (!toast) {
        toast = new ToastRegion(host);
        toast->setObjectName("progressToast");
        toast->attachTo(host);
    }
    return toast;
}
void clearProgressToast(QWidget* host) {
    if (host) {
        if (auto* toast = host->findChild<ToastRegion*>(QStringLiteral("progressToast"),
                                                        Qt::FindDirectChildrenOnly))
            toast->clearNotice();
    }
}
}
