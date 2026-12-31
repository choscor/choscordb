#pragma once
#include "bridge/rust_text.h"
#include <optional>

namespace choscordb {
struct HistoryPageRequest {
    quint32 offset = 0;
    quint32 limit = 0;
};
struct HistorySqlPart {
    QString text;
    bool more = false;
};
class HistoryPages final {
  public:
    using View = HistoryPagesViewDto;
    using Request = std::optional<HistoryPageRequest>;

    HistoryPages() : pages_(history_pages_new()) {}

    [[nodiscard]] View view() const { return history_pages_view(*pages_); }
    Request first() { return request(history_pages_first(*pages_)); }
    Request previous() { return request(history_pages_previous(*pages_)); }
    Request following() { return request(history_pages_following(*pages_)); }
    void loaded() { history_pages_loaded(*pages_); }
    void showRows(int rows) { history_pages_show_rows(*pages_, quint32(rows)); }

    static HistorySqlPart sqlPart(const QString& sql, quint32 part) {
        const auto bytes = sql.toUtf8();
        const auto shown = history_sql_part(bridge_detail::utf8View(bytes), part);
        return {bridge_detail::fromRust(shown.text), shown.more};
    }

  private:
    static Request request(const HistoryPageRequestDto& dto) {
        return dto.valid ? Request(HistoryPageRequest{dto.offset, dto.limit}) : std::nullopt;
    }
    rust::Box<RustHistoryPages> pages_;
};
}
