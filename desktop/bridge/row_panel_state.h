#pragma once
#include "choscordb-bridge/src/lib.rs.h"

namespace choscordb {
class RowPanelState final {
  public:
    using Event = RowPanelEventDto;
    using Effect = RowPanelEffectDto;

    RowPanelState() : panel_(row_panel_new()) {}

    Effect step(Event event) { return row_panel_step(*panel_, event).effect; }

  private:
    rust::Box<RustRowPanel> panel_;
};
}
