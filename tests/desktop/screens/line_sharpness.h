#pragma once

#include <QImage>
#include <QList>

namespace choscordb::test {
[[nodiscard]] QList<QRect> blurredLines(const QImage& picture);
}
