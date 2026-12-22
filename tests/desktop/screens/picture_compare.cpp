#include "screens/picture_compare.h"

#include <algorithm>
#include <cstdlib>

namespace choscordb::test {
namespace {
constexpr int visibleDifference = 48;
constexpr qint64 roundedPixels = 10;

int distance(QRgb left, QRgb right) {
    return std::max({std::abs(qRed(left) - qRed(right)), std::abs(qGreen(left) - qGreen(right)),
                     std::abs(qBlue(left) - qBlue(right))});
}
}

PictureDifference comparePictures(const QImage& approved, const QImage& actual) {
    PictureDifference result;
    if (approved.size() != actual.size()) {
        result.area = actual.rect();
        result.marked = actual;
        return result;
    }
    const auto left = approved.convertToFormat(QImage::Format_RGB32);
    const auto right = actual.convertToFormat(QImage::Format_RGB32);
    result.marked =
        right.convertToFormat(QImage::Format_Grayscale8).convertToFormat(QImage::Format_RGB32);
    for (int y = 0; y < left.height(); ++y) {
        const auto* expected = reinterpret_cast<const QRgb*>(left.constScanLine(y));
        const auto* shown = reinterpret_cast<const QRgb*>(right.constScanLine(y));
        auto* mark = reinterpret_cast<QRgb*>(result.marked.scanLine(y));
        for (int x = 0; x < left.width(); ++x) {
            if (distance(expected[x], shown[x]) < visibleDifference)
                continue;
            ++result.changedPixels;
            result.area |= QRect(x, y, 1, 1);
            mark[x] = qRgb(230, 0, 90);
        }
    }
    result.matches = result.changedPixels <= roundedPixels;
    return result;
}
}
