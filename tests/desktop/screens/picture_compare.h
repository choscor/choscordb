#pragma once

#include <QImage>

namespace choscordb::test {
struct PictureDifference {
    bool matches = false;
    qint64 changedPixels = 0;
    QRect area;
    QImage marked;
};

[[nodiscard]] PictureDifference comparePictures(const QImage& approved, const QImage& actual);
}
