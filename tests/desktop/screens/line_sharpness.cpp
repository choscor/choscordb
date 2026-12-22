#include "screens/line_sharpness.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdlib>

namespace choscordb::test {
namespace {
constexpr int shortestLine = 24;
constexpr int visibleStep = 6;
constexpr double leastBlend = 0.12;

using Channels = std::array<int, 3>;

Channels channels(QRgb color) {
    return {qRed(color), qGreen(color), qBlue(color)};
}

int distance(QRgb left, QRgb right) {
    const auto a = channels(left), b = channels(right);
    int largest = 0;
    for (std::size_t channel = 0; channel < a.size(); ++channel)
        largest = std::max(largest, std::abs(a[channel] - b[channel]));
    return largest;
}

bool isBlend(QRgb middle, QRgb from, QRgb to) {
    if (distance(middle, from) < visibleStep || distance(middle, to) < visibleStep)
        return false;
    const auto m = channels(middle), a = channels(from), b = channels(to);
    double along = 0, length = 0;
    for (std::size_t channel = 0; channel < a.size(); ++channel) {
        along += double(m[channel] - a[channel]) * (b[channel] - a[channel]);
        length += double(b[channel] - a[channel]) * (b[channel] - a[channel]);
    }
    const double share = length > 0 ? along / length : 0;
    if (share < leastBlend || share > 1 - leastBlend)
        return false;
    for (std::size_t channel = 0; channel < a.size(); ++channel)
        if (std::abs(a[channel] + share * (b[channel] - a[channel]) - m[channel]) > visibleStep)
            return false;
    return true;
}

bool isBlurred(const std::array<QRgb, 4>& across) {
    const auto [before, first, second, after] = across;
    if (distance(before, first) <= visibleStep || distance(first, second) <= visibleStep ||
        distance(second, after) <= visibleStep)
        return false;
    return isBlend(first, before, second) || isBlend(second, after, first);
}

QList<QRect> blurredRows(const QImage& picture) {
    QList<QRect> found;
    for (int y = 0; y + 3 < picture.height(); ++y) {
        std::array<const QRgb*, 4> rows{};
        for (int row = 0; row < 4; ++row)
            rows[std::size_t(row)] = reinterpret_cast<const QRgb*>(picture.constScanLine(y + row));
        const auto across = [&rows](int x) {
            return std::array{rows[0][x], rows[1][x], rows[2][x], rows[3][x]};
        };
        int start = 0;
        for (int x = 1; x <= picture.width(); ++x) {
            if (x < picture.width() && across(x) == across(start))
                continue;
            if (x - start >= shortestLine && isBlurred(across(start)))
                found << QRect(start, y + 1, x - start, 2);
            start = x;
        }
    }
    return found;
}
}

QList<QRect> blurredLines(const QImage& picture) {
    const auto image = picture.convertToFormat(QImage::Format_RGB32);
    auto lines = blurredRows(image);
    for (const auto& line : blurredRows(image.transformed(QTransform(0, 1, 1, 0, 0, 0))))
        lines << QRect(line.y(), line.x(), line.height(), line.width());
    return lines;
}
}
