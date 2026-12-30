#pragma once
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QString>

namespace choscordb {
class RelatedRowsState final {
  public:
    using Effect = RelatedRowsEffectDto;

    RelatedRowsState() : panel_(related_rows_new()) {}

    Effect choose(quint64 connection, const QString& object, quint64 result) {
        const auto bytes = object.toUtf8();
        return keep(
            related_rows_choose(*panel_, connection, bridge_detail::utf8View(bytes), result));
    }
    Effect reply(quint64 token, bool loaded) {
        return keep(related_rows_reply(*panel_, token, loaded));
    }
    [[nodiscard]] quint64 token() const { return token_; }

  private:
    Effect keep(const RelatedRowsStepDto& step) {
        token_ = step.token;
        return step.effect;
    }
    rust::Box<RustRelatedRows> panel_;
    quint64 token_ = 0;
};
}
