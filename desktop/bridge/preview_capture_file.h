#pragma once
#include "bridge/rust_text.h"
#include <utility>

namespace choscordb {
inline std::pair<bool, QString> writePreviewCapture(const QString& path, const QByteArray& png,
                                                    PreviewCaptureDto metadata) {
    const auto utf8 = path.toUtf8();
    const auto result = write_preview_capture_file(
        bridge_detail::utf8View(utf8), bridge_detail::byteView(png), std::move(metadata));
    return {result.png_written, bridge_detail::fromRust(result.error)};
}
}
