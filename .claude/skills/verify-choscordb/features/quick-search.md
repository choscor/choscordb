# Quick search

A user opens quick search, types a query, and sees ranked destinations: screens, open tabs, SQL text in editors, history entries and database objects. Choosing a result goes to it.

## Sub-features

- `quick-open` opens `quickSearchDialog` from each entry point.
- `quick-match` lists results in `quickSearchResults` for SQL text and history.
- `quick-objects` lists database objects when a connection is available.
- `quick-close` closes the dialog with Escape.

## How to get to it (user POV)

- Choose `View > Quick search…` in the menu bar.
- Press Cmd+P (Qt `Ctrl+P` on macOS).

## Driving it with verify.py

Preconditions:

- `Verify demo` exists and `SELECT customer_name, status, total FROM order_summary ORDER BY total DESC;` ran in `Untitled query 1` ([Run a query](./run-query.md)).

- **Open (menu).** Run `$V ax menu View "Quick search…"`. `$V ax find --id quickSearchInput` shows `focused` `1` and description `Search screens, tabs, objects, and SQL…`.
- **Open (shortcut).** Alternative entry: `$V ax key cmd+p`.
- **Match.** Run `$V ax type "order"`. `$V wait --id quickSearchResults --contains "History"` passes. The results include `SQL text. …order_summary… Untitled query 1 • · line 1` and `History. …order_summary…`.
- **Before close.** Run `$V shot quick-search-menu-07-results`.
- **Close.** Run `$V ax key escape`. `quickSearchDialog` is gone from `$V ax tree`.

## Gotchas

- In run `proof-1` `quickSearchStatus` read `Select an available connection to search objects.` while the connection was set on the tab but not selected in the sidebar. Select it first to test `quick-objects`.
- In run `proof-1` the History result context showed the profile UUID (`d73a69ef-… · <time> · completed · <hash>`) where the sidebar shows the name `Verify demo`. Check whether that is intended before you call it a pass.
- The shortcut entry and choosing a result are not yet confirmed by a run.
