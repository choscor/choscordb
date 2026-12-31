#pragma once
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QString>

namespace choscordb {
class AppearanceSession final {
  public:
    using Event = AppearanceEventDto;
    using Request = AppearanceRequestDto;
    using Restore = AppearanceRestoreDto;
    using Step = AppearanceStepDto;
    using Timer = AppearanceTimerDto;
    using Flush = AppearanceFlushDto;

    AppearanceSession() : session_(appearance_session_new()) {}

    [[nodiscard]] AppearanceStatusDto status() const {
        return appearance_session_status(*session_);
    }
    Step step(Event event) { return appearance_session_step(*session_, event); }
    Step preview(const QString& theme) {
        return appearance_session_preview(*session_, bridge_detail::utf8View(theme.toUtf8()));
    }
    Step replied(bool hasSaved) { return appearance_session_replied(*session_, hasSaved); }
    Step failed(const QString& error) {
        return appearance_session_failed(*session_, bridge_detail::utf8View(error.toUtf8()));
    }

    static quint32 editorSplit(int editor, int results, quint32 current) {
        return appearance_editor_split(quint32(editor), quint32(results), current);
    }

  private:
    rust::Box<RustAppearanceSession> session_;
};
}
