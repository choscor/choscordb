#pragma once
#include <cstdint>
namespace choscordb {
enum class PanelKind : uint8_t {
    SavedSql,
    History,
    Pins,
    Objects,
    ObjectDetails,
    Diagram,
    QuickSearch,
    Connections,
    Welcome,
    ObjectSelection,
    RelatedRows
};
enum class PanelState : uint8_t {
    Idle,
    Loading,
    Ready,
    Empty,
    NoMatch,
    Failed,
    Disconnected,
    Incomplete,
    Unsupported
};
enum class PanelWork : uint8_t { None, Loading, Clearing, Saving };
struct PanelFacts {
    bool failed = false;
    PanelWork work = PanelWork::None;
    bool loaded = false;
    bool hasRows = false;
    bool filtered = false;
    bool paged = false;
    bool disconnected = false;
};
enum class PanelEvent : uint8_t {
    Load,
    LoadedRows,
    LoadedNone,
    LoadedPartial,
    LoadUnsupported,
    LoadFailed,
    FilterMatched,
    FilterMissed,
    Disconnect
};
}
