#include "design_system/menu/menu.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/theme.h"
#include <QContextMenuEvent>
#include <QEvent>
#include <QGraphicsEffect>
#include <QGuiApplication>
#include <QImage>
#include <QMenu>
#include <QPainter>
#include <QPushButton>
#include <QScreen>
#include <QTimer>
#include <QToolButton>
#include <vector>

namespace choscordb::design::detail {
namespace {
void spreadAlpha(std::vector<int>& alpha, int width, int height, int spread) {
    if (spread == 0)
        return;
    const int reach = qAbs(spread);
    const auto pick = [spread](int a, int b) { return spread < 0 ? qMin(a, b) : qMax(a, b); };
    std::vector<int> pass(alpha.size());
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x) {
            int value = alpha[y * width + x];
            for (int dx = -reach; dx <= reach; ++dx) {
                const int sx = x + dx;
                value = pick(value, sx >= 0 && sx < width ? alpha[y * width + sx] : 0);
            }
            pass[y * width + x] = value;
        }
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x) {
            int value = pass[y * width + x];
            for (int dy = -reach; dy <= reach; ++dy) {
                const int sy = y + dy;
                value = pick(value, sy >= 0 && sy < height ? pass[sy * width + x] : 0);
            }
            alpha[y * width + x] = value;
        }
}
void blurAlpha(std::vector<int>& alpha, int width, int height, int radius) {
    if (radius <= 0)
        return;
    std::vector<int> pass(alpha.size());
    for (int repeat = 0; repeat < 3; ++repeat) {
        for (int y = 0; y < height; ++y) {
            int sum = 0;
            for (int x = 0; x < width + radius; ++x) {
                if (x < width)
                    sum += alpha[y * width + x];
                if (x >= 2 * radius + 1)
                    sum -= alpha[y * width + x - (2 * radius + 1)];
                if (x >= radius && x - radius < width)
                    pass[y * width + x - radius] = sum / (2 * radius + 1);
            }
        }
        for (int x = 0; x < width; ++x) {
            int sum = 0;
            for (int y = 0; y < height + radius; ++y) {
                if (y < height)
                    sum += pass[y * width + x];
                if (y >= 2 * radius + 1)
                    sum -= pass[(y - (2 * radius + 1)) * width + x];
                if (y >= radius && y - radius < height)
                    alpha[(y - radius) * width + x] = sum / (2 * radius + 1);
            }
        }
    }
}
}
int menuShadowMargin() {
    int margin = 0;
    for (const auto& layer : elevation(Elevation::Popover))
        margin = qMax(margin,
                      layer.blur * 2 + qMax(qAbs(layer.x), qAbs(layer.y)) + qMax(0, layer.spread));
    return margin;
}
QPoint contextMenuPosition(const QPoint& cursor) {
    const int margin = menuShadowMargin();
    QPoint position = cursor - QPoint(margin, margin);
    if (const auto* screen = QGuiApplication::screenAt(cursor)) {
        const QRect available = screen->availableGeometry();
        position.setX(qMax(position.x(), available.left()));
        position.setY(qMax(position.y(), available.top()));
    }
    return position;
}
QAbstractButton* owningButton(QWidget* origin, const QMenu* menu) {
    if (auto* tool = qobject_cast<QToolButton*>(origin); tool && tool->menu() == menu)
        return tool;
    if (auto* push = qobject_cast<QPushButton*>(origin); push && push->menu() == menu)
        return push;
    return nullptr;
}
QWidget* menuOrigin(const QMenu& menu) {
    for (auto* object : menu.menuAction()->associatedObjects())
        if (auto* parent = qobject_cast<QMenu*>(object); parent && parent != &menu)
            return parent;
    return menu.parentWidget();
}
class MenuShadowEffect final : public QGraphicsEffect {
  public:
    MenuShadowEffect(QObject* parent, bool expand) : QGraphicsEffect(parent), expand_(expand) {}
    [[nodiscard]] QRectF boundingRectFor(const QRectF& rect) const override {
        if (!expand_)
            return rect;
        const int margin = menuShadowMargin();
        return rect.adjusted(-margin, -margin, margin, margin);
    }
    [[nodiscard]] qreal opacity() const { return opacity_; }
    void setOpacity(qreal opacity) {
        opacity_ = opacity;
        update();
    }

  protected:
    void draw(QPainter* painter) override {
        QPoint offset;
        const auto source = sourcePixmap(Qt::LogicalCoordinates, &offset,
                                         expand_ ? PadToEffectiveBoundingRect : NoPad);
        if (source.isNull()) {
            return;
        }
        if (source.cacheKey() != sourceKey_) {
            sourceKey_ = source.cacheKey();
            const QImage sourceImage = source.toImage();
            const int width = sourceImage.width();
            const int height = sourceImage.height();
            QImage shadowImage(sourceImage.size(), QImage::Format_ARGB32_Premultiplied);
            shadowImage.fill(Qt::transparent);
            const qreal scale = source.devicePixelRatio();
            for (const auto& layer : elevation(Elevation::Popover)) {
                std::vector<int> alpha(static_cast<std::size_t>(width) *
                                       static_cast<std::size_t>(height));
                const int dx = qRound(layer.x * scale);
                const int dy = qRound(layer.y * scale);
                for (int y = 0; y < height; ++y)
                    for (int x = 0; x < width; ++x) {
                        const int sx = x - dx;
                        const int sy = y - dy;
                        if (sx >= 0 && sx < width && sy >= 0 && sy < height)
                            alpha[y * width + x] = sourceImage.pixelColor(sx, sy).alpha();
                    }
                spreadAlpha(alpha, width, height, qRound(layer.spread * scale));
                blurAlpha(alpha, width, height, qMax(1, qRound(layer.blur * scale / 2)));
                QImage colored(sourceImage.size(), QImage::Format_ARGB32_Premultiplied);
                const auto color = layer.color;
                for (int y = 0; y < height; ++y) {
                    auto* row = reinterpret_cast<QRgb*>(colored.scanLine(y));
                    for (int x = 0; x < width; ++x) {
                        const int opacity = qRound(alpha[y * width + x] * layer.opacity);
                        row[x] = qRgba(color.red() * opacity / 255, color.green() * opacity / 255,
                                       color.blue() * opacity / 255, opacity);
                    }
                }
                QPainter combined(&shadowImage);
                combined.drawImage(0, 0, colored);
            }
            shadow_ = QPixmap::fromImage(shadowImage);
            shadow_.setDevicePixelRatio(scale);
        }
        painter->save();
        painter->setOpacity(painter->opacity() * opacity_);
        painter->drawPixmap(offset, shadow_);
        painter->drawPixmap(offset, source);
        painter->restore();
    }

  private:
    bool expand_;
    qreal opacity_ = 1.0;
    qint64 sourceKey_ = 0;
    QPixmap shadow_;
};
void polishMenu(QWidget* widget) {
    if (auto* menu = qobject_cast<QMenu*>(widget); menu && !widget->graphicsEffect()) {
        auto* origin = menuOrigin(*menu);
        widget->setWindowFlag(Qt::NoDropShadowWindowHint);
        widget->setAttribute(Qt::WA_TranslucentBackground);
        widget->setGraphicsEffect(new MenuShadowEffect(widget, false));
        const auto cursor = origin ? origin->property("standardContextMenuCursor") : QVariant();
        embedPopup(widget, origin);
        if (cursor.isValid()) {
            widget->setProperty("contextMenuCursor", cursor);
            origin->setProperty("standardContextMenuCursor", QVariant());
        }
    }
}
void applyPopoverShadow(QWidget* widget) {
    if (!widget->graphicsEffect())
        widget->setGraphicsEffect(new MenuShadowEffect(widget, true));
}
qreal popoverOpacity(const QWidget& widget) {
    const auto* effect = dynamic_cast<const MenuShadowEffect*>(widget.graphicsEffect());
    return effect ? effect->opacity() : 1.0;
}
void setPopoverOpacity(QWidget& widget, qreal opacity) {
    if (auto* effect = dynamic_cast<MenuShadowEffect*>(widget.graphicsEffect()))
        effect->setOpacity(opacity);
}
void prepareStandardContextMenu(QWidget* widget, QEvent* event) {
    if (!widget || event->type() != QEvent::ContextMenu ||
        widget->contextMenuPolicy() != Qt::DefaultContextMenu)
        return;
    widget->setProperty("standardContextMenuCursor",
                        static_cast<QContextMenuEvent*>(event)->globalPos());
    QTimer::singleShot(0, widget,
                       [widget] { widget->setProperty("standardContextMenuCursor", QVariant()); });
}
void positionSubmenu(QWidget* field, QEvent* event) {
    if (auto* menu = qobject_cast<QMenu*>(field); menu && event->type() == QEvent::Show) {
        if (menu->property("embeddedPopupOwner").isValid())
            return;
        if (auto* button = owningButton(menu->parentWidget(), menu)) {
            const int margin = menuShadowMargin();
            const auto available = menu->screen()->availableGeometry();
            const int panelWidth = menu->width() - 2 * margin;
            const int panelHeight = menu->height() - 2 * margin;
            const QPoint anchor =
                button->mapToGlobal(QPoint(0, button->height() + spacing(Spacing::Two)));
            const int x = qBound(available.left(), anchor.x(),
                                 qMax(available.left(), available.right() + 1 - panelWidth));
            const int y = qBound(available.top(), anchor.y(),
                                 qMax(available.top(), available.bottom() + 1 - panelHeight));
            menu->move(x - margin, y - margin);
            return;
        }
        auto* parentMenu = qobject_cast<QMenu*>(menu->parentWidget());
        if (parentMenu && parentMenu->isVisible() &&
            parentMenu->activeAction() == menu->menuAction()) {
            const int margin = menuShadowMargin();
            const int panelWidth = menu->width() - 2 * margin;
            const auto available = menu->screen()->availableGeometry();
            const int right = parentMenu->geometry().right() - margin + 3;
            const int left = parentMenu->geometry().left() + margin - panelWidth - 2;
            const auto fits = [&](int x) {
                return x >= available.left() && x + panelWidth <= available.right() + 1;
            };
            const bool preferLeft = parentMenu->isRightToLeft();
            int x = preferLeft ? left : right;
            if (!fits(x))
                x = preferLeft ? right : left;
            x = qBound(available.left(), x,
                       qMax(available.left(), available.right() + 1 - panelWidth));
            menu->move(x - margin, menu->y());
        }
    }
}

}

namespace choscordb::design {
namespace {
void prepareContextMenu(QMenu& menu, const QPoint& cursor) {
    menu.ensurePolished();
    detail::polishMenu(&menu);
    menu.setProperty("contextMenuCursor", cursor);
}
}
void popupContextMenu(QMenu& menu, const QPoint& cursor) {
    prepareContextMenu(menu, cursor);
    menu.popup(detail::contextMenuPosition(cursor));
}
QAction* execContextMenu(QMenu& menu, const QPoint& cursor) {
    prepareContextMenu(menu, cursor);
    return menu.exec(detail::contextMenuPosition(cursor));
}
}
