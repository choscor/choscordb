#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include <QAbstractButton>
#include <QAction>
#include <QApplication>
#include <QButtonGroup>
#include <QDialog>
#include <QEvent>
#include <QGraphicsDropShadowEffect>
#include <QGraphicsPathItem>
#include <QGraphicsPixmapItem>
#include <QGraphicsScene>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QPainter>
#include <QPainterPath>
#include <QSet>
#include <QTimer>
#include <ranges>

namespace choscordb::design {
namespace {
QList<QPointer<QDialog>> activeDialogs;
bool belongsToDialog(QWidget* widget, const QDialog& dialog) {
    QSet<QWidget*> visited;
    while (widget && !visited.contains(widget)) {
        if (widget == &dialog || dialog.isAncestorOf(widget))
            return true;
        visited.insert(widget);
        auto* origin =
            qobject_cast<QWidget*>(widget->property("embeddedPopupOwner").value<QObject*>());
        widget = origin ? origin : widget->parentWidget();
    }
    return false;
}
bool belongsToToast(const QWidget* widget) {
    while (widget && !qobject_cast<const ToastRegion*>(widget))
        widget = widget->parentWidget();
    return widget;
}
QWidget* tabStop(QWidget* candidate, QWidget* start) {
    if (candidate->focusProxy())
        return nullptr;
    const auto exclusiveGroup = [](QWidget* widget) -> QButtonGroup* {
        const auto* button = qobject_cast<QAbstractButton*>(widget);
        return button && button->group() && button->group()->exclusive() ? button->group()
                                                                         : nullptr;
    };
    if (auto* group = exclusiveGroup(candidate); group && group->checkedButton())
        return group == exclusiveGroup(start) ? nullptr : group->checkedButton();
    return candidate->focusPolicy() & Qt::TabFocus ? candidate : nullptr;
}
void moveFocus(QDialog& dialog, bool backwards) {
    auto* start = QApplication::focusWidget();
    auto* const origin = start ? start : &dialog;
    auto* next = origin;
    do {
        next = backwards ? next->previousInFocusChain() : next->nextInFocusChain();
        auto* stop = tabStop(next, start);
        if (stop && dialog.isAncestorOf(stop) && stop->isVisible() && stop->isEnabled()) {
            stop->setFocus(backwards ? Qt::BacktabFocusReason : Qt::TabFocusReason);
            return;
        }
    } while (next != origin);
}
class Backdrop final : public QWidget {
  public:
    Backdrop(QWidget* parent, QDialog& dialog, Scrim scrim)
        : QWidget(parent), dialog_(dialog), scrim_(scrim) {
        setObjectName("modalBackdrop");
        setFocusPolicy(Qt::NoFocus);
    }

  protected:
    void paintEvent(QPaintEvent*) override {
        QPainter painter(this);
        const auto theme = resolvedThemeForWidget(dialog_);
        painter.fillRect(rect(), dialogBackdrop(theme.colors, scrim_));
        if (theme.forcedContrast)
            return;
        const QRect panel(parentWidget()->mapFromGlobal(dialog_.mapToGlobal(QPoint())),
                          dialog_.size());
        if (shadow_.isNull() || panel != shadowPanel_ || size() != shadowSize_ ||
            devicePixelRatioF() != shadowScale_) {
            shadowPanel_ = panel;
            shadowSize_ = size();
            shadowScale_ = devicePixelRatioF();
            shadow_ = QPixmap((QSizeF(size()) * shadowScale_).toSize());
            shadow_.setDevicePixelRatio(shadowScale_);
            shadow_.fill(Qt::transparent);
            QPainter shadowPainter(&shadow_);
            QPainterPath path;
            path.addRoundedRect(panel, radius(Radius::ExtraLarge), radius(Radius::ExtraLarge));
            QPainterPath outside;
            outside.addRect(rect());
            shadowPainter.setClipPath(outside.subtracted(path));
            for (const auto& layer : elevation(Elevation::Dialog)) {
                QGraphicsScene scene;
                QPainterPath cast;
                const qreal castRadius = qMax(0, radius(Radius::ExtraLarge) + layer.spread);
                cast.addRoundedRect(QRectF(panel).adjusted(-layer.spread, -layer.spread,
                                                           layer.spread, layer.spread),
                                    castRadius, castRadius);
                auto* item = scene.addPath(cast, Qt::NoPen, theme.colors.textDefault);
                auto* effect = new QGraphicsDropShadowEffect;
                effect->setBlurRadius(layer.blur * 2);
                effect->setOffset(layer.x, layer.y);
                auto color = layer.color;
                color.setAlphaF(float(layer.opacity));
                effect->setColor(color);
                item->setGraphicsEffect(effect);
                scene.render(&shadowPainter, rect(), rect());
            }
        }
        painter.drawPixmap(0, 0, shadow_);
    }
    void mousePressEvent(QMouseEvent* event) override {
        pressed_ = event->type() == QEvent::MouseButtonPress && event->button() == Qt::LeftButton;
        event->accept();
    }
    void mouseReleaseEvent(QMouseEvent* event) override {
        if (pressed_ && event->button() == Qt::LeftButton) {
            dialog_.reject();
            event->accept();
        }
    }

  private:
    QDialog& dialog_;
    Scrim scrim_;
    bool pressed_ = false;
    QPixmap shadow_;
    QRect shadowPanel_;
    QSize shadowSize_;
    qreal shadowScale_ = 0;
};
}
DialogPresentation::DialogPresentation(QDialog& dialog, Placement placement)
    : QObject(&dialog), dialog_(dialog), placement_(placement) {}
DialogPresentation::~DialogPresentation() {
    activeDialogs.removeAll(&dialog_);
    delete backdrop_.data();
}
void DialogPresentation::makeModal() {
    auto* parent = dialog_.parentWidget();
    if (parent) {
        anchor_ = parent;
        if (parent != parent->window()) {
            connect(parent, &QObject::destroyed, &dialog_, &QObject::deleteLater);
        }
        dialog_.setParent(parent->window(), Qt::Widget | Qt::FramelessWindowHint);
        dialog_.hide();
        dialog_.setWindowModality(Qt::NonModal);
    } else {
        dialog_.setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint | Qt::NoDropShadowWindowHint);
        dialog_.setWindowModality(Qt::ApplicationModal);
    }
    dialog_.setAttribute(Qt::WA_TranslucentBackground);
    dialog_.setProperty("embeddedModal", parent != nullptr);
    outsideFocus_ = parent ? parent->window()->focusWidget() : QApplication::focusWidget();
    connect(qApp, &QApplication::focusChanged, this, [this](QWidget* old, QWidget* now) {
        for (auto* widget : {old, now})
            if (widget && !contains(widget))
                outsideFocus_ = widget;
    });
}
bool DialogPresentation::contains(const QWidget* widget) const {
    return widget == &dialog_ || dialog_.isAncestorOf(widget);
}
QDialog* DialogPresentation::activeDialog(QWidget* owner) {
    for (const auto& dialog : std::ranges::reverse_view(activeDialogs)) {
        if (dialog && dialog->isVisible() && (!owner || dialog->window() == owner->window()))
            return dialog;
    }
    return QApplication::activeModalWidget()
               ? qobject_cast<QDialog*>(QApplication::activeModalWidget())
               : nullptr;
}
void DialogPresentation::setSheetWidth(int width) {
    sheetWidth_ = width;
    center();
}
void DialogPresentation::center() {
    if (!owner_) {
        return;
    }
    if (backdrop_) {
        backdrop_->setGeometry(owner_->rect());
    }
    if (placement_ == Placement::RightEdge && !dialog_.isWindow()) {
        const int width = qMin(sheetWidth_, owner_->width());
        dialog_.setMaximumSize(width, owner_->height());
        dialog_.setGeometry(owner_->width() - width, 0, width, owner_->height());
    } else if (!dialog_.isWindow()) {
        const auto available = (owner_->size() - QSize(32, 32)).expandedTo(QSize(1, 1));
        dialog_.setMinimumHeight(qMin(dialog_.minimumHeight(), available.height()));
        dialog_.setMaximumSize(available);
        dialog_.resize(dialog_.size().boundedTo(available));
    }
    if (placement_ != Placement::RightEdge || dialog_.isWindow()) {
        const QPoint center = dialog_.isWindow() ? owner_->mapToGlobal(owner_->rect().center())
                                                 : owner_->rect().center();
        QPoint origin = center - dialog_.rect().center();
        if (placement_ == Placement::TopCenter) {
            const int topInset = qMin(spacing(Spacing::Eight) * 3,
                                      qMax(spacing(Spacing::Eight), owner_->height() / 8));
            origin.setY((dialog_.isWindow() ? owner_->mapToGlobal(QPoint()).y() : 0) + topInset);
        }
        dialog_.move(origin);
    }
    if (backdrop_)
        backdrop_->update();
}
void DialogPresentation::scheduleCenter() {
    if (centerPending_)
        return;
    centerPending_ = true;
    QTimer::singleShot(0, this, [this] {
        centerPending_ = false;
        if (dialog_.isVisible() && active_)
            center();
    });
}
void DialogPresentation::shown() {
    if (!dialog_.isModal() && !dialog_.property("embeddedModal").toBool()) {
        return;
    }
    auto* parent = dialog_.parentWidget();
    auto* owner = parent ? parent->window() : nullptr;
    if (owner_ != owner) {
        delete backdrop_.data();
        owner_ = owner;
    }
    if (active_)
        return;
    previousFocus_ = owner_ ? owner_->focusWidget() : QApplication::focusWidget();
    if (previousFocus_ && contains(previousFocus_))
        previousFocus_ = outsideFocus_ && (!owner_ || outsideFocus_->window() == owner_)
                             ? outsideFocus_
                             : nullptr;
    active_ = true;
    activeDialogs.append(&dialog_);
    qApp->installEventFilter(this);
    if (owner_) {
        if (!backdrop_) {
            backdrop_ = new Backdrop(owner_, dialog_,
                                     placement_ == Placement::TopCenter ? Scrim::CommandPalette
                                                                        : Scrim::Dialog);
        }
        backdrop_->show();
        backdrop_->raise();
        center();
        dialog_.raise();
        auto* focus = dialog_.focusWidget();
        if (!focus) {
            for (auto* candidate : dialog_.findChildren<QWidget*>()) {
                if (candidate->isVisible() && candidate->isEnabled() &&
                    candidate->focusPolicy() & Qt::TabFocus) {
                    focus = candidate;
                    break;
                }
            }
        }
        (focus ? focus : &dialog_)->setFocus(Qt::OtherFocusReason);
    }
}
void DialogPresentation::hidden() {
    if (!active_)
        return;
    active_ = false;
    activeDialogs.removeAll(&dialog_);
    qApp->removeEventFilter(this);
    if (backdrop_) {
        backdrop_->hide();
    }
    if (previousFocus_ && previousFocus_->isVisible() && previousFocus_->isEnabled()) {
        previousFocus_->window()->activateWindow();
        previousFocus_->setFocus(Qt::OtherFocusReason);
    }
    previousFocus_.clear();
}
void DialogPresentation::takeFocusFrom(QWidget* outside) {
    if (!previousFocus_ || !previousFocus_->isVisible())
        previousFocus_ = outside;
    if (auto* focus = dialog_.focusWidget())
        focus->setFocus();
    else
        dialog_.setFocus();
}
namespace {
bool mayReachBehindDialog(QEvent::Type type) {
    switch (type) {
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonRelease:
    case QEvent::MouseButtonDblClick:
    case QEvent::Wheel:
    case QEvent::KeyPress:
    case QEvent::KeyRelease:
    case QEvent::Shortcut:
    case QEvent::FocusIn:
        return true;
    default:
        return false;
    }
}
}
bool DialogPresentation::eventFilter(QObject* watched, QEvent* event) {
    if (active_ && anchor_ && anchor_ != owner_ && watched == anchor_ &&
        event->type() == QEvent::Hide) {
        dialog_.reject();
        return false;
    }
    if (active_ && mayReachBehindDialog(event->type()) && !dialog_.isWindow() &&
        activeDialog(owner_) == &dialog_) {
        auto* widget = qobject_cast<QWidget*>(watched);
        if (event->type() == QEvent::Shortcut && !widget) {
            widget = qobject_cast<QWidget*>(watched->parent());
            if (auto* action = qobject_cast<QAction*>(watched)) {
                for (auto* associated : action->associatedObjects()) {
                    if (auto* associatedWidget = qobject_cast<QWidget*>(associated);
                        associatedWidget && associatedWidget->window() == owner_) {
                        widget = associatedWidget;
                        break;
                    }
                }
            }
        }
        const bool inside = belongsToDialog(widget, dialog_);
        const bool sameWindow = widget && widget->window() == owner_;
        if (sameWindow && !inside && widget != backdrop_ && !belongsToToast(widget)) {
            if (event->type() != QEvent::FocusIn)
                return true;
            takeFocusFrom(widget);
        }
        if (widget && contains(widget) && event->type() == QEvent::KeyPress) {
            auto* key = static_cast<QKeyEvent*>(event);
            if (key->key() == Qt::Key_Tab || key->key() == Qt::Key_Backtab) {
                const bool backwards =
                    key->key() == Qt::Key_Backtab || key->modifiers().testFlag(Qt::ShiftModifier);
                moveFocus(dialog_, backwards);
                return true;
            }
        }
    }
    if (watched == &dialog_ && dialog_.isVisible() && active_ && event->type() == QEvent::Resize) {
        center();
    }
    if (watched == &dialog_ && backdrop_ && dialog_.isVisible() && active_ &&
        event->type() == QEvent::UpdateRequest) {
        backdrop_->update();
    }
    if (watched == owner_ && dialog_.isVisible() && active_ &&
        (event->type() == QEvent::Resize || event->type() == QEvent::Move ||
         event->type() == QEvent::PaletteChange || event->type() == QEvent::StyleChange)) {
        if (event->type() == QEvent::Resize) {
            QEvent request(QEvent::LayoutRequest);
            QApplication::sendEvent(&dialog_, &request);
        }
        if (backdrop_)
            backdrop_->update();
        center();
        if (event->type() == QEvent::Resize || event->type() == QEvent::Move)
            scheduleCenter();
    }
    return QObject::eventFilter(watched, event);
}
void paintDialogSurface(QWidget& widget, bool drawBorder, Radius corner) {
    QPainter painter(&widget);
    painter.setRenderHint(QPainter::Antialiasing);
    const auto theme = resolvedThemeForWidget(widget);
    const auto& colors = theme.colors;
    painter.setBrush(colors.base);
    const auto frame = pixelFrame(painter, widget.rect());
    painter.setPen(drawBorder ? QPen(colors.line, frame.line) : Qt::NoPen);
    const auto cornerRadius = radius(corner);
    const auto bounds = drawBorder ? frame.center() : frame.outer;
    painter.drawRoundedRect(bounds, cornerRadius, cornerRadius);
}
}
