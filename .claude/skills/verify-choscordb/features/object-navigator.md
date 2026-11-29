# Object navigator

A user selects a saved connection and browses its schema tree (tables, columns, views) in the sidebar `Schema & objects` section, and filters the tree by name.

## Sub-features

- `navigator-show` shows a selected connection as a root in `databaseNavigator`.
- `navigator-filter` filters objects and columns with `navigatorFilter`.
- `navigator-clear` clears the filter with `filterFieldClear`.
- `navigator-open` opens an object (table data or structure) from the tree.

## How to get to it (user POV)

- Select a row in the sidebar Connections list.
- Type in the `Filter objects…` field under `Schema & objects`.

## Driving it with verify.py

Preconditions:

- The `Verify demo` connection exists ([Connections](./connections.md)).
- The Connections tab is active (`$V ax focus --id sidebarConnections`, `$V ax key space`).

- **Select connection.** Run `$V ax focus --id savedConnections --role AXList` and `$V ax key space`. `sidebarObjectsEmpty` (`No connection selected.`) goes away and `databaseNavigator` has a group `Verify demo`.
- **Filter.** Run `$V ax focus --id navigatorFilter` and `$V ax type "order"`. `$V wait --id databaseNavigator --contains "order_summary"` passes; the tree shows `Tables > order_items`, `orders`, column `order_id · INTEGER`, `ordered_at · TEXT`, and `Views > order_summary`. `filterFieldClear` appears.
- **Clear.** Run `$V ax press --id filterFieldClear`. The filter field is empty.
- **Proof.** Run `$V shot navigator-filter-09-tree`.

## Gotchas

- The `savedConnections` and `databaseNavigator` AX subtrees are stale right after selection (empty roles; stderr `QAccessibleTree::indexFromLogical: invalid index`). They are correct after the next UI change, for example the first typed filter character.
- `navigator-open` needs keyboard navigation in the tree (focus, arrows, `return`). It is not yet confirmed by a run; there is no click command.
- In run `proof-1` the select and filter steps were driven and captured, but the clear step was not.
