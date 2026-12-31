#pragma once
#include "bridge/rust_text.h"
#include <QByteArray>
#include <optional>

namespace choscordb {
struct ValueRequest {
    quint64 offset = 0;
    quint32 maxBytes = 0;
};
struct ValueChunkStep {
    std::optional<ValueRequest> next;
    QString error;
};
class ValueWindow final {
  public:
    using View = ValueWindowViewDto;

    explicit ValueWindow(quint64 total = 0) : window_(value_window_new(total)) {}

    [[nodiscard]] View view() const { return value_window_view(*window_); }
    [[nodiscard]] QString range() const { return bridge_detail::fromRust(view().range); }
    std::optional<ValueRequest> current() { return request(value_window_current(*window_)); }
    std::optional<ValueRequest> following() { return request(value_window_following(*window_)); }
    std::optional<ValueRequest> preceding() { return request(value_window_preceding(*window_)); }
    std::optional<ValueRequest> precedingWithin(const QByteArray& value, bool text) {
        return request(
            value_window_preceding_within(*window_, bridge_detail::byteView(value), text));
    }
    void failed() { value_window_failed(*window_); }
    ValueChunkStep received(quint64 offset, quint64 total, rust::Slice<const uint8_t> bytes,
                            bool text) {
        const auto step = value_window_received(*window_, offset, total, bytes, text);
        return {request(step.next), bridge_detail::fromRust(step.error)};
    }
    void show(quint64 next) { value_window_show(*window_, next); }

  private:
    static std::optional<ValueRequest> request(const ValueRequestDto& dto) {
        return dto.valid ? std::optional(ValueRequest{dto.offset, dto.max_bytes}) : std::nullopt;
    }
    rust::Box<RustValueWindow> window_;
};

class ValueCollection final {
  public:
    struct Step {
        bool complete = false;
        QString error;
    };
    ValueCollection() : collection_(value_collection_new()) {}
    [[nodiscard]] quint64 offset() const { return offset_; }
    Step received(quint64 offset, quint64 length, quint64 total) {
        const auto step = value_collection_received(*collection_, offset, length, total);
        offset_ = step.offset;
        return {step.complete, bridge_detail::fromRust(step.error)};
    }

  private:
    rust::Box<RustValueCollection> collection_;
    quint64 offset_ = 0;
};
}
