# Architecture

ChoscorDB has two parts: a Rust engine and a desktop frontend in Qt Widgets.
A typed CXX bridge connects the two parts.
This page gives the crate map, the reasons for the design and the ownership gate.
[CLAUDE.md](../CLAUDE.md) gives the layer and ownership rules.

## Crate map

The Cargo workspace contains all crates in `crates/`.
Each crate name starts with `choscordb-`.
The `Cargo.toml` file of each crate gives its dependencies.

| Crate | Responsibility |
| --- | --- |
| `driver-api` | Database-independent contracts for drivers and services, for example object-kind traits and driver workflows. |
| `driver-sqlite` | SQLite driver. All SQLite I/O runs on one dedicated worker. |
| `driver-postgres` | PostgreSQL driver with server portals and bounded pages. |
| `driver-mysql` | MySQL driver with disk-backed results and bounded pages. |
| `driver-oracle` | Oracle driver over ODPI-C. It needs Oracle Instant Client at run time. |
| `driver-mssql` | SQL Server and Azure SQL driver over TDS, with disk-backed results and bounded pages. |
| `driver-clickhouse` | ClickHouse driver over the HTTP interface, with disk-backed results and bounded pages. |
| `driver-duckdb` | DuckDB driver over the DuckDB C API. The engine library is a separate download. |
| `tls-material` | Reads CA, client certificate and key files for the server drivers, and explains TLS failures. |
| `postgres-values` | Decodes PostgreSQL binary values. |
| `sql-language` | SQL editor services, for example the scanner. Positions are UTF-8 byte offsets. |
| `storage` | Local metadata and migrations. It never stores database credentials. |
| `credentials` | Access to the credential store of the operating system. |
| `result-store` | Temporary disk storage for result pages. |
| `result-cache` | The application-wide page cache with memory budgets. |
| `export` | Streams result rows to a file and formats copied rows. It never runs SQL. |
| `pins` | Pin storage and pin identity. |
| `diagnostics` | Local diagnostics with privacy limits. It never records SQL, row values or paths. |
| `update` | Signed update metadata and package verification. |
| `test-inputs` | Generates SQL text and table data for the property tests. Only tests use it. |
| `core` | Composes the services and schedules I/O on per-connection actors. |
| `bridge` | The CXX bridge and the composition root. |
| `crash-tests` | Test-only worker and tests that stop the engine, fail its writes and fill a small disk. |
| `fuzz-targets` | Test code only. It gives untrusted input to the other crates. ChoscorDB does not ship it. |
| `bridge-guard` | The attribute macro that puts a fault guard around each bridge function. |

`core` depends on `driver-api` only, not on a concrete driver.
`bridge` creates the drivers and gives them to `core`.
A driver is an adapter that is compiled into ChoscorDB.
ChoscorDB does not load third-party binary plugins.
Read [Build and run](build.md) for the build integration.

### Event delivery

`crates/bridge/src/event_forwarder.rs` converts core events to bridge events on one engine task.
The UI thread takes only converted events, so a large result page does not stop it.
`EventSignal` in `crates/core/src/event_channel.rs` wakes the UI when an event is ready. There is no timer, so an idle application does no work.
One wake covers all events until the UI calls `drain_events`.
The bridge sends each cell with a typed `CellKind`, so C++ does not parse cell text.

### Unused memory

The Linux allocator (glibc) keeps freed memory for each thread. After many results, this memory can be larger than the memory in use.
`crates/core/src/unused_memory.rs` returns it to the system when no result or connection closes for two seconds, or after five seconds of constant work.
An idle engine does not do this work. A limit on the allocator pools saves more memory, but makes large results about 30% slower.

### Internal faults

A Rust panic that crosses the bridge would close the app.
`#[guarded]` on the bridge module puts `guard` in `crates/bridge/src/fault.rs` around each bridge function. A new function gets the guard automatically.

- If the result has an error field, the caller gets the fault as its error and shows it.
- If the result has no error field, the app gets one `internal_fault` event. The main window shows it in the toast.
- A result that controls SQL refuses the SQL after a fault. For example, the safety check returns `reject`.
- A new result type needs an `AfterFault` implementation, or the build fails.
- A new function that returns `String` must be in `error_text` or in `text`, or the build fails.
  In `error_text`, an empty string means success, so the fault becomes the text.
- `actor::supervise` ends a connection whose actor has a fault. The app shows one error, and the user can connect again.

The guard cannot catch a stack overflow or a fault in C++.

### Connection sessions

Each connection has one actor for the query session.
A PostgreSQL or MySQL connection also opens a catalog session for navigator reads.
Thus a long query does not stop the navigator.
`crates/core/src/catalog.rs` gives the routing, and `specs/connection/Connection.tla` models it.

The query session answers navigator reads in these conditions:

- The query session has an open transaction.
  Only the query session can show the changes that the transaction did not commit.
- The engine cannot read the transaction state. The engine shows the error.
- The catalog session cannot open.
  The engine shows the error one time, and the query session answers the reads until `CATALOG_RETRY`.

The Safety level menu cannot select Read-only for an open session.
Read-only needs a session that the driver locked when the connection opened.
`SafetyLevel::session_unavailable` gives this rule.

## Feature design notes

The code is the source of truth for each feature.
This section keeps only the reasons that the code does not show.

| Feature | Source |
| --- | --- |
| Result sort and hidden columns | `crates/core/src/result_view.rs`, `crates/storage/src/result_columns.rs` |
| Set value | `crates/driver-api/src/grid_set_value.rs` |
| Query plan | `crates/core/src/explain.rs` |
| Paste and bulk edit | `crates/core/src/grid_paste.rs` |
| Object actions | `crates/core/src/object_action.rs` |
| New object templates | `crates/sql-language/src/create_templates.rs` |
| Switch database | `crates/driver-api/src/databases.rs`, `switch_database` in `bridge` |
| Manage databases | `crates/core/src/database_action.rs` |
| Value preview | `crates/core/src/value_preview.rs` |
| Schema ER diagram | `crates/driver-api/src/schema_graph.rs`, `crates/core/src/schema_graph_layout.rs` |
| Triggers | `crates/core/src/trigger_script.rs` |
| Excel export | `crates/export/src/xlsx.rs` |
| Result export choices and checks | `crates/core/src/result_export.rs` |
| Table export | `crates/core/src/table_export.rs` |
| Table import | `crates/core/src/table_import.rs`, `crates/driver-api/src/row_import.rs` |
| Run a SQL file | `crates/core/src/sql_file.rs`, `crates/sql-language/src/script.rs` |
| Backup and restore | `crates/core/src/backup.rs` |
| Download of the DuckDB engine | `crates/update/src/component.rs`, `crates/driver-duckdb/src/library.rs`, `crates/bridge/src/driver_engine.rs` |
| Saved queries | `crates/core/src/saved_sql.rs` |
| Structure editor | `crates/driver-api/src/structure_edit.rs`, `crates/driver-api/src/structure_grid.rs` |
| Result tabs for each statement | `crates/sql-language/src/statement_plan.rs`, `crates/core/src/run_all.rs` |
| Metadata cache | `crates/storage/src/metadata_cache.rs` |
| Changed-tab recovery saves | `crates/storage/src/workspace_update.rs`, `crates/core/src/recovery_machine.rs`, `desktop/app/workspace_recovery.cpp` |
| Menus and shortcuts | `desktop/app/main_window_menus.cpp`, `desktop/app/main_window_edit_commands.cpp`, `desktop/app/main_window_shortcuts.cpp` |

### Menus and shortcuts

- `arrangeMenus` in `desktop/app/main_window_menus.cpp` holds the layout of the menu bar in one table. Add, move or remove an item there.
- Each window action that has a key must be in a menu.
  Qt ignores the key of an action that is not in a menu or a widget.
- The Edit commands act on the widget that has the focus: the SQL editor, a text field or the grid.
- A command that needs a SQL tab or an object tab is disabled in the other tabs. A command does not change the tab to run.
- The other commands that cannot run are disabled only while their menu is open. Thus their keys continue to work after the state changes.
- `ShortcutCommand` in `crates/storage/src/preferences.rs` lists the commands whose keys a person can change. Add each new command there.
- If a person already uses the default key of a new command, the command starts without a key.
  `displaced_shortcut_defaults` in the same file owns this rule.

### Grid values and edits

- A Set value expression goes into the statement without a parameter, so the review shows it.
- `GridHistory` in `crates/core/src/grid_history.rs` owns the order, the limits and the labels of the undo steps.
  The C++ model keeps only the changed cells of each step, because the staged cells are in the model.
- The history keeps a maximum of 200 steps and 32 MiB. The oldest step goes out first.
  A step that is larger than the limit clears the history. An earlier step cannot apply after it.
- Undo changes only staged grid edits. An undo step cannot restore data that the database committed.
  Thus a new page or an applied change set clears the history.
- `edit_outcome.rs` in `crates/core` classifies a connection loss while the server saves an edit or an import.
  If all statements ran, the commit can be complete. Then the error kind is `OutcomeUnknown`.
- The grid edit machine keeps the staged edits in the `Unknown` phase. It tells the person to check the data.
  The app must not report that such edits failed, because a second apply can write them twice.
- An edit or an import that loses the connection also closes the connection in the engine.
  A completed query keeps its state when the connection closes.
- PostgreSQL gives the short type names, such as `int4`, for the columns of a query result.
  The edit rules in `grid_edit.rs` accept the short name and the declared name of each type.
- A save of a large value holds one page lease until its worker stops. Thus it waits for memory like a chunk read.
- The Explain forms of PostgreSQL, MySQL and SQLite do not run the statement.
  DuckDB and ClickHouse also only make the plan.
  For Oracle and SQL Server, the driver reads the plan rows and does not run the statement.

### Object actions and DDL

- The frontend applies an object action as one edit batch.
  Thus a failure rolls back the full action where the database permits it.
- The bridge makes the SQL again and runs it through `Engine::apply_ddl`.
  Thus MySQL and MariaDB run the DDL statements, which a grid edit batch does not accept.
- A database switch opens and probes the new session before it closes the old one.
  If the new session fails, the old session stays.
- A PostgreSQL trigger definition starts with its trigger function. Thus Edit can change the function body.
- MySQL and MariaDB read the columns and the triggers in one paged query, so the page offsets stay correct.
- ClickHouse has no transactions. If a batch fails, the statements that ran before the failure stay.
- A ClickHouse primary key is not unique, so it cannot identify one row.
  Thus the grid can insert rows, but it cannot change or delete a row that is in the table.
- ClickHouse has no foreign keys, so its table diagrams have no links.
- DuckDB has no triggers. It renames a table only if the table has no index, and it cannot rename a sequence.
- The SQLite and MySQL drivers put the schema name in each trigger definition.
  Thus Edit makes the trigger again in the schema of its table.

### Structure editor

- A default cannot have a backslash, because a backslash can hide the end of a string.
- A `$` must be in a string, because PostgreSQL dollar quotes can hide a comma.
- A MySQL column comment cannot have a backslash, because the SQL mode changes its meaning.
- `StructureGridEditing` writes a grid role only when the value changes, because each write resets an open cell editor.
- Apply runs only when the plan is equal to the reviewed SQL.
- If Apply fails, the editor loads the table structure again.
  MySQL and MariaDB commit each DDL statement, so the statements before the failure stay applied.

### Export and import

- The Excel sheet part uses deflate and a data descriptor, so the writer keeps only one compressed buffer in memory.
- The SQL table export names the schema in the DDL.
  Thus the script makes the table again in its own database from a session on another database.
- `INSERT IGNORE` also changes bad values into warnings.
  Thus the MySQL driver reads `SHOW WARNINGS` after a Skip statement and accepts only a duplicate key.
- In a CSV import, a quoted field is always text. Only a field without quotes can be NULL. Thus an export and an import with the same options keep empty text and NULL apart.
- An empty line in a CSV file with one column is a NULL row when the NULL text is empty. In other files, the import ignores empty lines.
- An import counts each row statement that changed rows. Thus an update or a replace counts one row on each driver.

### SQL files, backup and restore

- The SQL file splitter does not run `psql` commands. The `COPY … FROM stdin` data of a `pg_dump` file fails.
  Use `pg_dump --inserts` for these files.
- `pg_dump` and `pg_restore` get the database as `dbname='…'`. Thus a name with `=` cannot change the connection string.
- The MySQL and MariaDB tools get `--protocol=TCP`. Thus `localhost` does not use the local socket, and the port applies.
- The backup tools connect to the server directly.
  Thus backup and restore cannot use an SSH tunnel, a SOCKS proxy or a client certificate.
- The MySQL and MariaDB restore uses `--binary-mode`.
  Without it, the client runs the shell commands (`\!` and `system`) that a dump file contains.
- On macOS, an app that starts from Finder has a short `PATH`.
  The user must choose the tool folder for Homebrew or Postgres.app tools.
- The `hayro` PDF features use `brotli`, so `deny.toml` has BSD-3-Clause exceptions for `brotli` and its allocator crates.

### Results and navigator

- A restored tab starts without a session, because session ids do not survive a restart.
  When its saved connection opens again, `MainWindow::attachTabsToConnection` gives it the new session.
  A tab that has a live session keeps that session.
- A connection keeps only one open cursor.
  When the next statement of Run all starts, the earlier statement keeps only the pages that it loaded.
- The metadata cache does not keep children that the query session reads in a transaction or in an unknown state.
- The metadata cache contains schema and object names. It does not contain credentials or row values.

### SQL editor

- `format_sql` reads its own output again and compares the tokens. If a token changed, it returns an error and the text stays the same.
- SQL Server reads a line that contains only `GO` as a batch separator. Thus the formatter keeps a name such as `go` on the line of the text before it.

### Shortcuts

- The Replace command uses Ctrl+H on platforms that have a Replace key. Thus Ctrl+R does not conflict on KDE.
- On macOS, the system can use Cmd+` to cycle windows.
- On GNOME, Ctrl+Alt+Left and Ctrl+Alt+Right can switch workspaces.

### PostgreSQL protocol delta

The PostgreSQL driver uses a copy of `tokio-postgres` with a small local delta.
Read the [PostgreSQL adapter page](../crates/driver-postgres/README.md) for the reason.

### MySQL protocol delta

The MySQL driver uses a copy of `mysql_async` with a small local delta.
Read the [MySQL adapter page](../crates/driver-mysql/README.md) for the reason.

## Rust and C++ ownership

[CLAUDE.md](../CLAUDE.md) gives the ownership rules for the Rust engine and the desktop frontend.
`scripts/ci/cpp_ownership.py` enforces the rules that a lexical scan can find.
These examples show the boundary:

- Rust selects the SQL text that `Run` or `Run all` sends. C++ sends the scope as the typed `ExecutionScope` enum.
- Rust selects the data folder with `resolve_data_directory`. Qt gives only the platform default path.

## State machines

Rust owns the state machines of the screens.
Each machine is a `crates/core/src/*_machine.rs` file with one `step` function and one `present` function.
Each machine has a TLA+ spec and a `transitions.json` table in `specs/<machine>/`.
C++ keeps the typed state, asks Rust for the next state and shows the presentation.
C++ does not compare state names and does not choose a tone or a failure message.

`recovery_machine.rs` decides when the open tabs are restored and saved, and when the window can close.
Its `step` function also returns one effect, for example `SendSave` or `Close`. C++ does the effect and adds no condition.
`Recovery.tla` proves these promises:

- Work that is not stored always has a timer, a save, a busy file or a visible error.
- The window closes only when the last edit is stored and no file is still written.
  The user can also discard the work.
- An edit after a failed save starts the save timer again.
- After the user stops, each edit is stored or the user sees an error, and each close ends.

`sql_file_machine.rs` decides what a SQL file run does after each statement. `SqlFile.tla` proves these promises:

- A finished run has a result for each statement of the file.
- A failed or lost run in a transaction saves nothing.
- If the commit loses its answer, the user sees that the outcome is unknown.
- Each run ends, also when the user cancels or the connection closes.

A file can contain its own `BEGIN`. Thus the engine reads the transaction state after each run and sends it to the window.
A run in a transaction does not start when a transaction is already open.
A table export, a table import, a SQL file and a backup use `Stops` to hear a cancel and a closed connection.
If the database does not stop the work in time, the engine closes the connection.
An import is the exception: after a cancel, it waits for the rollback.

`profile_form_machine.rs` decides what the connection dialog waits for. `ProfileForm.tla` proves these promises:

- A closed dialog never connects. If an attempt runs when the user closes the dialog, the attempt stops.
- The dialog shows the connection that the user asked for, also when older work ends later.
- A password that the user typed stays with its connection. A closed dialog does not keep it.
- Each save, list, test and connect ends, and the form becomes usable again.

The dialog reads the saved connections again each time that it opens a saved connection.
Thus an edit cannot put back an old value, for example an old row limit.
If a save fails after the user closes the dialog, the window shows the error.

`signal_machine.rs` decides when the engine wakes the window to read its events.
The window reads at most 64 events in one turn. `Signal.tla` proves these promises:

- The window shows each event that the engine sends, one time and in order, until the app closes.
- A full reader wakes again after it makes space.
- Wakes do not collect while the window is busy.

### Verification

Each spec has a `transitions.json` table in its directory.
The table gives the states, the events, the transitions and the presentation.
The Rust tests in `crates/core/tests/state_machines` compare `step` and `present` with the table.
The panel table also has `settlements`: the state that `settle` selects for each combination of panel facts.
The recovery table also has `effects`: the effect of each transition.
`scripts/ci/tla.py check` makes TLC compare the same table with the spec and check the invariants and the liveness properties.
If the Rust code, the table or the spec changes alone, one of these checks fails.

`crates/core/tests/connection_traces.rs` runs the connection actor with a fake driver.
It writes each run to `target/tla-traces/*.ndjson`.
`scripts/ci/tla.py traces` makes TLC accept each run as a behavior of `Connection.tla`.
The recorder writes a `Statement` line for each statement command that it sends: `execute` and `fetch_page`.
The actor reads the transaction state again only after a statement command.
Thus `Connection.tla` changes the transaction silently only after a `Statement` step.
Without this rule, a trace can hide a navigator read on the catalog session during an open transaction.

The actor keeps one open result on each session.
A new `Execute`, a database switch and some other commands close the open result first (`close_active`).
A closed result that did not fail ends as `Completed { empty: false }`, and its history entry has the status `completed`.
This is correct: the statement ran, and the driver closed or committed it without an error.
`Connection.tla` models this step as `Replace`. A `Running` query is the only query that the actor can replace.
Thus a cancelled or timed-out query does not end as completed.

`Connection.tla` has two SQL query labels, `sql` and `sql2`, for two runs on one session.
The recorder gives the labels to the runs in turn.
`Connection.cfg` checks `sql` and `sql2`. `ConnectionObjectRead.cfg` checks `sql` and `object`.
The traces use all three labels.
Two configurations keep the TLC run short. One configuration with three labels takes more than ten minutes.

The model has a database switch (`Command::SwitchDatabase`).
The switch occurs only when the session has no open transaction and no open result.
After the switch, the catalog session is closed again, and the transaction state comes from the new session.

The `verify-state-machines` project skill in `.claude/skills/` gives the full check, the coverage of each spec and the update procedure.

## The ownership gate

`scripts/ci/cpp_ownership.py` enforces the ownership rules.
`quality.py fast` and `quality.py full` run it as the `cpp-ownership` stage.
Read [Continuous integration and quality gates](ci.md) for the other gates.

### Run the gate

```sh
python3 scripts/ci/quality.py cpp-ownership
python3 scripts/ci/cpp_ownership.py --json > ownership.json
python3 -m unittest discover -s scripts/ci -p 'test_cpp_ownership.py'
```

The exit codes are these:

- `0`: The gate found no open findings.
- `1`: The gate found findings, inventory errors or exception errors.
- `2`: The audit could not run.

The `--json` output has the same exit code.
Do not hide the exit code with a shell pipeline.

### Scope and rules

`ROLES` in `cpp_ownership.py` gives the role of each location. A new first-party location fails until you add it to `ROLES`.
`RULES` gives each rule, its pattern and its level. Both `error` and `review` findings block the gate.
The gate also scans ignored native files in `desktop/` and `tests/`, so an ignore pattern cannot hide them.

These exemptions are deliberate:

- Design-system and developer-tool code can map kinds and drivers to appearance.
- Bridge event dispatch can compare `eventKind == "schema"`, because that event name is also an object kind.
- `rust-limit-literal` scans only values of 4096 or more, because small values collide with usual geometry and counts.
  Smaller limits must also come from a Rust DTO or a cached accessor, and review enforces this.
- A `review` finding, for example SQL syntax colors or example SQL, is not always a violation.

### Resolve a finding

1. Move the behavior to Rust.
2. Keep only UI orchestration and value conversion in C++.
3. Remove the includes that the file does not use.

If the use is real presentation, review the full file for that capability.
Then add an entry to `scripts/ci/cpp_ownership_exceptions.json`. The gate validates its fields.
In `reason`, give the presentation contract and tell why the capability belongs in C++.
Do not update a digest before you review the changed capability.
A digest detects a change only, not an approval.

### Limits of the gate

The gate is a lexical scanner.
It is not a compiler, a call-graph analyzer or a proof of correct architecture.
It cannot find the purpose of arithmetic, loops, validation or data transformations.
It does not prove that Rust validates UI input again, or that a bridge call runs off the UI thread.

These forms can avoid the rules:

- Macro token pasting, encoded strings and indirect calls.
- APIs that the rules do not list, and third-party wrappers.
- Dynamic CMake expressions and generated sources.
- Kinds or drivers in a named container or a named constant, for example `kind == kTable`.

Review rejects these forms the same as literals.
Common names such as `open` and `connect` are not banned, because Qt UI code also uses them.

### Keep the gate current

Review changes to the discovery, rules, exceptions, `.gitignore`, build configuration and generated-source inputs as architecture changes.
A passing scan does not replace a review of changed C++ functions.
Ask these questions about each changed function:

- Does it choose SQL?
- Does it validate domain data?
- Does it store or interpret application data?
- Does it make network requests?
- Does it decide update policy?

If the answer is yes, move that behavior to Rust.
If review finds a new kind of drift, add a failing fixture to `scripts/ci/test_cpp_ownership.py`.
Then add a rule for it in the same change, and test a valid UI counterpart.
