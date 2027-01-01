# Changelog

## [Unreleased]

- Fixed a data loss: Back up database and Export tables replaced an existing file without a question. Each export and backup now asks one time before it replaces a file.
- A file name from Browse now gets the ending of its format when you do not type one.
- When you close a dialog that you opened from the menu bar, the keyboard focus goes back to the SQL editor.
- You no longer lose staged rows when the connection drops. Reconnect keeps them, and you can then apply them. A table tab that lost its connection now has a Reconnect button, and the keyboard focus goes to it.
- Return in the file field of Import connections, Import into a table and Run SQL file now shows the preview first. Before, it started the import at once.
- The sidebar now shows new, changed and removed tables after a statement or a SQL file changes them. A refresh keeps the folders that you opened and the row that you selected.
- The app no longer stops when a field that had the focus goes away behind an open dialog.
- A SQL file that fails now says which statements stay saved and what to do next. A file that is missing, or that is not a backup, is refused before the question.
- When you close tabs or quit with changes in more than one table, the question now names the table and shows it.
- A table tab keeps its filter and its place when you change the pane, apply changes or refresh. It also reloads after an import into that table.
- A refused value stays in the cell so that you can correct it. Typing on a selected cell starts the edit, a field that you left out of a new row says "not set", and the app says when a cell cannot be changed.
- A double click on a saved connection now opens it, and the start screen has a button for the next step.
- Back up, Restore and New query now use the connection that you selected in the sidebar.
- Query history no longer shows Cancelled for a query that showed its rows.
- A running query shows its time, and a result with more pages shows how long it took.
- The safety level "Confirm writes" is now named "Confirm destructive", because it asks only before statements such as DROP, or UPDATE and DELETE without WHERE. The question names the connection.
- When you cancel Duplicate connection, no copy stays in the list. You can undo when you delete a connection folder.
- Old error messages no longer come back after a later success, and a long error in a dialog shows its advice in full.
- After a restart with many tabs, the saved query settings load again and the result area keeps its height.
- Opening a data file shows its progress, and an empty file is refused with the reason.
- The window opens in your theme. Before, it was white for a moment when you use the dark theme.
- When you close a tab with the keyboard, the focus goes to the next tab. Before, it jumped to the sidebar.
- When you undo applied changes, the message now says that the changes are undone. When an added row cannot be undone, the message says why and what to do.
- In the dark theme, the key markers in diagrams, the MySQL logo and the structure editor are easier to see.

## [0.4.0]

- Added connections for MongoDB, Redis, Valkey, Cassandra, ScyllaDB, InfluxDB, Elasticsearch and DynamoDB, with their own profile choices and logos. Browse their data, run statements in the language of the database, and edit data in the grid. The grid shows InfluxDB data but does not edit it.
- Saving the first connection of one of these databases upgrades the profile store, after which earlier ChoscorDB versions cannot open it.
- You can now open a CSV or Parquet file from the File menu, or drop it on the window, and query it as a read-only table. ChoscorDB reads the file in place with the DuckDB engine.
- Press Space on a row to open the row panel. It shows each field on its own line, and you can edit the row there. It also lists the rows of other tables that point to this row.
- The query plan now has Run and measure, which runs a query that reads data and shows the time, the rows and the share of each step.
- Folders group the saved connections in the sidebar. A pasted connection URL fills the connection form.
- Fixed Run all, which could stop after a result with more than one page of rows and still say that it completed. A run that ends early now says how many statements did not run.
- When a database without transactions saves only a part of your grid changes, the app now tells you to check the data. Before, it offered a retry.
- On macOS, each item of the app menu has an icon, the menu says Settings, and the About window shows the app logo.
- After you apply changes to rows, you can undo them from the message or with Undo. ChoscorDB shows the statements first, and it does not overwrite a row that changed after that.
- The structure editor now has undo and redo, and its tab shows a dot while changes are not applied.
- You can undo when you delete a saved connection. The saved password comes back too.
- When a server refuses the password of a saved connection, ChoscorDB now asks for it and connects again. You can save the new password at the same time.
- An SQL tab that lost its connection now has a button to reconnect.
- A new query tab no longer repeats the number of an open tab.
- When you close a query with changes, you can now save it. The file gets a name and the .sql ending without typing.
- PostgreSQL tables now show their rows in the order of the primary key, so an edited row stays in its place.
- A PostgreSQL restore that replaces objects no longer fails when an object does not exist yet.
- Error messages now say what to do next, and a failed backup, restore or import shows its cause.
- Notices no longer cover a window that opens later, and the keyboard focus stays where you worked after a window closes.
- You can now copy tables, with their rows, primary keys and foreign keys, into another open database of any supported type. Right-click a table or a list of tables in the sidebar. If the copy fails or you stop it, ChoscorDB removes the tables that it made and does not change the other tables. A list shows each difference between the two databases.
- You can now back up and restore MongoDB, Redis, Valkey, Cassandra, ScyllaDB, InfluxDB, Elasticsearch and DynamoDB from the Database menu. The backup keeps the exact stored values, their types and indexes, and the time that a value has left before it expires. A restore only adds new data. If it fails or you stop it, ChoscorDB removes what it added.
- You can now copy collections, keys, tables, measurements and indices between two connections of the same NoSQL database, between Redis and Valkey, and between Cassandra and ScyllaDB. When a copy is not possible, the dialog says why.
- Fixed ClickHouse connections that ran statements in the default database of the user, not in the database that you chose.
- When PostgreSQL requires a password that the connection does not have, the error now says so.
- Suggestions in the SQL editor now understand the query. After an alias such as `c.`, they list only the columns of that table. After `JOIN` and `ON`, they write the join condition from the foreign keys.
- A query can have parameters, such as `WHERE id = :id`. ChoscorDB asks for the values before it runs the query, and it remembers them until you close the app.
- The SQL editor has several cursors. Edit has Select next occurrence, Select all occurrences, Add cursor above and Add cursor below. Ctrl+click (Command+click on macOS) also adds a cursor.
- You can now search a value across all tables of a connection: Search data in the Database menu, or Ctrl+Shift+F. The matches show as they arrive, you can cancel at any time, and each table that was not searched is in a list with the reason.
- On Linux, the app uses about 16% less memory while you work with query results, because it returns unused memory to the system.
- Rows in Saved queries now look the same as rows in Schema & objects.
- Settings opens about two times faster.
- You can now restore a backup into an open SQLite or DuckDB database. If the restore fails, the database does not change.
- You can now back up and restore Oracle, SQL Server and ClickHouse from the Database menu, without a client tool. The backup has the tables, their rows and the other objects. If ChoscorDB cannot save an object, it names it before it writes a file.
- An Oracle, SQL Server or ClickHouse restore only creates new objects. If it fails or you stop it, ChoscorDB removes what it created, or names what it could not remove.
- Each restore for SQLite, DuckDB, PostgreSQL, MySQL and MariaDB first saves a copy of the database beside the backup file and tells you where it is, so you can go back. You can turn this off.
- A backup that fails or that you stop no longer leaves a partial file, and it no longer damages an older backup with the same name.
- Fixed restores for MySQL and MariaDB that reported success after skipped errors or with a backup file that was cut. They now fail and say why.
- Fixed MySQL backups that the same server refused to restore when it uses GTIDs.
- MariaDB backups and restores now use only the MariaDB client tools. The MySQL tools do not know each MariaDB option and object.
- MySQL and MariaDB backups now include events by default.
- The sidebar now shows the new tables after a restore.
- The confirmation before a restore, a backup or a SQL file now says what it does.
- AI assistants such as Claude Code can now read data from connections that you choose. Access is off until you turn it on in Settings > Connections, and each connection starts with no access. An assistant runs a change only after you approve that statement. It never gets your saved passwords.
- A read-only connection to MySQL or MariaDB now also rejects a statement that hides a write in an executable comment.
- A read-only connection now also rejects a query that moves a sequence forward or runs an administrative function of MySQL.
- You can now import connections from TablePlus, DBeaver and DataGrip, with their folders, SSH and SSL settings. An encrypted TablePlus export opens with its password. Before the import, the app says which passwords you must enter again.
- Previous in Value detail now goes back a full part from the last part. Before, it went back only by the length of the last part.
- Pressing Space twice on Start, Apply or Search no longer presses Cancel. The keyboard focus stays in the dialog while the work runs.
- The export dialogs line up their fields in one column, and a long export form now scrolls in a small window.
- Query history in the sidebar has a Clear history button. It keeps your selection when the list refreshes, and says so when recording is off.
- Names of tables, columns and keys are now written the same way in dialogs, diagrams, quick search and messages.
- Quick search now shows the connection and time of each past query, even for long SQL.
- Manage databases shows an error only after you type, below its field. For SQLite it explains why there is nothing to manage.
- Run all now says which statement each message belongs to. A SQLite query that reaches its time limit says "Query timed out".
- The date picker for a cell now starts at the date in the cell.
- A cancelled export, copy or backup now says so. A lost connection and a normal close no longer show an extra warning.
- Reloading a diagram no longer moves it.
- Fixed the Windows installer, which stopped on an account that had no other app installed for that account only.
- Backup and restore for PostgreSQL, MySQL and MariaDB now find the client tools that you installed, also when they are not on PATH. Before, you had to choose the tool folder on Windows, and on macOS with Homebrew.
- On Windows, a backup, a restore or an SSH tunnel no longer opens a black console window over the app.
- The title bar and the file dialogs now follow the theme that you choose in Settings, not only the theme of the system.
- On a small screen, the window no longer opens wider than the screen.

## [0.3.1]

- Exports are faster: a CSV, JSON, SQL or Excel export of a large result uses about 60% less processor work.
- A SQLite database with thousands of tables opens with much less memory work, and its lists of tables, views and indexes no longer stop with an error at about 5,000 entries.
- Closing the app or a connection now always deletes the temporary result files, and a closed result always releases its memory.
- The menu bar has a new order: File, Edit, View, Query, Rows, Database, Window and Help. Rows and Database are new, and Window now shows on Windows and Linux. Export result is in File, the SQL text commands are in Query, and Workspace recovery is in Help. Items that cannot run now are gray.
- View has new items for Saved queries, the views of a table and full screen. Database has Edit connection and Disconnect. Help opens the list of keyboard shortcuts.
- Start page, SQL workspace, Object explorer, Refresh saved connections and Query preferences are no longer in the menu bar. Quick search opens the first three. Refresh sidebar (F5) also refreshes the saved connections.
- Preferences is now Settings, Cancel query is now Stop, and Editor tabs is now All tabs.
- These shortcuts did nothing and now work: switch connection, refresh rows, next and previous view, next and previous page, export result, show results, and go to tab 1 to 9.
- Changed keys: on macOS, Complete SQL is Option+Esc, Choose columns is Option+Command+C, Replace is Option+Command+F and Show results is Control+`. On Windows and Linux, the next and previous result pages are Alt+Page Down and Alt+Page Up, and Replace is always Ctrl+H. Manage databases has no key.
- New keys: Ctrl+Tab and Ctrl+Shift+Tab change the tab from each part of the window, and F11 (Control+Command+F on macOS) changes to full screen. F1 opens the help on Windows and Linux.
- F6 and Shift+F6 go to the next and the previous area of the window: sidebar, toolbar, tabs, editor and results. Before, the keyboard could not leave the SQL editor or a grid. The commands are in View, and you can change the keys.
- Tab now leaves the number fields in a dialog, such as Port and Font size, and goes to the selected choice in a group, such as the database type. It also reaches the row filter, Add row and Export in a table tab, and the zoom buttons of a diagram.
- The blue focus ring now shows around each field. In many fields, the ring was cut and only its corners showed.
- Screen readers now read a name for each field in the dialogs.
- Error messages now tell you the next step for the type of error. For example, a wrong password, an SSL problem and a wrong SQL statement each have their own step.
- A statement without a result, such as INSERT or CREATE TABLE, no longer shows the error "invalid command input" after it succeeds.
- The borders of fields, buttons, switches, tabs and dialogs are sharp when the display scale is 125% or 150%. Before, they were wide and gray.
- An open confirmation box no longer keeps the processor busy.
- Copy, Paste, Undo, Redo, Select all and Find now act on the part of the window that has the focus. Copy works in table data, Find goes to the row filter in a table tab, and Save opens the review of the table changes.
- The right-click menu of a row is shorter. Set value, Quick filter, Copy as and View as JSON are submenus.
- Each shortcut that you can change in Settings > Keyboard shortcuts can now be saved. A key that you already use stays with your command when a new command has the same default key.
- Added ClickHouse connections with their own profile choice and logo. Browse databases, tables, views, materialized views, dictionaries and functions, run and cancel SQL and scripts, change objects with DDL, insert rows, import and export files, and show query plans and table diagrams. SSL, SSH tunnels and proxies work.
- ClickHouse has no transactions, and its primary keys are not unique. Thus the grid inserts rows but does not edit or delete existing rows. ClickHouse has no foreign keys, so its diagrams have no links. Backup is not available for ClickHouse.
- For ClickHouse, the questions before you disconnect or close do not mention a rollback, and the Structure view of a table has no Triggers tab.
- Added DuckDB connections with their own profile choice and logo. Open a `.duckdb` file or an in-memory database, browse and edit tables, import and export data, change table structures, and show DDL, ER diagrams and query plans. A backup copies the database into a new file.
- DuckDB uses a separate engine, so ChoscorDB stays small for everyone else. The connection dialog downloads it one time (20 to 29 MB) after you click Download engine, shows the progress and checks the file before it installs it.
- The query plan fits each column to its text and hides the columns that a database does not supply.
- Added SQL Server and Azure SQL connections with their own profile choice and logo. Run scripts with `GO` batches, browse and edit tables, import files, change table structures, and show DDL, ER diagrams and query plans. No client library is necessary.
- Saving the first ClickHouse, DuckDB or SQL Server connection upgrades the profile store, after which earlier ChoscorDB versions cannot open it.
- PostgreSQL connections now work with CockroachDB: a table opens, its DDL shows and the schema has its ER diagram. YugabyteDB is also tested.
- MySQL connections now open table data on TiDB. TiDB cannot enforce read-only sessions, so a TiDB connection with the read-only safety level does not open and says why.
- Test connection now also checks that the server can open a read-only session when the safety level is read-only.
- PostgreSQL query results no longer say "rows affected" with a wrong count for a SELECT.
- Fixed a crash when a PostgreSQL-compatible server returns catalog data that ChoscorDB does not expect. It now shows an error.
- The connection dialog has tabs for General, SSL, SSH tunnel, and Labels and safety. The type and the name stay above the tabs.
- Set up SSL in the connection dialog: turn on Use SSL, choose Require, Verify CA or Full verification, and select a CA file, a client certificate and a client key. PEM files and PKCS#12 files work.
- A connection that has a CA file now trusts only the authorities in that file, not also the system certificates. SSL failures say what is wrong and what to change.
- A failed connection now says why: the host is unknown, the port refuses the connection, the server does not answer, or the port belongs to a different server type. SSH failures say if the host key is not trusted, if it changed, or if the server refused the sign-in.
- A connection that the server or the network drops now shows as disconnected, also during a query.
- Fixed PostgreSQL: the query after a timeout or a stop could fail with "current transaction is aborted".
- Fixed PostgreSQL, MySQL and MariaDB: a query that you stopped just after its start could continue on the server, and the connection could close.
- A client certificate that the server refuses, or a client key that does not belong to the certificate, now has a clear error.
- The selected tab in the connection dialog, the sidebar and the result area is easier to see in Dark.
- Errors in dialogs now have more space and rounded corners.
- Fixed a new connection that had the title of an edited one and empty label and safety choices, focus that moved after a connection test, a success message that showed with a connection failure, and a Tab key that did not follow the order of the fields.
- Undo and redo staged grid changes with toolbar buttons, Ctrl+Z and Ctrl+Shift+Z, or the Edit menu, in SQL results and object data. This includes cell edits, NULL, paste, added, duplicated, deleted and restored rows, and Discard. Applied changes are saved in the database and cannot be undone.
- Each failure now shows one time and says what failed and what to do next. A failed command, connection or file shows one notification that stays until you close it, instead of a dialog or a line in Messages. A failed query stays in Messages, and a failed filter shows below the filter bar and keeps the previous result.
- A filter error now names the wrong column or part and tells you how to correct it, without internal SQL, and the filter field gets a red border. The filter bar shows only while Results is open.
- A deleted row is now red in each cell, and one continuous line crosses it. A selected or hovered cell keeps the color of its change in a deeper shade.
- A changed cell shows only its fill, without a border on its left.
- The status line now fills the full width of the result pane.
- Fixed query tabs that stayed disconnected after a restart when you opened their connection again.
- Fixed all saved connections that disappeared after an update when one of them used a password file or a password command from ChoscorDB 0.1.4 to 0.1.6. The connections show again. Enter the user name and the password of that connection one time.
- ChoscorDB now starts and shows your tabs and connections when the disk is full.
- An error about a full disk, a damaged data file or data from a newer ChoscorDB version now says so and tells you what to do.
- A SQL file that you import into Saved queries is now complete or not there, also when ChoscorDB stops during the import.
- When an export of more than one table fails, the error now names the correct table.
- Fixed a crash when you use Toggle block comment on a line that has only spaces.
- Importing a CSV file now keeps empty text apart from NULL: a quoted field is always text, and only a field without quotes can be NULL. In a file with one column, an empty line is NULL when the NULL text is empty.
- Format SQL and Minify SQL now keep the `/` line between two selected Oracle statements, so the statements stay separate.
- Fixed the row limit for a SELECT that ends with a closing parenthesis, such as `SELECT count(*)` or `WHERE id IN (1, 2)`. The limit went before the parenthesis, so the query failed.
- Fixed a crash when you use Toggle line comment on lines that start with a no-break space.
- Fixed SQL scripts for databases other than SQL Server in which an array subscript such as `a[b[1]]` joined the next statement to the first one.
- Format SQL no longer puts a name such as `go` alone on a line, where SQL Server reads it as a batch separator. When a format would change the meaning of the SQL, the text stays the same and an error tells you why.
- SQL INSERT statements for SQLite now write a whole REAL number with a decimal part, so SQLite does not store it as an INTEGER.
- Each column type now shows, edits and exports its exact value, or says that the value is not available. An invalid value that you type into the grid shows the reason, and the cell keeps its value.
- Query results from PostgreSQL tables with short type names, such as int4 or bool, can now be edited.
- The grid, the copied text, the filters and the exports now write a decimal number in the same way, such as 0.1 and not 0.10000000000000001.
- When a connection ends while the server saves grid edits or an import, the app now tells you to check the data, because the server can have the changes. Before, it offered a retry that could write the rows twice.
- A SQL file that loses its connection now stops and says so. Before, a run that continues after errors reported that it finished.
- A dialog of an export, import, SQL file or backup no longer locks the app when its connection closes.
- An internal fault now shows an error, and the app stays open.
- A reply from a MySQL server that is not valid now shows an error, and the app stays open.
- One failed save of the open tabs no longer stops the automatic save.
- Long SQL scripts are faster: a script with 40,000 statements took 8.8 seconds to split and now takes 0.02 seconds.
- A restore of a MySQL or MariaDB backup no longer runs the client commands in the file, such as shell commands.
- Names and text from a database server now always show as plain text in labels and tooltips, so they cannot load an image from the network.
- On macOS and Linux, only your user account can now read the local data file with the connection profiles and the query history.
- Updated Qt from 6.8.3 to 6.12.1, because Qt 6.8.3 has known security problems.
- Fixed PostgreSQL on macOS: when the server closes a new connection at once, the error now says so and tells you what to check. Before, it said only that the connection could not be configured.

## [0.2.1]

- Added Oracle Database connections with their own profile choice and logo. A connection profile connects by service name or by SID, through TCP or TCPS, an SSH tunnel or a SOCKS proxy. Oracle connections need Oracle Instant Client 19 or later.
- Saving the first Oracle connection upgrades the profile store, after which earlier ChoscorDB versions cannot open it.
- Edit a table structure on its object tab: change columns directly in the Columns grid or as compact rows of fields, design new tables, and review the SQL before it runs.
- The navigator can create, rename and drop databases, list and edit triggers, truncate and clone tables, copy object scripts, start new objects from templates, and show an ER diagram of a full schema.
- Import CSV and JSON files into tables, export tables, views and results to CSV, JSON, SQL or Excel workbooks, and back up and restore databases with the client tools.
- The result grid can sort by several columns, hide and choose columns, paste cell blocks, set one value in many rows, copy rows as CSV, Markdown, HTML, SQL INSERT or JSON, and preview JSON, image, PDF and geometry values.
- The SQL editor can format and minify SQL, toggle comments, limit SELECT rows, show a query plan without running the statement, run a SQL file with stop, continue or transaction modes, and show one result tab for each statement.
- Tag connections by environment and color, set a safety level, see the tags on tabs, and switch the database of a SQL tab with Ctrl+K.
- Saved queries can be grouped in folders, sorted, dragged between folders and imported by dropping .sql files. A move never replaces an existing file.
- The SQL toolbar now keeps only Run, the row limit and query options; the other commands are in the menus with their shortcuts.
- On/off settings now use switches, the app icon uses the Lucide paw print, and input fields have smooth rounded borders.
- Fixed a restored window that could open taller than the screen, clipped form captions, and a new tab on a live connection that showed as disconnected.
- Updated url to 2.5.9 to address the RUSTSEC-2026-0592 advisory.

## [0.2.0]

- ChoscorDB now uses the Cloudflare Kumo design: blue brand controls, the Inter font, Phosphor icons and larger controls, rows and table cells, in Light and Dark.
- Query, panel, export and connection-test status now come from one set of state machines in the engine. Each screen shows the same busy, empty and failure states, and each failure message ends with a recovery hint.
- A query that fails because its connection closes now stays red and shows the error, also after the disconnect.
- Saved SQL, query history and the object explorer now show a placeholder and a notification when they cannot load, and a separate message when a filter matches nothing.
- Object reads that time out now show `Cancelling…` before the failure, and queued queries end when their connection fails.
- Pinned objects and the query history now show a failed placeholder when they cannot load, and grid change failures and SSH host key steps show their status with a recovery hint.
- An export that finishes while you cancel it now completes and closes normally.
- On Windows and Linux, update failures now show a notification and a status line in the `Updates` menu, with a recovery hint, instead of a dialog. A downloaded update stays ready to install after a later update check.
- Quick search and the object explorer now show a placeholder when nothing matches or when content cannot load.
- The connection dialog now shows profile load, save, delete and connect status from the engine. A save or delete whose list refresh fails says that the change is stored.
- Updated rusqlite to 0.41 and rustix to 1.1.6 to address the RUSTSEC-2026-0459 and RUSTSEC-2026-0486 advisories.

## [0.1.11]

- Added MariaDB 10.11+ connections with their own profile choice and icon, including sequences, system-versioned tables with Current, As of and All history views, JSON values, and ed25519 accounts. A MySQL connection to a MariaDB server (or the reverse) still connects and shows a notice suggesting the matching connection type.
- Scripts in MariaDB connections now ask for confirmation before running `/*M! ... */` executable comments.
- Saving the first MariaDB connection upgrades the profile store, after which earlier ChoscorDB versions cannot open it.
- Made remote PostgreSQL and MySQL connections faster with fewer network round trips for result pages, object data and metadata.
- Large result pages now prepare off the UI thread, so the window stays responsive while they load.
- The navigator now loads objects on a separate database session, so expanding a node does not wait for a running query.
- The navigator now shows the saved objects of a connection profile at once, and then replaces them with current objects.
- SSH tunnels of one connection now share one SSH login on macOS and Linux, and send a keepalive every 30 seconds.
- Each SQL editor tab now keeps its own connection. To change it, right-click the tab and choose Change connection.
- The editor toolbar now has one Run button for the statement at the cursor, with a menu for Run all. Query > Run all (Ctrl+Shift+Return, or Command+Shift+Return on macOS) runs every statement in the editor.
- Removed the manual transaction mode and its Commit and Rollback commands. Run `BEGIN`, `COMMIT` and `ROLLBACK` in the SQL editor instead. Grid changes cannot be applied while a transaction is open.
- Added keyboard shortcuts for result grid edits, such as add, duplicate, delete and restore rows, set NULL, edit a cell, and apply or discard edits. Change them in the Result grid group of Preferences > Keyboard shortcuts.
- Navigator rows, notifications and the status line now show load and failure status as inline text.
- Interface icons now use the upstream Lucide icon set, and the MySQL logo uses the devicon artwork.
- Document tabs show their close button on hover, sidebar section headers share one style, and menu bar menus no longer show icons.
- Fixed uneven spacing around section separators in dialogs, and fields in Preferences that did not grow with the dialog.
- Updated tokio and ctutils to address the RUSTSEC-2026-0385 and RUSTSEC-2026-0386 advisories.

## [0.1.10]

- Refreshed the interface with an orange brand palette, compact 4px sizing, flat sidebars, segmented pane tabs, and consistent hover and selection highlights.
- Set all interface text in the bundled Geist and Geist Mono fonts, so every platform renders the same typeface at a larger, more readable scale.
- Improved responsiveness with large navigator trees, pins, quick search, and result pages with large selections.
- Show long text cells as a single-line preview in result grids while keeping the full value for editing and copying.
- Aligned dialogs, menus, and status messages on one consistent design.
- Fixed a failed sidebar or quick-search history request being mistaken for a failed workspace save or shutdown flush.
- Fixed document tab titles eliding and confirmation dialogs scrolling when their text fits.
- Fixed a separator line appearing under the macOS title bar.
- Fixed SSH host key approval on Windows rejecting every known-hosts file path.

## [0.1.9]

- Added a side sheet for editing result cells.
- Added quick filters for Object Data cells.
- Unified workspace status lines with paging, execution information, and full status details.
- Made notification feedback easier to read and keep available.
- Improved sidebar scrolling and section spacing.
- Corrected PostgreSQL shutdown errors being reported as query errors instead of disconnected connections.
- Fixed repeated cancellation of PostgreSQL object reads interrupting an existing transaction or SQL cursor.
- Fixed Preferences failing to load during startup or staying unable to save after appearance settings load.

## [0.1.8]

- Added signed update checks and installation for Windows and Linux, with a per-user Windows installer.
- Added syntax-colored JSON views for cells, rows, and result pages.
- Improved viewing, copying, and exporting binary and unfamiliar database values, including PostgreSQL text fallbacks.
- Added expandable sidebar pins and more compact schema object columns.
- Improved relationship diagram navigation and layout for dense schemas.
- Show workspace recovery failures in window notifications.
- Fixed recent-object navigation when quick search reopens immediately after closing tabs.
- Fixed navigation becoming available too early or staying blocked when object-data tabs have overlapping activity.
- Fixed Windows installer staging-directory replacement and failure dialogs during silent installation and update rollback.

- Added local diagnostics with a Help action to review and export a privacy-safe ZIP manually.
  Reports include bounded typed events, UI stalls, memory trends, and unclean-exit evidence.
  They do not include SQL, result data, raw crash reports, or stack traces. A stale run
  marker indicates an unclean exit; it cannot distinguish a crash from a force quit or
  power loss. Native crash signatures are unavailable in this release.

## [0.1.7]

- Added quick search for connections, database objects, and open workspaces with Cmd/Ctrl+P.
- Added sidebar pins for database and schema objects, and support for showing multiple saved connections.
- Added table and view rename and drop actions from the navigator, and hide PostgreSQL system schemas by default.
- Simplified new connection setup and TLS options, with clearer connection timeout handling.
- Added SQL target status in the result footer and refined navigation and workspace controls.
- Prepared native Windows and Linux release packages alongside the macOS release workflow.

## [0.1.6]

- Added a JSON row inspector for query results and one-hop relationship diagrams
  for database objects.
- Added typed result cells and foreign-key navigation for supported databases.
- Refined desktop components, object tab titles, and macOS title bar spacing.
- Improved the update action when an update is ready to install.

## [0.1.5]

- Simplified result filtering to a single SQL condition input.
- Improved recent query history with clearer SQL previews, connection details,
  status, and timestamps.
- Refined connection dialogs, workspace navigation, and feedback across Light
  and Dark themes.
- Improved the object DDL viewer with line numbers and updated desktop styling.

## [0.1.4]

- Expanded connection profiles with TLS settings, SOCKS proxies, SSH jump hosts,
  inline private keys, and host-key trust prompts.
- Improved database authentication and connection timeout handling for MySQL and
  PostgreSQL, including SSH credential storage options.
- Added transaction controls and idle transaction handling across database
  workspaces.
- Added typed SQL result filters and refined result-table editing, headers, and
  workspace navigation.

## [0.1.3]

- Refined dialogs, menus, selects, and tooltips so they stay contained within
  their workspace, with stronger nested-modal focus and keyboard handling.
- Improved result-table presentation and editor completion behavior across the
  desktop interface.
- Updated the application mark to a white paw print on the ChoscorDB orange
  gradient.

## [0.1.2]

- Added full-result filtering and type-aware sorting across SQL Results and
  Object Data, integrated with paging, copying, and export.
- Added staged row duplication for editable results, preserving the existing
  review-before-apply workflow.
- Added explicit SSH agent, public-key, and password authentication, including
  optional secure storage for SSH passwords and passphrases.
- Added passwordless database authentication support and strengthened
  cross-platform test reliability.

## [0.1.1]

- Added MySQL connections with TLS verification and optional SSH tunneling.
- Added MySQL browsing, query execution, transactions, editable results, multiple
  result sets, stored procedures, and bounded disk-backed result paging.
- Refreshed the desktop workspace, navigation, previews, icons, and native macOS
  title bar behavior.
- Updated build and quality tooling, plus GitHub release-draft handling.

## [0.1.0]

- SQLite and PostgreSQL workspaces with saved connection profiles, query history,
  editor preferences, and recovery of unsaved SQL buffers.
- Apple Silicon macOS packaging and authenticated, user-approved updates.
- Downloads and the Sparkle update feed hosted on GitHub Releases.
- A white Lucide database-zap app icon on a green background.
- New application identity `com.choscor.ChoscorDB`. Existing development data and
  credentials are left untouched; this release starts with a fresh profile.
