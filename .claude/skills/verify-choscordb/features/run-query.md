# Run a query

A user types SQL in the SQL workspace editor and runs it against the connection of the current tab.
The user reads the rows in the result grid with an execution summary. The engine records each execution in query history.

## Sub-features

- `query-edit` types SQL into the QScintilla editor.
- `query-run-button` runs the statement at the cursor from the `Run` button.
- `query-run-shortcut` runs it with Cmd+Return.
- `query-run-menu` runs it from `Query > Run`.
- `query-result` shows rows in `queryResults` and the row count in `executionRows`.
- `query-history-row` stores the statement, status and row count in `query_history`.
- `query-error` shows an engine error for invalid SQL in the Messages tab.

## How to get to it (user POV)

- Choose `Run` (`runStatementButton`, tooltip `Run · ⌘↵`) in the SQL toolbar.
- Press Cmd+Return in the editor.
- Choose `Query > Run` in the menu bar.

## Driving it with verify.py

Preconditions:

- The `Verify demo` SQLite connection exists and is set on `Untitled query 1` ([Connections](./connections.md)).
- `$V wait --id queryConnectionButton --contains "Verify demo"` passes.

- **Type SQL.** Run `$V ax focus --role AXTextArea --name "SQL editor"` and `$V ax type "SELECT customer_name, status, total FROM order_summary ORDER BY total DESC;"`. `$V ax find --role AXTextArea --name "SQL editor"` shows the text as `value`; the tab title gets a `•`.
- **Run (button).** Run `$V ax press --id runStatementButton`. `$V wait --id executionRows --contains "8 rows"` passes; the status line reads `Completed · Executed in <n> ms`, then `Page 1 · 8 rows`. The document name and the memory size are in its tooltip.
- **Run (shortcut).** Alternative entry: focus the editor and run `$V ax key cmd+return`. Same result.
- **Run (menu).** Alternative entry: `$V ax menu Query Run`. Same result.
- **Read rows.** Run `$V wait --id queryResults --contains "Minh Nguyen"`. The first row is `Minh Nguyen`, `shipped`, `377`; the last is `Linh Tran`, `pending`, `59`.
- **Invalid SQL.** Replace the text (`ax key cmd+a delete`, `ax type "SELECT * FROM no_such_table;"`) and run. `$V wait --id executionStateCompact --contains "Failed"` and the `Messages` tab shows `no such table`.
- **Proof.** Run `$V shot query-run-button-05-result` and `$V store --save query-run-button-06-history "select json_extract(data,'$.sql') sql, json_extract(data,'$.status') status, json_extract(data,'$.row_count') row_count from query_history order by timestamp"`. The last row has the typed SQL, `completed`, `8`.

## Gotchas

- Cmd+Return goes to the focused widget. Focus the editor first.
- In run `proof-1` only the `Run` button entry was driven. The shortcut and menu entries are not yet confirmed.
- The invalid-SQL step text (`Failed`, `no such table`) is not yet confirmed by a run. Read the actual summary and record it here when you first run it.
- The result grid AX rows exist only for visible rows. Assert on early rows or use `store` for counts.
- `Query shape cannot be proven editable` beside the result tabs is expected for a view.
- The SQL toolbar has only `runStatementButton`, `runModeButton`, `queryConnectionButton` and `queryOptionsButton`. While a query runs, `cancelQueryButton` (Stop) takes the place of the Run buttons.
- Explain is in the Run options menu and in `Query > Explain` (Ctrl+Alt+E). Use `$V ax menu Query Explain`, then `$V wait --id queryPlanStatus --contains "did not run"`. An AX press on `runModeButton` opens a native menu that `shot` does not capture.
- `queryOptionsButton` opens an embedded popup menu: Row limit, Switch database…, Safety level, Query preferences…. Its items are not in the AX tree. Press the button, then use keys: `$V ax key down down return` chooses Switch database… and opens `databasePicker`. `Edit > Switch database…` (Ctrl+K) is the menu bar entry.
- `queryResultAddRow` is in the result bar. It shows only for an editable result, for example `SELECT * FROM customers;`. The other row commands are in the right-click menu and in Edit > Rows.
- `queryResultEditBar` is in the status line. It shows only while the result has changes to apply, undo or redo.
