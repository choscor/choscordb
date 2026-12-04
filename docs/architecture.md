# Architecture

ChoscorDB has two parts: a Rust engine and a desktop frontend in Qt Widgets.
The Rust engine owns behavior, drivers and stored data.
The desktop frontend owns rendering and input.
A typed CXX bridge connects the two parts.
This page describes the crates, the ownership rules and the gate that enforces them.

## Crate map

The Cargo workspace contains all crates in `crates/`.
Each crate name starts with `choscordb-`.

| Crate | Responsibility | Workspace dependencies |
| --- | --- | --- |
| `driver-api` | Database-independent contracts for drivers and services, for example object-kind traits and driver workflows. | None |
| `driver-sqlite` | SQLite driver. All SQLite I/O runs on one dedicated worker. | `driver-api` |
| `driver-postgres` | PostgreSQL driver with server portals and bounded pages. | `driver-api`, `postgres-values`, `sql-language` |
| `driver-mysql` | MySQL driver with disk-backed results and bounded pages. | `driver-api`, `sql-language` |
| `driver-oracle` | Oracle driver over ODPI-C. It needs Oracle Instant Client at run time. | `driver-api` |
| `postgres-values` | Decodes PostgreSQL binary values. | `driver-api` |
| `sql-language` | SQL editor services, for example the scanner. Positions are UTF-8 byte offsets. | `driver-api` |
| `storage` | Local metadata and migrations. It never stores database credentials. | `driver-api` |
| `credentials` | Access to the credential store of the operating system. | `driver-api` |
| `result-store` | Temporary disk storage for result pages. | `driver-api` |
| `result-cache` | The application-wide page cache with memory budgets. | `driver-api` |
| `export` | Streams result rows to a file and formats copied rows. It never runs SQL. | `driver-api` |
| `pins` | Pin storage and pin identity. | `driver-api` |
| `diagnostics` | Local diagnostics with privacy limits. It never records SQL, row values or paths. | None |
| `update` | Signed update metadata and package verification. | None |
| `core` | Composes the services and schedules I/O on per-connection actors. | `credentials`, `diagnostics`, `driver-api`, `export`, `result-cache`, `result-store`, `sql-language`, `storage` |
| `bridge` | The CXX bridge and the composition root. | `core`, the drivers and most other crates |

`driver-api` has no Qt dependency and no concrete driver.
The drivers implement its contracts.
`core` depends on `driver-api` only, not on a concrete driver.
`bridge` creates the drivers and gives them to `core`.
A driver is an adapter that is compiled into ChoscorDB.
ChoscorDB does not load third-party binary plugins.

`bridge` translates typed commands and events between Rust and C++.
It builds as a static library that CMake links into the desktop frontend.
Read [Build and run](build.md) for the build integration.

### Event delivery

One engine task converts core events to bridge events, in the order that they arrive.
The UI thread takes only converted events, so a large result page does not stop it.
`EVENT_DRAIN_BUDGET` sets the maximum number of events in conversion or in the queue at one time.
A drain waits a short time for small events, and a large page goes to a later tick.
The bridge sends each cell with a typed `CellKind`. C++ does not parse cell text to find the type.

### Connection sessions

Each connection has one actor for the query session.
The query session runs SQL, edits, object data and DDL.

A PostgreSQL or MySQL connection also opens a catalog session at the first navigator read.
Navigator reads use the catalog session, so a long query does not stop the navigator.
The query session answers navigator reads in these conditions:

- The query session has an open transaction.
  Only the query session can show the changes that the transaction did not commit.
- The engine cannot read the transaction state. The engine shows the error.
- The catalog session cannot open.
  The engine shows the error one time, and the query session answers the reads.
  After `CATALOG_RETRY` (30 seconds), the next read tries to open the catalog session again.

The engine reads the transaction state after each statement, when its result is complete.
While a result streams, the engine uses the last state.

A profile with the `ReadOnly` safety level locks the query session after the connection opens.
The driver gives the lock statement through `Connection::read_only_session_sql`.
SQLite uses `PRAGMA query_only`. PostgreSQL and MySQL make each transaction read-only.
If a driver has no lock statement, the connection fails with an `Unsupported` error.
Before a statement runs, `sql_execution_gate` applies the safety level.
The gate can run the statement, ask for confirmation, or reject a statement that can change data.
The "Safety level" submenu of the Query options menu shows the short name of the level from `SafetyLevel::name` in its title. Its items change the level for the session.
The menu cannot select Read-only for an open session. Only the profile can select it, because Read-only needs the locked session.
`SafetyLevel::session_unavailable` gives this rule and its reason. `profile_tag_options` sends the reason of each level in `session_safety`, and the menu disables a level that has a reason.
`SafetyLevel::locks_session` tells if a profile level locks the session button. The flag goes in `locks_session` of each `session_safety` row.
`SELECT` statements get the row limit of the connection. `apply_row_limit` in `sql-language` adds or caps the `LIMIT`.
The toolbar choice is stored in `ConnectionProfile::row_limit` through `Engine::profile_set_row_limit`. It must be one of `ROW_LIMIT_CHOICES`.

The engine closes the catalog session when the connection disconnects.
If the catalog session closes because of a connection error, the next read opens it again.

### Result views and hidden columns

`apply_result_view` sorts a result by up to `MAX_SORT_KEYS` (4) columns. `toggle_sort` gives the next sort list for a header click.
A plain click replaces the sort. A Shift+click adds, reverses or removes one key.

The `storage` crate keeps the hidden result columns of each table in the `result_column_layouts` setting.
`result_columns_context` makes the key from the profile ID and the object ID. A connection without a profile has no key, and its hidden columns stay in memory.
The setting keeps the most recent `MAX_HIDDEN_COLUMN_CONTEXTS` (128) tables.
`toggle_hidden_column` refuses to hide the last visible column.

### Set value

`grid_set_value` in `driver-api` gives the result of a Set value choice for a column type and a driver.
NULL needs a nullable column. Empty needs a text column. Now() needs a date or time column and gives `CURRENT_DATE`, `CURRENT_TIME` or `CURRENT_TIMESTAMP`.
DEFAULT omits the column from an inserted row. For an existing row it writes `DEFAULT`, but SQLite cannot do this, and the engine returns a typed error.
The grid stages an expression as `GridEditRow::expressions`. `plan_grid_edits` writes it into the statement without a parameter, so the review shows it.
`GridTemporalKind::text` makes the ISO text of a picked date and time.
`read_cell_file` and `write_cell_file` in `core` read and write a binary cell. A cell file can have up to `MAX_GRID_BINARY_BYTES` (64 KiB).
A large value in the grid is a deferred handle. `Engine::save_value_to_file` sends `SaveValue` to the connection actor.
The actor reads the value in chunks from the original value reader and writes each chunk to a temporary file. Then it replaces the destination.
The actor sends `ValueSaved` with the byte count, or `ValueSaveFailed`. A failed save does not write the destination.
The save holds one page lease of the result memory budget until its worker stops, so it waits for memory like a chunk read.

### Query plan

Explain (Ctrl+Alt+E), in the Run options menu and the Query menu, shows the plan of the statement at the cursor in the Query plan sheet.
`explain_sql` in `core` adds the plan syntax of the driver: `EXPLAIN (FORMAT JSON)` for PostgreSQL, `EXPLAIN FORMAT=JSON` for MySQL and MariaDB, and `EXPLAIN QUERY PLAN` for SQLite.
These forms do not run the statement. `explain_sql` refuses an empty statement and a statement that is already an `EXPLAIN`.
For Oracle, `explain_sql` removes the `;` or `/` terminator and gives `ExplainRequest::DriverPlan` with the statement.
The actor then calls `Connection::explain_plan_rows`. It does not run the statement.
If the driver returns no plan rows, the result is an `Unsupported` error.
Each Oracle plan row has a depth, an operation, an object, a cost or `NULL`, a row estimate or `NULL`, and a detail or `NULL`.
`Engine::explain` sends one `Explain` command. The actor reads the plan rows, and `parse_explain` makes a list of `PlanNode` values.
Each node has a depth, an operation, an object, a cost, a row estimate and a detail.
A plan has at most `MAX_PLAN_NODES` (10,000) steps. A plan that the parser cannot read is an error.
The sheet shows the nodes as a tree in the order that Rust returns.

### Paste and bulk edit

The grid Paste command (Ctrl+V) stages the clipboard text in the selected cells.
`plan_grid_paste` in `core` reads the block. Tab text and comma rows become cells. Other text becomes one value for each line.
One value fills the full selection. A block tiles a selection that is an exact multiple of the block. Other blocks start at the top-left selected cell.
A block that does not fit, a ragged block or an empty clipboard returns an error. A paste changes at most `MAX_PASTE_CELLS` (100,000) cells.
The grid parses each value with the column type and stages all cells in one batch. If one cell fails, the grid stages no cell.
With more than one selected row, the Edit cell sheet sets a changed value in the same column of each selected row.

### History of grid changes

`grid_edit_history` in `driver-api` makes a history text when it plans grid changes.
The text starts with the original values of each updated or deleted row, as SQL comments.
Then it has each statement, with its parameter values as comments.
`Engine::apply_edit_batch` takes this text as an `EditHistory` with the profile ID.
The connection actor records one history entry after the batch. The entry has the result and the sum of the affected rows.
Object actions apply edit batches without a history entry.

### Object actions

`prepare_object_action` in `core` makes the SQL for Drop, Rename, Truncate and Clone from the trusted object ID.
It returns a list of statements. The desktop frontend applies the list as one edit batch, so a failure rolls back the full action where the database permits it.
Truncate is available only for tables. PostgreSQL gives `TRUNCATE TABLE` with optional `RESTART IDENTITY` and `CASCADE`. `truncate_traits` tells which options a driver supports.
MySQL and MariaDB give `TRUNCATE TABLE`. SQLite gives `DELETE FROM`.
Clone makes a new table in the same schema. PostgreSQL uses `LIKE ... INCLUDING ALL`, and MySQL and MariaDB use `CREATE TABLE ... LIKE`. An optional second statement copies the rows.
SQLite cannot clone a table with its keys and indexes, so the engine returns a typed error.
The desktop frontend sends the request to `apply_object_action` in `bridge`. The bridge makes the SQL again and runs it through `Engine::apply_ddl`.
Thus MySQL and MariaDB run the DDL statements, which a grid edit batch does not accept.
`apply_ddl` runs each statement alone. If the copy of the rows fails after Clone made the table, the new table stays and the error gives the statement number.
`object_script` gives the text for Copy script as: `DROP`, `TRUNCATE`, or `SELECT` with `SCRIPT_SELECT_ROWS` (100) rows. For `CREATE` it tells the frontend to load the object DDL.

### New object templates

`create_template` in `sql-language` gives the SQL to start a new table, view, function, procedure or schema.
A schema parent qualifies the new name. A connection or database parent does not.
SQLite supports only tables and views, so the other templates return a reason, and the menu item is disabled.
`create_template` returns a `DriverError` of kind `Unsupported` for these templates and `InvalidInput` for a bad parent.
MySQL and MariaDB make a schema with `CREATE DATABASE`.

### Switch database

`Connection::list_databases` gives the databases that a connection can switch to, and the current one.
PostgreSQL lists the databases that accept connections, and not the templates. MySQL and MariaDB list the schemas.
SQLite lists the `.db`, `.sqlite` and `.sqlite3` files in the folder of the database file.
A list can have up to `MAX_DATABASE_CHOICES` (10,000) entries. A larger list is a `ResourceLimit` error.
`profile_with_database` in `bridge` sets the database name, or the SQLite path, of a copy of the profile.
`switch_database` in `bridge` sends the new options to the connection actor. The connection keeps its ID.
A saved connection switches only through its own profile. The engine resolves its credentials again.
The actor refuses the switch while a transaction is open.
The actor opens and probes the new session before it closes the old one. If the new session fails, the old session stays.
After the switch, the actor closes the active results and starts a new catalog session for the new database.
It sends `DatabaseSwitched` or `DatabaseSwitchFailed` with the request token.
The desktop frontend clears the results of the connection and loads the navigator again.

### Manage databases

`plan_database_action` in `core` makes the SQL to create, rename or drop a database.
It quotes the names for PostgreSQL, MySQL and MariaDB, and it validates the encoding and the collation.
It refuses to rename or drop the current database. A drop needs the typed database name.
MySQL and MariaDB cannot rename a database, and SQLite keeps each database in a file. The plan returns a `DriverError` of kind `Unsupported` for these cases, and `InvalidInput` for a bad request.
`DatabaseActionKind::fields` tells the dialog which fields each action shows.
The dialog shows the SQL before Apply and sends it through `Engine::apply_ddl`.

### Value preview

The value detail dialog has a Preview action. The dialog loads the complete value in chunks, up to `VALUE_PREVIEW_MAX_BYTES` (16 MiB).
`value_preview` in `core` reads the bytes and the database type, and returns one preview kind.
JSON text gets a pretty form, a minified form and tree rows in document order. The tree stops at `MAX_JSON_PREVIEW_NODES` rows.
A binary value gets the image format from its first bytes. The desktop frontend decodes and shows the image.
A PDF document gets a summary with the version and the page count, and a PNG image of page 1.
The `hayro` crate renders the page in Rust. The longest side of the image is at most 1600 pixels.
The Previous page and Next page buttons call `pdf_page_image` for the page number. The dialog shows "Page n of N".
If the document needs a password or is not valid, the summary gives the reason and the dialog shows no page.
The desktop frontend makes the preview and each page on a worker thread.
The `embed-fonts` feature of `hayro` adds the 14 standard PDF fonts from PDFium. These fonts use a BSD-style license.
The `embed-cmaps` feature adds the CJK character maps. It uses `brotli`, so `deny.toml` has BSD-3-Clause exceptions for `brotli` and its two allocator crates.
A geometry type gets WKT from WKB, EWKB or hexadecimal EWKB. A MySQL SRID prefix and an EWKB SRID become `SRID=n;`.

### Schema ER diagram

`load_object_graph` accepts a schema or a database identifier. Then the driver returns all tables and foreign keys of that schema.
A PostgreSQL database identifier gives the tables of all user schemas.
`SchemaGraphBuilder` in `driver-api` enforces `MAX_SCHEMA_GRAPH_TABLES` (500) and `MAX_SCHEMA_GRAPH_COLUMNS` (20,000).
It reports foreign keys to tables outside the diagram as a warning.
`schema_graph_layout` in `core` gives each table a grid column, a grid row and a relation group.
Each group of connected tables gets layers in the foreign-key direction. A referenced table is to the left of the table that refers to it.
The groups fill shelves that are about the square root of the table count wide. A table without relations has no group.
The bridge adds the cells to each graph table. The desktop frontend sizes the columns and the rows and colors each group with a theme token.
The navigator shows "Show ER diagram" for each kind with the `schema_diagram` trait. The diagram has search, zoom and fit.

### Triggers

Each driver lists the triggers of a table or a view as `ObjectKind::Trigger` children of the relation.
Each trigger has the Timing, Event and Definition properties. The Definition is a complete `CREATE TRIGGER` statement.
On PostgreSQL, the Definition starts with the `CREATE OR REPLACE FUNCTION` statement of the trigger function. Thus Edit can change the function body.
MySQL and MariaDB read the columns and the triggers in one paged query, thus the page offsets stay correct.
The Triggers pane of an object tab shows these children. The navigator does not show them.
`trigger_script` in `core` makes the SQL to create, edit or drop a trigger. Edit gives a `DROP TRIGGER` statement and the definition.
The SQLite and MySQL drivers put the schema name in each trigger definition. Thus Edit makes the trigger again in the schema of its table.
Edit refuses a SQLite or MySQL definition that does not start with `CREATE TRIGGER` and the schema of the table.
A driver that cannot manage triggers gets a `DriverError` of kind `Unsupported`. A bad request gets `InvalidInput`.
The desktop frontend opens the SQL in a new query tab. The user reads the SQL and then runs it.
The SQL scanner keeps a `BEGIN ... END` trigger body in one statement. It counts `BEGIN`, `CASE` and the MySQL `END IF`, `END LOOP`, `END WHILE` and `END REPEAT` blocks.

### Excel export

`ExportFormat::Xlsx` writes one worksheet with a header row. The `xlsx` module in `export` streams the sheet XML into a ZIP file.
The sheet part uses deflate and a data descriptor. Thus the writer keeps only one compressed buffer in memory.
Integers up to 2^53, finite real numbers and decimals with 15 or fewer significant digits become number cells.
Booleans become boolean cells. All other values become inline text cells.
The writer escapes XML characters and control characters. It also escapes text that looks like an Excel `_xHHHH_` escape.
The export fails when it gets to an Excel limit: 1,048,576 rows, 16,384 columns or 32,767 characters in one cell.
The export also fails when the file gets to 4 GiB. Then the destination file does not change.

### Table export

The export dialog shows a check box for each table or view. Only the selected objects go into the request.
`plan_table_export` in `core` makes one target for each table or view: the `SELECT` that Rust builds, the destination file and the export format.
A failed plan returns `TableExportError` with its `TableExportField`: tables, options or destination. The dialog shows the error below that field. An options error shows below the Format field.
A folder destination uses a file name pattern with `{schema}` and `{table}`. Rust adds the extension and rejects two tables that write the same file.
Several tables go to one file only for the SQL format.
CSV options are part of `ExportFormat::Csv`: delimiter, quote, line break, NULL text and header row. `CsvOptions::validate` rejects options that make the file ambiguous.
`Engine::export_tables` sends one `ExportTables` command to the connection actor.
The actor closes the open SQL cursor, runs each `SELECT` and streams the rows through `choscordb_export::export`.
For the SQL format, the actor writes the `DROP` statement and the DDL from `Connection::object_ddl` before the rows.
The DDL names the schema of the table. Thus the script makes the table again in its own database from a session on another database.
The actor sends `TableExportProgress` after each table, then `TableExportFinished` or `TableExportFailed` with the name of the failed table.
A failed or cancelled file is not written. Files of earlier tables stay.

### Table import

The navigator "Import…" item on a table and "Import into new table…" on a connection, database or schema open the import dialog.
`read_import_rows` in `core` reads a CSV, JSON array or JSON Lines file in UTF-8 or Latin-1. It gives each row to a sink and does not keep the file in memory.
`read_import_file` uses it for the preview. The preview reads only the first 100 rows. `count_import_rows` counts the rows for the progress.
CSV options are the delimiter, the quote, the NULL text and the header row. A JSON row is an object. The keys become the columns in the order of the file.
Limits: 64 MiB, 100,000 rows and 1,000 columns for each file.
`table_import_default_mapping` in the bridge maps the table columns to the file columns with the same name.
`plan_table_import` uses the file columns and makes a `PlannedImport`. `PlannedImport::statement` makes one `INSERT` for each row. `row_import_sql` in `driver-api` gives the conflict policy for each driver:

| Policy | SQLite and PostgreSQL | MySQL and MariaDB |
| --- | --- | --- |
| Stop | `INSERT` | `INSERT` |
| Skip | `ON CONFLICT DO NOTHING` | `INSERT IGNORE` |
| Update | `ON CONFLICT (key) DO UPDATE` | `ON DUPLICATE KEY UPDATE` |
| Replace | `REPLACE INTO` (SQLite only) | `REPLACE INTO` |

`Update` needs all primary key columns in the mapping. PostgreSQL does not show `Replace`.
`INSERT IGNORE` also changes bad values into warnings. Thus the MySQL driver reads `SHOW WARNINGS` after a Skip statement with a warning. `mysql_ignores_duplicates` in `driver-api` finds a Skip statement. It accepts only a duplicate key on a skipped row. Each other warning stops the import.
`TableImportFinished` counts each row statement that changed one or more rows. Thus an update or a replace counts one row on each driver.
Before the import, the dialog shows the SQL for each row from `table_import_review`. It uses the same plan as the import.
`Engine::import_table` sends one `ImportTable` command to the connection actor.
The actor inspects the table with `Connection::inspect_edit_target`. Then it reads the file again on a blocking thread.
The reader sends the statements in chunks of 500 rows through a channel with two chunks in flight.
`Connection::apply_edit_stream` applies all chunks in one transaction. The actor sends `EditChunk::End` after the reader stops without an error.
The driver commits only after `End`. A reader error, a closed channel or a cancel rolls back all chunks.
Each driver puts the index of the failed statement in `DriverError::failed_statement`. The bridge adds `Row N:` to the error message.
Each driver advances the `EditProgress` of the stream after each applied statement. Every 250 ms, the actor sends `TableImportProgress` with the written rows and the rows in the file. The dialog shows the two numbers.
A new table gets `TEXT` columns. The actor creates the table first and drops it again when the rows fail.
Cancel stops the reader after the current row. The driver checks the `EditCancel` of the stream before each chunk.
During the write, the actor also asks the driver to cancel the statement.

### Workspace shortcuts

`addNavigationShortcuts` in `desktop/app/main_window_shortcuts.cpp` adds the View commands below. Each command has a catalog entry.

- Ctrl+Shift+K opens the connection picker. It moves the current query tab to another open connection.
- Ctrl+R reloads the current object tab. F5 refreshes the navigator when it has focus.
  The Replace command uses Ctrl+H on platforms that have a Replace key. Thus Ctrl+R does not conflict on KDE.
- Ctrl+Alt+[ and Ctrl+Alt+] go to the previous or next visible pane of an object tab.
- Ctrl+Alt+Left and Ctrl+Alt+Right go to the previous or next result page.
- Ctrl+Shift+E exports the result. Ctrl+` shows or hides the result area of query tabs.
- Ctrl+1 to Ctrl+9 go to the tab with that number.
- Ctrl+Shift+P in the result grid is a second key for "Apply…". It opens the review of the staged changes before they apply.
- On macOS, the system can use Cmd+` to cycle windows. On GNOME, Ctrl+Alt+Left and Ctrl+Alt+Right can switch workspaces.

### Run a SQL file

File → "Run SQL file…" (Ctrl+Alt+O) runs each statement of a SQL file on the selected connection.
The run mode is "Stop at the first error", "Continue after errors" or "Run in one transaction and roll back on error".
The connection safety level applies to the whole file. A read-only session rejects the run. "Confirm writes" and "Confirm all" ask one time.
`Engine::run_sql_file` sends one `RunSqlFile` command to the connection actor.
The actor reads the file in parts of 1 MiB. `SqlFileSplitter` gives the complete statements of each part with their line numbers.
`split_script` in `sql-language` splits the text. For MySQL and MariaDB, it obeys `DELIMITER` lines from `mysqldump` files.
`SqlDialect` selects the split rules: `Standard`, `Mysql` with its SQL mode, or `Oracle`.
For Oracle, the splitter obeys the SQL*Plus rules:

- A PL/SQL unit does not stop at `;`. It stops at a line that has only `/`, or at the end of the file.
- A PL/SQL unit starts with `BEGIN` or `DECLARE`.
- `CREATE [OR REPLACE] [EDITIONABLE | NONEDITIONABLE]` starts a PL/SQL unit for a stored program unit.
  These units are `PROCEDURE`, `FUNCTION`, `PACKAGE`, `TRIGGER`, `TYPE` and `LIBRARY`.
- Other statements stop at `;` or at a `/` line.
- Text in `'…'`, `q'[…]'` quotes (all delimiters), `"…"` names, `--` comments and `/* */` comments does not split a statement.
- If a part of the file stops on a `/` line, the splitter waits for the next part.

The splitter rejects text that is not UTF-8 and a statement that is larger than 64 MiB.
Each error message starts with `Line N:`. "Continue after errors" keeps the first 100 errors, and the dialog shows them.
A run with failed statements does not show a success message.
Cancel asks the driver to cancel the current statement. A transaction run rolls back when it fails or stops.
The splitter does not run `psql` commands. The `COPY … FROM stdin` data of a `pg_dump` file fails. Use `pg_dump --inserts` for these files.

### Backup and restore

File → "Back up database…" and "Restore database…" open `BackupDialog` for the selected connection.
`BackupRequest::new` in `core` checks the file and the tool folder.
`BackupFamily` gives the options and their defaults for each driver, and the reason when a driver cannot do the operation.
The planner checks the option codes against the family of the open connection. It rejects "Schema only" with "Data only".
For a saved connection, `ProfileBackup` keeps the target with the resolved credentials after each connect.
A restore on a read-only connection fails in the engine with an `Unsupported` error.
For other connections, the actor makes the `BackupTarget` from the connection options before it connects.
`plan_backup` finds the client tool in the tool folder or on `PATH`. ChoscorDB does not include the client tools.
PostgreSQL uses `pg_dump` and `pg_restore`. MySQL uses `mysqldump` and `mysql`. MariaDB tries `mariadb-dump` and `mariadb` first.
The password goes to the tool in `PGPASSWORD` or `MYSQL_PWD`. Without a password, the engine removes that variable from the tool environment.
The first output line shows the command without the password.
`pg_dump` and `pg_restore` get the database as `dbname='…'`. Thus a name with `=` cannot change the connection string.
The MySQL and MariaDB tools get `--protocol=TCP`. Thus `localhost` does not use the local socket and the port applies.
`pg_restore` accepts only custom and tar archives. Run a plain SQL backup with "Run SQL file".
The `mysql` tool reads the backup file from its standard input.
Backup and restore cannot use an SSH tunnel, a SOCKS proxy or a client certificate. The tools connect to the server directly.
The tools can still read `~/.pgpass`, `~/.my.cnf` and their other option files.
On macOS, an app that starts from Finder has a short `PATH`. Choose the tool folder for Homebrew or Postgres.app tools.
SQLite backs up with `VACUUM INTO` into a new file. SQLite restore is not available because the database file is open.
The dialog shows the tool output live. The engine sends the first 2,000 lines and cuts each line at 4 KiB.
Cancel stops the tool. A tool that stops with an error code gives a failure with that code.
The safety level applies to a restore like a SQL file run. A backup only reads data.

### Saved queries

The Saved queries panel shows the `.sql` files in the `sql` folder beside the application database.
`saved_sql_tree` in `core` reads the folder without symlinks. It gives folders first, then files, in name order or newest first.
A file that it cannot open or read stays in the tree, and its error goes in `errors`.
The panel shows the rows in this order. "Sort by name" and "Sort by date modified" are in the context menu.
"New folder…" calls `create_saved_sql_folder`. A folder name has no slash and does not start with a dot.
A first line `-- keyword: name` gives the file a keyword. "Set keyword…" adds, changes or removes this line with `set_saved_sql_keyword`.
A keyword has 1 to 64 letters, digits or underscores. A keyword file is limited to 64 KiB, and all snippets to 8 MiB.
The listing gives each snippet to SQL completion with the kind `snippet`. Its insert text is the file text after the keyword line.
The panel shows the keyword errors of the listing.

Drag a file or a folder onto a folder to move it there. Drop it on an empty area or on a top-level file to move it to the top level.
`SavedSqlTree` in `desktop/widgets/saved_sql_tree/` collects the drop and shows a `brand` line around the target folder or the full tree.
A collapsed folder opens after `SAVED_SQL_DRAG_EXPAND_MILLISECONDS` of hover.

`move_saved_sql_entry` in `core` moves the entry with a rename that does not replace an entry.
It refuses a folder that moves into itself or into a folder in it.
It also refuses a name that is in the target folder, a missing source and a missing target.
It gives a `SavedSqlMove`. `SavedSqlMove::relocate` gives the new path of each open editor file in the moved entry, and the editor tabs keep their documents.

Drop `.sql` files from the file manager to copy them into a folder. `import_saved_sql_files` checks all files before it writes one.
It refuses a file that is not `.sql`, that is larger than 16 MiB or that has a name in the target folder. It does not replace a file.
The panel shows each `SavedSqlMoveError` in the shared error feedback.

### Structure editor

The navigator "Edit structure…" item on a table opens the object tab of the table and starts the structure edit mode.
The "Edit structure" button on the object tab starts the same mode.
The mode shows the structure editor below the Columns, Indexes and Keys panes. It does not open a dialog.
"Design new table…" on a connection, database or schema opens the structure editor in a dialog, because a new table has no object tab.
`StructureEditor` in `desktop/widgets/structure_editor/` is the one editor for the mode and the dialog.
`structure_edit_unavailable` in `core` permits only plain tables.
`StructureChangeKind` in `driver-api` gives the changes and the fields of each change.
The changes add, change or drop a column, add or drop an index, set the primary key, add a foreign key or drop a key.
`StructureChangeKind::pane` gives the pane of each change: Columns, Indexes or Keys. The "Add change" menu of the mode shows only the changes of the current pane.
`StructureChangeKind::unavailable` gives the reason when a driver cannot do a change. A new table permits only the changes that create columns, indexes and keys.
Each driver gives its `StructureDialect` through `DatabaseDriver::structure_dialect`. The dialect gives the column types and the changes that need a table rebuild.
`StructureDialect::sql` gives the SQL family for quotes and syntax. Thus one lookup gives the rules and the SQL of a driver.
`GridEditDriver::from_id` is the one map from a driver id to its SQL family. Grid edits, imports, exports, database actions and trigger scripts use it.
A type or a default cannot have a comma outside parentheses. A default also cannot have `;`, `--`, `/*`, `#` or a backslash, because a backslash can hide the end of a string. A `$` must be in a string, because PostgreSQL dollar quotes can hide a comma. The check reads `'` and `"` as string quotes. The strings and the parentheses of a type or a default must close. A MySQL column comment cannot have a backslash, because the SQL mode changes its meaning.
It also gives a reason when a column cannot change in place or keep a comment.
The SQLite dialect needs a table rebuild for a primary key, a foreign key or a dropped key. The PostgreSQL and MySQL dialects change each item in place.
The bridge finds the dialect of a driver in the same driver list that makes the engine. It makes this list one time. `plan_structure` gets the dialect and returns its reasons.
The editor makes one compact row for each change from the field descriptors. It does not know the SQL rules.
A row puts a caption above each input and shows up to five fields on one line. If the inputs do not fit the width at their minimum size, the editor divides the fields across more lines.
A field `hint` gives the full meaning of a short label. The editor shows the hint as the tooltip and the accessible description of the input.
In the mode, you can also edit the columns in the Columns grid. The grid and the change list show the same staged changes.
`edit_structure_grid` in `driver-api` changes the list for one grid edit. A second edit of a column changes its one CHANGE COLUMN. An edit back to the original value removes that field, and a change with no fields goes away.
The last grid row adds a column. An empty name removes an added column. Delete or "Drop column" replaces the staged change of the column with DROP COLUMN. "Revert column changes" removes all changes of the column.
`structure_grid` in `driver-api` gives one line for each column, each added column and the new row.
A cell has its staged text and its editor value. It also has the reason when the driver cannot edit it.
The reasons come from the `unavailable`, `column_alter_reason` and `column_comment_reason` rules of the plan.
`StructureGridEditing` in `desktop/widgets/structure_editor/` calls `structure_grid` one time for each change of the list. It writes a role of a grid item only when the value changes, because each write resets an open cell editor.
A grid field names the metadata property that it edits. The object tab puts the property key on each column header. A grid without a property, for example a driver without a comment property, has no cell for that field.
The grid marks a changed cell with the warning tint and edge. An added row gets the success tint. A dropped row gets the danger tint and a line through the text. The result grid uses the same `paintCellChangeTint` and `paintCellChangeEdge` helpers.
`plan_structure` makes the SQL for each driver. A new table gets one `CREATE TABLE` with its columns and constraints, then the comments and the indexes.
The editor shows the SQL before Apply. The SQL comes from `structure_plan` in the bridge, and `apply_structure` makes the same plan again in Rust.
In the mode, "Apply…" makes the plan again and shows the SQL in the review dialog of `desktop/widgets/sql_review_dialog/`. Grid edits use the same review dialog. "Apply changes" in the review dialog applies the changes.
Apply runs only when the plan is equal to the reviewed SQL. If the plan changed, the editor shows an error and you must review the SQL again.
The mode uses the shortcuts of the grid commands `grid_apply_edits` and `grid_discard_edits`. A change of these shortcuts in the preferences also changes the shortcuts of the mode.
"Discard" stops the mode. If the mode has staged changes, a confirmation asks before it discards them.
When you close the tab or the window, the same confirmation asks before it discards staged structure changes. During Apply, the tab and the window stay open until Apply completes.
If the connection closes, the mode keeps the staged changes and shows the error. Apply is not available. If Apply was in progress, the error tells you that the outcome is unknown.
The editor shows each error in its error label. The status line of the "Design new table" dialog shows only progress.
If Apply fails, the editor shows the error and loads the table structure again, because MySQL and MariaDB keep the statements before the failure. The object tab and the navigator load again.
`EngineAdapter::loadObjectInspection` sends a reply for each request token. A new request does not cancel an older request.
`Engine::apply_ddl` sends one `ApplyDdl` command. The actor runs the statements in order and stops at the first failure.
The error message starts with `Statement N:`. MySQL and MariaDB commit each DDL statement, so the statements before the failure stay applied.
After Apply, the navigator loads the children of the table or the parent again. The object tab loads the current pane again and stops the mode.

### Result tabs for each statement

`Run all` runs each statement as a separate query.
Rust (`statement_plan` in `crates/sql-language`) splits the selection or the document into statements and gives each statement its label.
The label is `Query N`, or the text of a `-- name:` comment line above the statement.
For Oracle, a PL/SQL block with its `/` line is one statement. The Oracle driver removes the terminator before it runs the statement.
A plan has a maximum of 64 statements. If the plan is empty or too large, Rust returns the error that the frontend shows.
The query workspace keeps one result tab for each finished statement.
A statement can return more than one result set, for example a MySQL `CALL`.
`Engine::next_result_set` gives each further result set a new query ID. The earlier result set stays readable.
The workspace then shows one tab for each result set, with the label `Query N · Result M`.
When a statement fails and "Stop on first error" is on, the run stops at that statement.
`run_all_step` in `core` makes this decision and gives the message. The choice is `QueryPreferences::stop_on_first_error`, which is on by default. The Run menu saves it, and it stays after a restart.
A pinned tab stays when the next run starts. The next run releases the other tabs.
Limitation: a connection keeps only one open cursor.
When the next statement starts, the earlier statement keeps only the pages that it loaded before.

### Metadata cache

The `storage` crate keeps the navigator children of saved connection profiles in the `metadata_cache` table.
The key is the profile ID and the parent object ID.
The value has the ID, the name, the qualified name, the kind and the child flag of each child.
The cache does not keep object properties, column details or DDL.

- The engine writes a parent when a complete live first page loads.
- The engine does not write children that the query session reads in a transaction or in an unknown state.
- A cache entry expires after 7 days. The engine ignores an expired entry and deletes it at the next write.
- When you delete a profile, the engine deletes its cache entries.
- When a saved profile gets a different connection target, the engine deletes its cache entries.

When the navigator expands a node, the engine first sends the saved children with the `cached` flag.
Then it loads the live children and sends them without the flag.
The live children replace the saved children.
The navigator keeps the saved rows that the live children still contain, so their expansion stays.
A manual refresh and an object inspection read only the live children.
A failed cache read or write shows as an error.

The local metadata database contains schema and object names of saved profiles.
It does not contain credentials or row values.

### PostgreSQL protocol delta

The PostgreSQL driver uses a copy of `tokio-postgres` with a small local delta.
The delta sends some protocol messages together, to save network round trips.
`crates/driver-postgres/third_party/tokio-postgres/CHOSCORDB_PATCH.md` gives the full delta.

### SQL toolbar

The SQL toolbar shows only the controls for each query.
These are Run with its Run options menu, Cancel while a query runs, the row limit and the Query options menu.
All toolbar controls are `ControlSmall` (26) high.
The Run options menu has Run, Run all, Explain and Stop on first error.
The Query options menu has Switch database (Ctrl+K), the Safety level submenu and Query preferences.
The Edit menu and the Query menu also give these actions.
The result pane header has Export and the grid edit bar.
The grid edit bar shows only when the result has an editable column, can insert or delete rows, or has staged edits.
The object Data page uses the same grid edit bar (`createGridEditBar`) and the same rule.

## Rust and C++ ownership

### The desktop frontend owns presentation

The C++ code in `desktop/` owns only these items:

- Widgets, display models and user interaction.
- Transient view state.
- The Qt event loop and native UI integration.
- Conversion of values at the CXX bridge.

Visual tokens, for example colors, sizes, radii and typography, belong to the desktop frontend.
They never cross the bridge.
Read [Design system](design-system.md) for the tokens.

### The Rust engine owns behavior

The Rust engine owns all application behavior that is not presentation:

- The engine, the drivers, SQL rules and result rules.
- Domain validation, stored state, application data and document I/O.
- Network operations, diagnostics, exports and update policy.
- Defaults, limits, budgets, intervals and user-facing policy messages.
- Persisted encodings, for example IDs, context strings, file names and storage locations.

The bridge gives these values to C++ as typed DTOs.
For example, Rust selects the SQL text that `Run` or `Run all` sends to the database.
C++ sends the run scope as the typed `ExecutionScope` enum and does not find statements itself.
Rust also selects the application data folder with `resolve_data_directory`.
Qt gives only the platform default path, and Rust applies the `CHOSCORDB_TEST_DATA_DIR` override.
The bridge always runs SQL editor text with auto-commit.
Do not repeat a Rust rule in C++ or in the bridge.
C++ shows the errors from Rust.
C++ does not check a rule again before or after it calls Rust.
UI input hints do not replace the Rust validation.

### Rules for frontend code

- Qt can get a path from a native dialog.
  Send that path to Rust for validation and execution.
- Keep Rust engine work off the UI thread.
- Read Rust policy through the cached `EngineAdapter` accessors.
- A model `data()` function or a delegate can need a trait.
  Then store the trait on the node or page when you build it.
- Do not branch on object-kind or driver-name literals in screens, models or the bridge.
- Use `EngineAdapter::objectKindTraits` or a Rust driver DTO, for example `driverWorkflow`, `profileDriverForm` or `transactionGuard`.
- If new behavior needs a new difference between kinds or drivers, add a Rust trait.
- Keep the kind-to-icon and kind-to-label maps in `desktop/app/object_kind_icon.h`.
- Do not give a display row the kind of a different object. Add a display kind to `object_kind_icon.h`.
- Filter lists and trees with `TextFilter` from `desktop/bridge/text_filter.h`.
- Rank and limit search results in Rust, as `QuickSearchNeedle::plan` does. C++ shows the rows in the Rust order.
- Never compare or search `tr()` text to make a decision.

Old C++ code that does the work of the Rust engine is migration work.
It is not an example for new code.
When you change such code, move the non-frontend behavior to Rust.
Test policy in Rust, and keep C++ tests on UI and bridge behavior.

## State machines

Rust owns the state machines of the screens.
Each machine is in `crates/core/src` and has one `step` function and one `present` function.
`step` returns the next state or a typed `TransitionError`.
`present` returns a `Presentation`: the tone, the busy flag, the body, the result pane, the retry action, the message and the toast.

| Machine | Rust module | Spec | Screens |
| --- | --- | --- | --- |
| Query | `query_machine.rs` | `specs/query/Query.tla` | SQL results, object data |
| Connection | `connection_machine.rs` | `specs/connection/Connection.tla` | The connection actor and its catalog session |
| Panel | `panel_machine.rs` | `specs/panel/Panel.tla` | Saved SQL, history, pins, objects, object details, diagram, quick search |
| Grid edit | `grid_edit_machine.rs` | `specs/grid_edit/GridEdit.tla` | The plan and the apply steps of grid changes |
| Export | `export_machine.rs` | `specs/export/Export.tla` | Export dialog |
| Updater | `updater_machine.rs` | `specs/updater/Updater.tla` | The `Updates` menu on Windows and Linux |
| Profile test | `profile_test_machine.rs` | `specs/profile_test/ProfileTest.tla` | Connection test, SSH host key trust and the load, save, delete and connect status in the profile dialog |

The bridge sends each state and each presentation as a typed DTO.
`EngineAdapter` gives the `*Transition` and `*Presentation` accessors.
C++ keeps the typed state, asks Rust for the next state and shows the presentation.
C++ does not compare state names and does not choose a tone or a failure message.

Some screens know only facts, for example "a load failed" or "the list has rows".
These screens send a `PanelFacts` value to `EngineAdapter::panelObservation`.
`panel_machine::settle` chooses the state from the facts in one fixed order.
The order is failed, work in progress, disconnected, not loaded, rows, filter and then empty.
The quick search status comes from `quick_search::status` for the same reason.
`query_machine::result_state` chooses between a result with rows and an empty result.
The connection actor and `EngineAdapter::queryResultState` use the same function.
The connection actor keeps the last state of each query.
`query_machine::failure_path` builds the failure states from that state, so each emitted state is a legal step.

Some rules apply to all machines:

- A busy state has the neutral tone.
- A failure has the error tone and a message that ends with a recovery hint.
- An empty result is not a failure.
- A failed panel shows a placeholder and a toast.
- A filter does not hide a failure.

### Verification

Each spec has a `transitions.json` table in its directory.
The table gives the states, the events, the transitions and the presentation.
The Rust tests in `crates/core/tests/state_machines` compare `step` and `present` with the table.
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

### What the gate scans

The gate finds native files in the repository with Git.
It scans tracked files and untracked files that Git does not ignore.
It also scans ignored native files in `desktop/` and `tests/`, so an ignore pattern cannot hide them.
It scans C, C++, Objective-C, headers, inline fragments and C++ modules.
It scans all platform `#if` branches without a compiler.
It also scans CMake files for database, network and storage library dependencies.

Each file has a role from the `ROLES` map:

| Location | Role |
| --- | --- |
| `desktop/app/`, `desktop/widgets/` | `presentation` |
| `desktop/models/` | `display-model` |
| `desktop/design_system/` | `design-system` |
| `desktop/bridge/` | `bridge` |
| `desktop/tools/` | `development-tool` |
| `tests/` | `test` |
| `vendor/` | `third-party` |

A new first-party location fails until you add it to `ROLES`.
The gate scans test files, but their findings do not block.
Developer tools and the bridge get the production rules.
Source symlinks fail.

The JSON report contains sorted paths, roles, line counts, SHA-256 digests, findings, exceptions and a summary.
It has a schema version and no timestamps or machine paths.
The digests normalize CRLF to LF, so LF and CRLF checkouts give the same report.

### Rules

| Rule | What it finds |
| --- | --- |
| `storage` | Qt settings and file access, C++ file streams and filesystem APIs. |
| `network` | Qt network classes, sockets, curl and some native network APIs. |
| `database` | Qt SQL and the SQLite, PostgreSQL, MySQL and ODBC client APIs. |
| `process`, `native-io` | Process execution and some native file and socket APIs. |
| `backend-include`, `backend-link` | Database, network and storage headers and CMake dependencies. |
| `excluded-dependency` | Production includes of test or vendor sources. |
| `filesystem-query` | Filesystem checks and directory changes. |
| `serialization` | JSON, XML, binary serialization and cryptographic APIs. |
| `domain-parsing` | Regular expressions and version parsers. |
| `sql-text` | SQL statement literals. |
| `translated-control-flow` | Comparisons or searches on `tr()` text. |
| `limit-revalidation` | Comparisons with the fields of a Rust limits DTO. |
| `rust-limit-literal` | Literals equal to a Rust `MAX_`, `MIN_` or `DEFAULT_` constant of 4096 or more. |
| `text-matching` | Case-insensitive searches, lowercase searches and `QSortFilterProxyModel` text filters. |
| `object-kind-literal` | Branches on object-kind words such as `"table"`. |
| `driver-literal` | Branches on driver names such as `"mysql"`, in any letter case. |
| `screen-state-literal` | String screen states, for example `property("state") == "failed"`, `setProperty("state", "loading")` or `setExecutionState(QStringLiteral("queued"))`. Use the typed states of the Rust state machines. |
| `retry-policy-text` | Recovery sentences such as `Refresh to retry.` or `Refine the text or retry.` in string literals. `EngineAdapter::rowStatus` and `EngineAdapter::recoveryHint` supply them. A button label such as `Retry` has no full stop and is not a recovery sentence. |

The last five rules apply to presentation, display-model and bridge code.
They find equality, list membership, `compare` and prefix or suffix searches.
They also find wrapped literals, for example `QStringLiteral("table")` or `u"table"_s`.
Design-system and developer-tool code can map kinds and drivers to appearance.
Bridge event dispatch can compare `eventKind == "schema"`, because that event name is also an object kind.

`rust-limit-literal` scans only values of 4096 or more.
Small values collide with usual geometry and counts.
Smaller limits must also come from a Rust DTO or a cached accessor, and review enforces this.
A UI-only number that is equal to a Rust limit needs a `// ui-budget: <reason>` marker.
Put the marker on its line or on the line above.

### Finding levels

An `error` finding is a capability that usually belongs to Rust.
A `review` finding is ambiguous code, for example SQL syntax colors or example SQL.
Both levels block the gate.
A review finding is not always a violation.
The gate masks comments and string contents for the capability rules.
It scans SQL literals separately.

### Resolve a finding

1. Move the behavior to Rust.
2. Keep only UI orchestration and value conversion in C++.
3. Remove the includes that the file does not use.

If the use is real presentation, review the full file for that capability.
Then add an entry to `scripts/ci/cpp_ownership_exceptions.json` with these fields:

- `path`: One exact repository-relative file. Do not use globs.
- `rule`: One rule that the file triggers now.
- `sha256`: The SHA-256 of the file, with CRLF changed to LF.
- `reason`: The presentation contract, and why the capability belongs in C++.

The gate fails for changed content, deleted files, findings that no longer occur, duplicate entries and empty reasons.
An exception for one rule does not suppress a different rule.
There is no command that accepts all findings.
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
