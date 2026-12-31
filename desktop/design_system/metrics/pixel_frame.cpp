#include "design_system/metrics/pixel_frame.h"

#include <QPainter>
#include <algorithm>
#include <cmath>

namespace choscordb::design {
QRectF PixelFrame::center() const {
    return outer.adjusted(line / 2, line / 2, -line / 2, -line / 2);
}

QRectF PixelFrame::around() const {
    return outer.adjusted(-line / 2, -line / 2, line / 2, line / 2);
}

QRectF PixelFrame::inner() const {
    return outer.adjusted(line, line, -line, -line);
}

PixelFrame pixelFrame(const QPainter& painter, const QRectF& bounds, qreal width) {
    const auto toDevice = painter.deviceTransform();
    const qreal scale = toDevice.m11();
    if (toDevice.type() > QTransform::TxScale || scale <= 0 || scale != toDevice.m22())
        return {bounds, width};
    const auto device = toDevice.mapRect(bounds);
    const QRectF aligned(QPointF(std::round(device.left()), std::round(device.top())),
                         QPointF(std::round(device.right()), std::round(device.bottom())));
    return {toDevice.inverted().mapRect(aligned), std::max(1.0, std::floor(width * scale)) / scale};
}
}
