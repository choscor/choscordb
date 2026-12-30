#include "design_system/status_line/status_line.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/spinner/spinner.h"

#include "design_system/button/button.h"
#include "design_system/button_group/button_group.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/field/focus_indicator.h"
#include "design_system/fonts/fonts.h"
#include "design_system/icons.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include <QStyle>

#include <QAccessible>
#include <QEvent>
#include <QHBoxLayout>
#include <QLabel>
#include <QPainter>
#include <QPalette>
#include <QPlainTextEdit>
#include <QResizeEvent>
#include <QStringList>
#include <QTimer>
#include <QToolButton>
#include <QVBoxLayout>
#include <array>
#include <utility>

namespace choscordb::design {

StatusLine::StatusLine(QWidget* parent) : QWidget(parent) {
    setProperty("designSurface", "banner");
    setFont(resolveTypography(TextStyle::Callout));
    noticeExpiry_ = new QTimer(this);
    noticeExpiry_->setSingleShot(true);
    connect(noticeExpiry_, &QTimer::timeout, this, [this] {
        if ((configured_ ? feedbackMessage_ : fullMessage_) == notice_)
            clearNotice();
    });
    content_ = new QHBoxLayout(this);
    content_->setContentsMargins(spacing(Spacing::Two), spacing(Spacing::One),
                                 spacing(Spacing::Two), spacing(Spacing::One));
    content_->setSpacing(spacing(Spacing::Two));
    setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Maximum);
    loading_ = new Spinner(this);
    loading_->setObjectName("statusLoadingIcon");
    loading_->setAccessibleName(tr("Loading"));
    loading_->hide();
    content_->addWidget(loading_);
    message_ = new QLabel(this);
    message_->setObjectName("statusMessage");
    message_->setTextFormat(Qt::PlainText);
    message_->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
    message_->setWordWrap(true);
    message_->setMinimumWidth(0);
    message_->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    message_->hide();
    message_->installEventFilter(this);
    content_->addWidget(message_, 1);
    details_ = new QToolButton(this);
    details_->setObjectName("statusDetails");
    details_->setText(tr("Details…"));
    details_->setAccessibleName(tr("Read full status details"));
    details_->hide();
    content_->addWidget(details_);
    connect(details_, &QToolButton::clicked, this, &StatusLine::openDetails);
    setAutoFillBackground(true);
    refreshAppearance();
}

void StatusLine::setState(State state) {
    state_ = state;
    noticeState_.reset();
    refreshAppearance();
}
void StatusLine::setInset(const QMargins& outer) {
    inset_ = true;
    outer_ = outer;
    setAutoFillBackground(false);
    const QMargins inner(spacing(Spacing::Four), spacing(Spacing::TwoHalf), spacing(Spacing::Four),
                         spacing(Spacing::TwoHalf));
    content_->setContentsMargins(outer + inner);
    update();
}
bool StatusLine::eventFilter(QObject* watched, QEvent* event) {
    if (watched == message_ && event->type() == QEvent::Resize && !configured_)
        refreshDetailsVisibility();
    return QWidget::eventFilter(watched, event);
}
void StatusLine::configure(const Fields& fields, bool centered) {
    configured_ = true;
    for (auto* control : {static_cast<QWidget*>(message_), static_cast<QWidget*>(loading_),
                          static_cast<QWidget*>(details_)})
        content_->removeWidget(control);
    message_->hide();
    details_->setText({});
    details_->setToolTip(tr("Read full status details"));
    Button sizingButton({});
    sizingButton.setButtonSize(ButtonSize::IconSmall);
    setFixedHeight(qMax(fontMetrics().height(), sizingButton.sizeHint().height()) +
                   2 * spacing(Spacing::One));
    setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
    fields_ = fields;
    centered_ = centered;
    for (auto* label : {fields.source, fields.outcome, fields.duration, fields.page, fields.rows}) {
        if (!label)
            continue;
        content_->removeWidget(label);
        label->setParent(this);
        label->setFont(font());
        label->setForegroundRole(QPalette::WindowText);
        label->setTextFormat(Qt::PlainText);
        label->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
        label->setWordWrap(false);
        label->setMinimumWidth(0);
        label->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Fixed);
        label->setAlignment(centered ? Qt::AlignCenter : Qt::AlignLeft | Qt::AlignVCenter);
    }
    if ((fields.previous || fields.next) && !paging_) {
        paging_ = new ButtonGroup(Qt::Horizontal, this);
        returnLostFocus(paging_, this);
    }
    if (paging_)
        paging_->layout()->setSpacing(content_->spacing());
    for (auto* button : {fields.previous, fields.next}) {
        if (!button)
            continue;
        content_->removeWidget(button);
        button->setParent(paging_);
        if (auto* shared = qobject_cast<Button*>(button)) {
            shared->setVariant(ButtonVariant::Ghost);
            shared->setButtonSize(ButtonSize::IconSmall);
            shared->setDesignIcon(button == fields.previous ? Icon::CaretLeft : Icon::CaretRight);
        }
        if (auto* shared = qobject_cast<Button*>(button))
            static_cast<ButtonGroup*>(paging_)->addButton(shared);
        else
            static_cast<QBoxLayout*>(paging_->layout())->addWidget(button);
        button->show();
    }
    fitContent();
}
void StatusLine::setContent(const Content& content, State state) {
    noticeExpiry_->stop();
    values_ = content;
    feedbackMessage_.clear();
    setState(state);
    refreshContentDescription();
    fitContent();
}
void StatusLine::refreshContentDescription() {
    const auto outcome = feedbackMessage_.isEmpty() ? values_.outcome : feedbackMessage_;
    QStringList parts;
    for (const auto& value :
         {values_.source, outcome, values_.duration, values_.memory, values_.page, values_.rows})
        if (!value.isEmpty())
            parts << value;
    const auto summary = parts.join(QStringLiteral(" · "));
    fullMessage_ = summary;
    setToolTip(summary);
    setAccessibleDescription(summary);
    setAccessibleName(state_ == State::Error     ? tr("Error")
                      : state_ == State::Success ? tr("Success")
                      : state_ == State::Warning ? tr("Warning")
                                                 : tr("Status"));
    const std::array<QLabel*, 5> labels{fields_.source, fields_.outcome, fields_.duration,
                                        fields_.page, fields_.rows};
    const std::array<QString, 5> values{values_.source, outcome, values_.duration, values_.page,
                                        values_.rows};
    for (size_t i = 0; i < labels.size(); ++i) {
        if (!labels[i])
            continue;
        labels[i]->setToolTip(summary);
        labels[i]->setAccessibleName(i == 0 && values[i].isEmpty() ? summary : values[i]);
        labels[i]->setAccessibleDescription(summary);
    }
    if (fields_.source)
        fields_.source->setProperty("fullSource", values_.source);
    if (fields_.outcome)
        fields_.outcome->setProperty("fullOutcome", outcome);
    QAccessibleEvent changed(this, QAccessible::DescriptionChanged);
    QAccessible::updateAccessibility(&changed);
}
void StatusLine::setLeadingWidget(QWidget* widget) {
    leading_ = widget;
    leading_->setParent(this);
    fitContent();
}
int StatusLine::leadingWidth() const {
    return leading_ && !leading_->isHidden() ? leading_->sizeHint().width() : 0;
}
void StatusLine::setPendingWidget(QWidget* widget) {
    pending_ = widget;
    pending_->setParent(this);
    fitContent();
}
int StatusLine::pendingWidth() const {
    return pending_ && !pending_->isHidden() ? pending_->sizeHint().width() : 0;
}
bool StatusLine::fitContent(bool reserveDetails) {
    const auto margins = content_->contentsMargins();
    const int gap = content_->spacing();
    const int itemHeight = height() - margins.top() - margins.bottom();
    int right = width() - margins.right();
    separators_.clear();
    if (paging_) {
        const int previousWidth = fields_.previous ? fields_.previous->sizeHint().width() : 0;
        const int nextWidth = fields_.next ? fields_.next->sizeHint().width() : 0;
        const int pagingWidth = previousWidth + nextWidth + (previousWidth && nextWidth ? gap : 0);
        right -= pagingWidth;
        paging_->setGeometry(right, margins.top(), pagingWidth, itemHeight);
        const int leading = leadingWidth();
        setMinimumWidth(margins.left() + margins.right() + (leading ? leading + gap : 0) +
                        pagingWidth + 4 * gap + fontMetrics().horizontalAdvance(tr("Failed")) +
                        2 * fontMetrics().horizontalAdvance(QStringLiteral("…")));
        right -= gap;
        paging_->show();
    }
    int left = margins.left();
    leadingWidth_ = leadingWidth();
    if (leadingWidth_ > 0) {
        const int leadingHeight = qMin(itemHeight, leading_->sizeHint().height());
        leading_->setGeometry(left, (height() - leadingHeight) / 2, leadingWidth_, leadingHeight);
        left += leadingWidth_ + gap;
    }
    if (property("busy").toBool()) {
        const int loadingWidth = loading_->sizeHint().width();
        loading_->move(left, (height() - loading_->height()) / 2);
        left += loadingWidth + gap;
    }
    if (reserveDetails) {
        const int detailsWidth = details_->sizeHint().width();
        right -= detailsWidth;
        details_->setGeometry(right, margins.top(), detailsWidth, itemHeight);
        right -= gap;
    }
    pendingWidth_ = pendingWidth();
    const bool showsPending = pendingWidth_ > 0;
    const bool showsOutcome = !showsPending || property("busy").toBool() ||
                              state_ == State::Error || !feedbackMessage_.isEmpty();
    const std::array<QLabel*, 4> labels{fields_.outcome, fields_.duration, fields_.page,
                                        fields_.rows};
    const std::array<QString, 4> values{feedbackMessage_.isEmpty() ? values_.outcome
                                                                   : feedbackMessage_,
                                        values_.duration, values_.page, values_.rows};
    constexpr size_t outcome = 0, duration = 1, page = 2, rows = 3;
    if (fields_.source)
        fields_.source->hide();
    std::array<int, 4> widths{};
    for (size_t i = 0; i < labels.size(); ++i)
        if (labels[i] && !values[i].isEmpty())
            widths[i] = fontMetrics().horizontalAdvance(values[i].simplified()) + 2;
    if (!showsOutcome)
        widths[outcome] = 0;
    if (showsPending) {
        widths[duration] = 0;
        const int tail = widths[page] + widths[rows] + (widths[page] && widths[rows] ? 2 * gap : 0);
        const int width = qMin(pendingWidth_, qMax(0, right - left - tail - gap));
        pending_->setGeometry(left, margins.top(), width, itemHeight);
        left += width + gap;
    }
    const int available = qMax(0, right - left);
    const int outcomeMinimum =
        qMin(widths[outcome], fontMetrics().horizontalAdvance(tr("Failed")) + gap);
    const auto occupied = [&] {
        int result = 0;
        bool leading = false, trailing = false;
        for (size_t i = 0; i < widths.size(); ++i) {
            if (!widths[i])
                continue;
            bool& present = i < page ? leading : trailing;
            result += widths[i] + (present ? 2 * gap : 0);
            present = true;
        }
        return result + (leading && trailing ? gap : 0);
    };
    if (occupied() - widths[outcome] + outcomeMinimum > available)
        widths[duration] = 0;
    widths[outcome] -=
        qMin(qMax(0, widths[outcome] - outcomeMinimum), qMax(0, occupied() - available));
    for (const size_t trailing : {rows, page}) {
        const int floor =
            qMin(widths[trailing], fontMetrics().horizontalAdvance(QStringLiteral("…")));
        const int reduction =
            qMin(qMax(0, widths[trailing] - floor), qMax(0, occupied() - available));
        widths[trailing] -= reduction;
    }
    if (occupied() > available)
        widths[outcome] = qMax(0, widths[outcome] - (occupied() - available));
    int x = left;
    bool leading = false, trailing = false;
    for (size_t i = 0; i < labels.size(); ++i) {
        auto* label = labels[i];
        if (!label)
            continue;
        label->setVisible(widths[i] > 0);
        const auto singleLine = values[i].simplified();
        label->setText(fontMetrics().elidedText(singleLine, Qt::ElideRight, widths[i]));
        if (widths[i] <= 0)
            continue;
        if (i >= page && !trailing) {
            int tailWidth =
                widths[page] + widths[rows] + ((widths[page] && widths[rows]) ? 2 * gap : 0);
            x = qMax(x, right - tailWidth);
        }
        bool& hasPrevious = i < page ? leading : trailing;
        if (hasPrevious) {
            separators_.append(QPoint(x + gap, height() / 2));
            x += 2 * gap;
        }
        if (centered_) {
            label->setGeometry(margins.left(), margins.top(),
                               width() - margins.left() - margins.right(), itemHeight);
        } else
            label->setGeometry(x, margins.top(), widths[i], itemHeight);
        x += widths[i];
        hasPrevious = true;
    }
    const bool needsDetails = fullMessage_.size() > 240 ||
                              fullMessage_.contains(QLatin1Char('\n')) ||
                              (showsOutcome && fields_.outcome &&
                               fields_.outcome->text() != values[outcome].simplified());
    details_->setVisible(needsDetails || reserveDetails);
    update();
    return needsDetails && !reserveDetails;
}
void StatusLine::fitContent() {
    if (configured_ && fitContent(false))
        fitContent(true);
}
void StatusLine::resizeEvent(QResizeEvent* event) {
    QWidget::resizeEvent(event);
    if (configured_)
        fitContent();
    else
        refreshDetailsVisibility();
}
void StatusLine::setAvailable(bool available) {
    setState(available ? State::Success : State::Error);
}
void StatusLine::setNeutral(bool neutral) {
    if (neutral)
        setState(State::Neutral);
}
void StatusLine::setMessage(const QString& message) {
    if (configured_) {
        feedbackMessage_ = message;
        refreshContentDescription();
        fitContent();
        return;
    }
    if (fullMessage_ == message)
        return;
    fullMessage_ = message;
    constexpr qsizetype SummaryCharacters = 240;
    const auto summary = message.simplified();
    const bool shortened =
        message.size() > SummaryCharacters || message.contains(QLatin1Char('\n'));
    auto length = qMin(SummaryCharacters, summary.size());
    if (length > 0 && length < summary.size() && summary.at(length - 1).isHighSurrogate())
        --length;
    message_->setText(shortened ? summary.left(length) + QStringLiteral("…") : message);
    message_->setVisible(!message.isEmpty());
    details_->setVisible(shortened);
    refreshDetailsVisibility();
    setAccessibleDescription(message);
    QAccessibleEvent changed(this, QAccessible::DescriptionChanged);
    QAccessible::updateAccessibility(&changed);
}
void StatusLine::refreshDetailsVisibility() {
    if (fullMessage_.isEmpty()) {
        details_->hide();
        message_->setMinimumHeight(0);
        return;
    }
    const bool shortened = fullMessage_.size() > 240 || fullMessage_.contains(QLatin1Char('\n'));
    const int textHeight = message_->heightForWidth(qMax(1, message_->width()));
    const bool laidOut = message_->testAttribute(Qt::WA_Resized);
    message_->setMinimumHeight(laidOut ? qMin(textHeight, message_->maximumHeight()) : 0);
    const bool clipped = textHeight > message_->maximumHeight();
    details_->setVisible(shortened || clipped);
}
void StatusLine::openDetails() {
    if (detailsDialog_) {
        if (detailsText_ && detailsText_->toPlainText() != fullMessage_)
            detailsText_->setPlainText(fullMessage_);
        detailsDialog_->raise();
        detailsDialog_->activateWindow();
        return;
    }
    auto* dialog = new DialogShell(this);
    dialog->setObjectName("statusDetailsDialog");
    dialog->setWindowTitle(tr("Status details"));
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->resize(dialogInitialSize(DialogSize::Detail));
    auto* sections = dialog->createSections();
    auto* heading = new Text(dialog->windowTitle(), sections);
    heading->setTextStyle(TextStyle::Headline);
    sections->headerLayout()->addWidget(heading);
    auto* dismiss = sections->addDismissButton(tr("Close status details"));
    dismiss->setObjectName("statusDetailsDismiss");
    connect(dismiss, &QPushButton::clicked, dialog, &QDialog::reject);
    auto* text = new QPlainTextEdit(sections);
    text->setObjectName("statusDetailsText");
    text->setAccessibleName(tr("Full status details"));
    text->setReadOnly(true);
    text->setPlainText(fullMessage_);
    sections->bodyLayout()->addWidget(text);
    auto* close = sections->addAction(DialogActionRole::Dismiss, tr("Close"));
    close->setObjectName("statusDetailsClose");
    connect(close, &QPushButton::clicked, dialog, &QDialog::reject);
    detailsDialog_ = dialog;
    detailsText_ = text;
    connect(dialog, &QDialog::finished, this, [this] {
        detailsDialog_.clear();
        detailsText_.clear();
    });
    dialog->setAppModal();
    dialog->open();
}
void StatusLine::showNotice(const QString& message, int expiryMs) {
    const auto covered = noticeState_.value_or(state_);
    notice_ = message;
    setState(State::Neutral);
    noticeState_ = covered;
    setMessage(message);
    if (expiryMs > 0)
        noticeExpiry_->start(expiryMs);
    else
        noticeExpiry_->stop();
}
void StatusLine::clearNotice() {
    if (const auto state = std::exchange(noticeState_, std::nullopt))
        setState(*state);
    setMessage({});
}
void StatusLine::showInfo(const QString& message) {
    setBusy(false);
    setState(State::Neutral);
    setMessage(message);
    show();
}
void StatusLine::showProgress(const QString& message) {
    setState(State::Neutral);
    setBusy(true);
    setMessage(message);
    show();
}
void StatusLine::showError(const QString& message) {
    setBusy(false);
    setState(State::Error);
    setMessage(message);
    show();
}
void StatusLine::showSuccess(const QString& message) {
    setBusy(false);
    setState(State::Success);
    setMessage(message);
    show();
}
void StatusLine::clearReport() {
    setBusy(false);
    setState(State::Neutral);
    setMessage({});
    hide();
}
void StatusLine::setBusy(bool busy) {
    setProperty("busy", busy);
    loading_->setVisible(busy);
    refreshAppearance();
    fitContent();
}

bool StatusLine::event(QEvent* event) {
    const bool handled = QWidget::event(event);
    if (event->type() == QEvent::LayoutRequest && configured_ &&
        (leadingWidth() != leadingWidth_ || pendingWidth() != pendingWidth_))
        fitContent();
    return handled;
}

void StatusLine::changeEvent(QEvent* event) {
    QWidget::changeEvent(event);
    if (event->type() == QEvent::ApplicationPaletteChange ||
        event->type() == QEvent::PaletteChange || event->type() == QEvent::StyleChange ||
        event->type() == QEvent::ParentChange)
        refreshAppearance();
}

void StatusLine::paintEvent(QPaintEvent*) {
    QPainter painter(this);
    if (inset_) {
        const int rounding = radius(Radius::Large);
        painter.setRenderHint(QPainter::Antialiasing);
        painter.setPen(Qt::NoPen);
        painter.setBrush(palette().color(QPalette::Window));
        painter.drawRoundedRect(pixelFrame(painter, rect().marginsRemoved(outer_)).outer, rounding,
                                rounding);
    } else
        painter.fillRect(rect(), palette().color(QPalette::Window));
    painter.setFont(font());
    painter.setPen(palette().color(QPalette::WindowText));
    for (const auto& point : separators_)
        painter.drawText(
            QRect(point.x() - content_->spacing() / 2, 0, content_->spacing(), height()),
            Qt::AlignCenter, QStringLiteral("·"));
}

void StatusLine::refreshAppearance() {
    if (refreshing_)
        return;
    refreshing_ = true;
    const auto colors = resolvedThemeForWidget(*this).colors;
    const auto state = property("busy").toBool() ? State::Neutral : state_;
    auto colorsForLine = palette();
    const bool error = state == State::Error;
    const auto banner =
        state == State::Warning
            ? BannerColors{composite(colors.warningTint, colors.base), colors.textWarning}
            : secondaryBanner(colors);
    colorsForLine.setColor(QPalette::Window,
                           error ? composite(colors.dangerTint, colors.base) : banner.fill);
    colorsForLine.setColor(QPalette::WindowText, error ? colors.textDanger : banner.text);
    setPalette(colorsForLine);
    for (auto* label :
         {fields_.source, fields_.outcome, fields_.duration, fields_.page, fields_.rows}) {
        if (!label)
            continue;
        const auto semantic = error                                                 ? "error"
                              : state == State::Success && label == fields_.outcome ? "success"
                                                                                    : "neutral";
        if (label->property("statusLineState") != semantic) {
            label->setProperty("statusLineState", semantic);
            label->style()->unpolish(label);
            label->style()->polish(label);
        }
    }
    message_->setMaximumHeight(dimension(Dimension::Row) * 3);
    if (configured_)
        details_->setIcon(themedIcon(Icon::Eye, colorsForLine.color(QPalette::WindowText),
                                     dimension(Dimension::Icon)));
    refreshing_ = false;
    update();
}

void setStatusTone(QWidget* label, StatusLine::State state) {
    const char* tone = state == StatusLine::State::Success   ? "success"
                       : state == StatusLine::State::Error   ? "error"
                       : state == StatusLine::State::Warning ? "warning"
                                                             : "";
    if (label->property("state").toString() == QLatin1String(tone))
        return;
    label->setProperty("state", tone);
    label->style()->unpolish(label);
    label->style()->polish(label);
}

}
