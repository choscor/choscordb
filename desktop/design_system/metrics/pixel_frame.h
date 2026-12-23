#pragma once

#include <QRectF>

class QPainter;

namespace choscordb::design {
struct PixelFrame {
    QRectF outer;
    qreal line = 1;

    [[nodiscard]] QRectF center() const;
    [[nodiscard]] QRectF inner() const;
};

[[nodiscard]] PixelFrame pixelFrame(const QPainter& painter, const QRectF& bounds);
}
