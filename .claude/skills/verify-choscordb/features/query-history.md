# Query history

A user sees each executed statement, with its connection, time and status, in the sidebar Query history tab.
The user filters the list, and finds the same entries after a restart.

## Sub-features

- `history-sidebar` lists executions in `sidebarHistoryItems`.
- `history-filter` filters the list with `sidebarHistorySearch`.
- `history-persist` keeps entries in `query_history` across a relaunch of the same run.

## How to get to it (user POV)

- Choose the third sidebar tab (`Query history`, object `sidebarHistory`).
- Choose `View > Query history` for the full history screen.

## Driving it with verify.py

Preconditions:

- At least one statement ran on `Verify demo` ([Run a query](./run-query.md)).

- **Open the tab.** Run `$V ax focus --id sidebarHistory` and `$V ax key space`. `$V ax find --id sidebarHistory` shows `value` `1`.
- **See the entry.** Run `$V wait --id sidebarHistoryItems --contains "Verify demo"`. The item text has the SQL on its lines, then `Verify demo · <date time> · completed`.
- **Filter.** Run `$V ax focus --id sidebarHistorySearch`, `$V ax type "order_summary"`. The entry stays. Replace with `volcano`; the list has no entry.
- **Full screen.** Alternative entry: `$V ax menu View "Query history"`. The `historyDock` screen shows `historySearch`, `historyStatusFilter` and `clearHistory`.
- **Proof.** Run `$V shot history-sidebar-08-list` and `$V store --save history-sidebar-09-rows "select json_extract(data,'$.sql') sql, json_extract(data,'$.status') status from query_history"`.

## Gotchas

- AXPress on `sidebarHistory` toggles the button without switching the panel. Use focus plus `space`.
- `history-persist` needs a relaunch with the same isolated data folder. `verify.py` has no relaunch command yet, so this sub-feature is not drivable. Add the command to `verify.py` before you claim it; do not start the binary by hand without `CHOSCORDB_TEST_DATA_DIR` and `CFFIXED_USER_HOME`.
- The filter and the full-screen steps are not yet confirmed by a run.
