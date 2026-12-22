# Connections

A user creates a saved connection profile for a SQLite file, PostgreSQL, MySQL, MariaDB, Oracle or SQL Server database, and saves it.
The user sees it in the sidebar Connections list.
The user selects it to show it in the object navigator and use it in the SQL workspace.

## Sub-features

- `connections-open` opens the connection dialog (`profileDialog`) from each entry point.
- `connections-create-sqlite` saves a SQLite profile with a name and a file path.
- `connections-save-connect` saves and sets the profile on the current SQL tab.
- `connections-list` shows the saved profile in `savedConnections`.
- `connections-select` toggles the profile into the object navigator.
- `connections-ssl` sets SSL for a server profile on the `SSL` tab (`profileTabSsl`).
- `connections-server` creates a PostgreSQL or MySQL profile (needs a disposable server fixture).

## How to get to it (user POV)

- Choose the `+` button (accessible name `New connection…`) in the sidebar Connections header.
- Choose `File > New connection…` in the menu bar.
- Choose a saved row in the sidebar Connections list to select it.

## Driving it with verify.py

Preconditions:

- `$V doctor` is all `ok`. The run has no connection (`$V store "select count(*) n from connection_profiles"` gives `0`).

- **Open dialog (sidebar).** Choose `+`. Run `$V ax press --id navigatorAddConnection`, then `$V wait --id profileSaveConnect --contains "Save & connect"`. The dialog shows; the Type row has `profileDriverPostgres`, `profileDriverMysql`, `profileDriverMariadb`, `profileDriverOracle`, `profileDriverSqlite`.
- **Open dialog (menu).** Alternative entry: `$V ax menu File "New connection…"`, then the same `wait`.
- **Choose SQLite.** Run `$V ax focus --id profileDriverSqlite` and `$V ax key space`. The `profilePath` field (`Database file`) and `profileReadOnly` show; the host rows hide.
- **Enter name and file.** Run `$V ax focus --id profileName`, `$V ax key cmd+a delete`, `$V ax type "Verify demo"`, then `$V ax focus --id profilePath`, `$V ax key cmd+a delete`, `$V ax type "$SEED"`. `$V ax find --id profilePath` shows the path as `value`.
- **Tabs.** `profileTabGeneral`, `profileTabSsl`, `profileTabSsh` and `profileTabLabels` select the settings group. SQLite shows only `General` and `Labels and safety`. The type and the name stay above the tabs.
- **SSL.** For a server type, press `profileTabSsl`, then `profileTlsEnabled` (`Use SSL`). `profileTlsMode`, `profileTlsClientIdentity` and `profileTlsClientKey` show. `profileRootCertificate` shows for `Verify CA` and `Full verification`.
- **Before shot.** Run `$V shot connections-create-sidebar-02-filled`.
- **Save and connect.** Choose `Save & connect`. Run `$V ax press --id profileSaveConnect`. The dialog closes. `$V wait --id savedConnections --contains "Verify demo"` and `$V wait --id queryConnectionButton --contains "Verify demo"` both pass. A toast reads `Connected`
- **Select in sidebar.** Run `$V ax focus --id savedConnections --role AXList` and `$V ax key space`. The row description changes from `Hidden from the object navigator` to `Shown in the object navigator`, and `databaseNavigator` gets a `Verify demo` root.
- **Proof.** Run `$V shot connections-create-sidebar-03-saved` and `$V store --save connections-create-sidebar-04-profiles "select id, json_extract(data,'$.name') name, json_extract(data,'$.configuration') configuration, json_extract(data,'$.credential_ref') credential_ref from connection_profiles"`. One row: name `Verify demo`, driver `sqlite`, the seed path, `read_only` false, `credential_ref` null.

## Gotchas

- After `Save & connect` the status line reads `Run a query to see results.` If it reads `Disconnected`, the connection did not complete.
- Server profiles need `scripts/integration/postgres_fixture.py`, `mysql_ci_fixture.py` or `examples/databases/compose.yaml`. Do not save credentials; `SKILL.md` gives the keychain rule.
- `Test connection` (`profileTest`) and `Save connection` (`profileSave`) are not yet in this recipe.
