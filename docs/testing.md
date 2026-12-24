# Tests and fixtures

This page describes the test layers of ChoscorDB and the disposable database fixtures.
It also describes the desktop performance probe.
Read [Build and run](build.md) to build the tests.
Read [Continuous integration and quality gates](ci.md) for the gates that run them.

## Test layers

| Layer | Command | Scope |
| --- | --- | --- |
| Rust | `cargo test --workspace --locked` | Engine, drivers, storage and policy. SQLite tests use real databases. |
| Property | `cargo test --workspace --locked --test "*properties"` | Rules that must be true for each input. The inputs come from `crates/test-inputs`. |
| Fuzz | `python3 scripts/ci/fuzz.py run` | Damaged input for the Rust code that reads data from files and servers. |
| Native | `ctest --preset dev` | Qt UI and bridge behavior, with the Qt `offscreen` platform. |
| Live database | `cargo test ... -- --include-ignored` | PostgreSQL, MySQL, Oracle, SQL Server, ClickHouse and DuckDB tests that need a running server or the DuckDB engine. |

Test policy in Rust.
Keep C++ tests on UI and bridge behavior.
The usual test runs skip the live PostgreSQL, MySQL, Oracle, SQL Server, ClickHouse and DuckDB tests.
These tests have the `#[ignore]` attribute and need a fixture from this page.

## Column type catalogs

`crates/core/tests/column_types/` makes sure that the app shows, edits, copies and exports each column type of each database.
Each product has a catalog in `catalogs/<product>.json`. A catalog names each column type, its header and its sample values.
For each type, the test makes a table on the server and reads the samples through the driver.
Then it compares the shown text, the exports and the edits with the stored values.

The test fails in these conditions:

- A driver crate has no catalog.
- A server offers a type that its catalog does not name.
- A type shows a wrong header or a wrong value.
- An export, a copied row or an edit changes a stored value.

To add a type, add an entry to `types`.
If the app cannot edit or export a type, give the reason in `not_editable` or `not_exportable`.
If the type does not accept a `NULL` suffix, give the reason in `no_null_suffix`.
If the app only adds rows to a product, give the reason in `inserts_only`.
If a name that the server offers is not a column type, give the reason in `not_a_column_type`.
To add a product, add its catalog to `CATALOGS` in `catalog.rs`, its connection to `servers.rs` and one test to `main.rs`.

The SQLite test and the catalog checks run without a server.
The other products use the fixtures on this page. For example, this command tests PostgreSQL:

```sh
cargo test -p choscordb-core --test column_types -- --include-ignored postgres_shows
```

To test one type only, set `CHOSCORDB_TEST_COLUMN_TYPE` to its declared type.

## Property tests

A property test makes many inputs and examines one rule with each input.
For example, the format of a statement must not change its result in SQLite.
The `cargo test` command for the workspace runs these tests.

`crates/test-inputs` makes the inputs. Use its strategies before you write a new one.
Put a property test in a file whose name ends with `properties.rs`, and use `config()` for the number of inputs and the seed.
The seed is constant, thus each run uses the same 1,000 inputs for each rule.
To search with more inputs or different inputs, set these variables:

```sh
PROPTEST_CASES=20000 PROPTEST_RNG_SEED=7 cargo test -p choscordb-sql-language --test properties
```

When a rule fails, the test prints the smallest input that it found.
Correct the engine, and add that input as a usual test.

## Fuzz tests

A fuzz test gives damaged and random input to the code and looks for a panic, a memory error or a hang.
It covers the input that ChoscorDB does not control: SQL text, server replies, server values, imported files, saved app files and database files.

- `crates/fuzz-targets/src/` contains one target for each kind of input.
- `crates/fuzz-targets/corpus/<target>/` contains the saved inputs. `cargo test -p choscordb-fuzz-targets` runs each saved input one time in some seconds.
- `fuzz/` contains the libFuzzer program. It is not part of the workspace, thus the usual builds do not compile it.

To look for new faults for 60 seconds in each target, on Linux or macOS:

```sh
python3 scripts/ci/fuzz.py run --seconds 60
python3 scripts/ci/fuzz.py run --seconds 600 sql_text value_preview
```

The first build takes some minutes. The script writes its files to `build/fuzz/`.
If the script finds a fault, it shows the panic and the path of the input.

1. Run the input again with `python3 scripts/ci/fuzz.py replay <target> <input>`.
2. Write a small test with that input in the crate that has the fault.
3. Fix the fault.
4. Copy the input to `crates/fuzz-targets/corpus/<target>/`.

The weekly run gives each target ten minutes. If it names a target, run that target on your computer for the same time.

If the fault is in a dependency, do not write about it in a public place. Tell the maintainer first.

The `postgres_server`, `mysql_server` and `sql_server` targets use a local program that acts as the server.
It sends recorded replies to the real driver, and the fuzz test changes these replies.
To record the replies of a new version, start a disposable server without encryption and run:

```sh
CHOSCORDB_FUZZ_RECORD_TARGET=postgres_server CHOSCORDB_FUZZ_RECORD_PORT=5432 \
CHOSCORDB_FUZZ_RECORD_USER=tester CHOSCORDB_FUZZ_RECORD_PASSWORD= \
CHOSCORDB_FUZZ_RECORD_DATABASE=postgres CHOSCORDB_FUZZ_RECORD_SCHEMA=shop \
CHOSCORDB_FUZZ_RECORD_FOLDER=/tmp/recorded \
cargo test -p choscordb-fuzz-targets --test record -- --ignored
```

Use sample data only, because a recording contains the data that the server sends.

To add the useful new inputs to the corpus, run `python3 scripts/ci/fuzz.py minimize`.
Then copy the small files that you want from `build/fuzz/minimized/`.

## Dialog layout guard

Each native test that links `choscordb-desktop` also links the dialog layout guard.
The guard is in `tests/desktop/dialog_layout_guard.cpp`.
It fails a test when a dialog cuts text, clips a field or a scroll area, overflows, or shows more than one primary button.

To see each dialog, set `CHOSCORDB_DIALOG_CAPTURE_DIR` to a folder and run `ctest`.
The guard writes a PNG file for each dialog to that folder.

## Keyboard and screen reader walk

`keyboard-walk` opens each screen and dialog of the application. It runs on Linux only.
The list of screens is in `tests/desktop/screens/`: `main_screens.cpp` for the window and `dialog_screens.cpp` for the dialogs.
When you add a screen or a dialog, add it to the list.

On each screen, the test makes sure of these points:

- Each control has a name for a screen reader.
- Tab, Shift+Tab and F6 together reach each control, and no control keeps the keyboard.
- A field shows its full focus ring.
- The layout comes to rest. A layout that repeats uses the processor all the time.
- Escape closes a dialog, and the focus goes back to the control that had it.
- A failure shows in one place only.

To check one screen, start the test program with the name of the screen:

```sh
QT_QPA_PLATFORM=offscreen build/dev/choscordb-keyboard-walk-tests dialogsAreNamedAndReachable:restore
```

## Pictures of the screens

`screen-pictures` takes a picture of each screen and dialog in Light and Dark. It uses the same list as `keyboard-walk`.
It compares each picture with the approved picture in `tests/desktop/screens/approved/`. It runs on Linux only.
A picture has a fixed font, fixed times and no movement. Thus two runs give the same picture.

When the test fails, it writes these files to `screen-pictures` in the build folder:

- `<name>.png` is the new picture.
- `<name>.changes.png` shows the changed pixels in pink.

If the change is not correct, fix the screen. If the change is correct, approve it and commit the new picture:

```sh
python3 scripts/dev/screen_pictures.py list
python3 scripts/dev/screen_pictures.py approve light-start dark-start
```

Without a name, `approve` approves each changed picture. Look at all of them first.
In GitHub Actions, the Linux workflow keeps the pictures of a failed run as `screen-pictures`.
To approve these pictures, download them and add `--from <folder>` to the command.

A new Qt version can draw the text differently. Then approve all the pictures in the pull request that changes the version.

## Display scaling

`screen-scaling` opens the same screens at 125% and 150%, on Linux only. On each screen, it makes sure of these points:

- No text is cut, and no control is outside its dialog or on top of a different control.
- Each thin line is sharp. A line that is not on the pixels of the display looks wide and gray.

Use `pixelFrame` to paint a border or a filled shape. It moves the edges to the pixels of the display.
The test ignores the borders that a Qt style sheet draws: table headers, scroll bars, labels and the buttons of a message box.
Qt cannot move those borders.

To see a screen at 150%, run `screen-pictures` with the same settings:

```sh
QT_SCALE_FACTOR=1.5 CHOSCORDB_SCREEN_PICTURES=/tmp/pictures \
QT_QPA_PLATFORM=offscreen:configfile=$PWD/tests/desktop/screens/large_screen.json \
build/dev/choscordb-screen-pictures-tests lightMainScreensMatch:start
```

The comparison fails, because the approved pictures are for 100%. The test writes the picture first.

## Sharded native tests

A large native test runs as more than one CTest entry, for example `modern-ui-1-of-6`.
`choscordb_add_sharded_test` in `tests/Tests.cmake` makes the entries, and `tests/desktop/sharded_test_main.h` selects the test functions.
The shards together run each test function one time.
When a shard comes near the 120-second limit under the sanitizers, increase its shard count. Do not increase the limit.

To run all the test functions in one process, start the test program without `CHOSCORDB_TEST_SHARD`.

## Rules for fixtures

- Each fixture uses disposable credentials.
  Do not use them for a different purpose.
- Each fixture listens on the loopback interface only.
- The fixtures do not change the system trust store or `~/.ssh`.
- Run fixture-backed tests with `--test-threads=1`.

## Example databases

`examples/databases/` contains a small sample dataset for manual tests.
The dataset has five customers, six products, eight orders and an `order_summary` view.

- For SQLite, run `python3 examples/databases/setup_sqlite.py`. It needs only Python 3.
- For PostgreSQL, run `docker compose -f examples/databases/compose.yaml up -d --wait`.
- The Compose project also starts an OpenSSH server for SSH tunnel tests.

Read the [example databases README](../examples/databases/README.md) for the connection values and the SSH steps.
`scripts/ci/test_example_databases.py` tests these examples.

## PostgreSQL fixture

`scripts/integration/postgres_fixture.py` manages a local PostgreSQL cluster that only this repository owns.
It has the actions `start`, `status`, `env` and `stop`.

The fixture has these properties:

- It keeps the cluster in `build/integration/postgres`. Use `--directory` to change it.
- It uses PostgreSQL from `/opt/homebrew/opt/postgresql@17/bin`. Use `--bin-dir` for a different installation.
- It listens on a free loopback port that it selects at start.
- It requires SCRAM password authentication.
- It creates a private CA and a server certificate for `localhost`.
- It creates an encrypted PKCS#12 client identity for the `tls_client` role.

The fixture writes an ownership marker, `fixture.json`, in its directory.
It refuses a directory that is not empty and has no marker.
It does not start the Homebrew service.

### Run the PostgreSQL tests

1. Install PostgreSQL 17, for example with `brew install postgresql@17`.
2. Build the native tests with `cmake --build --preset dev`.
3. Start the fixture:

   ```sh
   python3 scripts/integration/postgres_fixture.py start
   python3 scripts/integration/postgres_fixture.py status
   ```

4. Run the tests with the fixture environment:

   ```sh
   python3 - <<'PYTEST'
   import json, os, subprocess
   values = json.loads(subprocess.check_output([
       'python3', 'scripts/integration/postgres_fixture.py', 'env']))
   env = dict(os.environ, **values, CARGO_INCREMENTAL='0', QT_QPA_PLATFORM='offscreen')
   subprocess.run(['cargo', 'test', '-p', 'choscordb-driver-postgres', '--locked',
                   '--', '--include-ignored', '--test-threads=1'], env=env, check=True)
   subprocess.run(['cargo', 'test', '-p', 'choscordb-core',
                   '--test', 'postgres_disconnect', '--test', 'postgres_catalog',
                   '--test', 'postgres_features', '--locked', '--',
                   '--include-ignored', '--test-threads=1'], env=env, check=True)
   subprocess.run(['ctest', '--preset', 'dev', '--output-on-failure'], env=env, check=True)
   PYTEST
   ```

5. Stop the fixture:

   ```sh
   python3 scripts/integration/postgres_fixture.py stop
   ```

The `env` action prints the connection values as JSON.
The variables start with `CHOSCORDB_TEST_POSTGRES`.
They include the connection string, the CA path, the client identity and its password.
The marked directory stays after `stop`, so you can start the same cluster again.

The `restart` test stops and starts the fixture cluster.
It checks that the old connection fails and that a new connection works.
If an assertion fails after the stop, the test starts the cluster again.
Do not run a different fixture-backed test at the same time as `restart`.

### PostgreSQL over an SSH tunnel

The live driver suite can also connect through an SSH server that allows TCP forwarding.
The SSH server resolves the database host and port.
Before you run the tests, do these steps:

1. Set up key or agent authentication for the SSH server.
2. Add the SSH host key to your OpenSSH known-hosts file.
3. Set the SSH variables in addition to the fixture environment:

   ```sh
   export CHOSCORDB_TEST_POSTGRES_SSH_HOST=bastion.example
   export CHOSCORDB_TEST_POSTGRES_SSH_PORT=22
   export CHOSCORDB_TEST_POSTGRES_SSH_USER=operator
   export CHOSCORDB_TEST_POSTGRES_SSH_IDENTITY=/absolute/path/to/private-key
   ```

4. Run the live suite:

   ```sh
   cargo test -p choscordb-driver-postgres --test live --locked -- --ignored --test-threads=1
   ```

`CHOSCORDB_TEST_POSTGRES_SSH_IDENTITY` is optional with an SSH agent or the default OpenSSH identities.
The tests never accept an unknown host key.
The `ssh` test checks that ChoscorDB does not connect directly when the SSH server is not available.

### PostgreSQL TLS modes

The `tls_modes` test uses the fixture CA and the client identity:

```sh
cargo test -p choscordb-driver-postgres --test tls_modes --locked -- --include-ignored
```

## MySQL fixture

`scripts/integration/mysql_ci_fixture.py` starts a local MySQL 8.4 server for the live tests.
It has the actions `start` and `stop`.

The fixture has these properties:

- It keeps the server in `build/integration/mysql`. Use `--directory` to change it.
- `start` needs `--bin-dir`, the `bin` directory of a MySQL 8.4 installation.
- It listens on `127.0.0.1:33306`.
- It creates the `choscordb_test` database.
- The `root` user has the password `choscordb-test-password`.
- It writes the server log to `server.log` in its directory.

### Run the MySQL tests

1. Install MySQL 8.4, for example with `brew install mysql@8.4`.
2. Start the fixture:

   ```sh
   python3 scripts/integration/mysql_ci_fixture.py start --bin-dir "$(brew --prefix mysql@8.4)/bin"
   ```

3. Run the driver tests:

   ```sh
   cargo test -p choscordb-driver-mysql --lib --test live --test editing --test driver_contract --locked -- --include-ignored --test-threads=1
   ```

4. Run the core tests:

   ```sh
   cargo test -p choscordb-core --test mysql --test mysql_features --locked -- --include-ignored --test-threads=1
   ```

5. Run the native MySQL workspace tests:

   ```sh
   CHOSCORDB_TEST_MYSQL=1 QT_QPA_PLATFORM=offscreen build/dev/choscordb-workspace-tests
   ```

6. Stop the fixture:

   ```sh
   python3 scripts/integration/mysql_ci_fixture.py stop
   ```

If your server uses a different local port, set `CHOSCORDB_MYSQL_PORT`.
The tests create and drop objects, so use only a test database.

## Oracle fixture

The Oracle tests need a disposable Oracle Database 23ai Free server and Oracle Instant Client.
`CHOSCORDB_TEST_ORACLE` names the server as `user/password@host:port/service`.
If this variable is not set, the live Oracle tests do not run.

1. Install Oracle Instant Client 19 or later and add its directory to the library search path.
2. Start the `gvenzl/oracle-free:slim` container, with the command in the [Oracle driver page](../crates/driver-oracle/README.md).
3. Set `CHOSCORDB_TEST_ORACLE`.
4. Run the driver tests:

   ```sh
   cargo test -p choscordb-driver-oracle --locked -- --include-ignored --test-threads=1
   ```

5. Run the core tests:

   ```sh
   cargo test -p choscordb-core --test oracle --locked -- --include-ignored --test-threads=1
   ```

## SQL Server fixture

The SQL Server tests need a disposable SQL Server 2022.
`CHOSCORDB_TEST_SQLSERVER` names the server as `user/password@host:port/database`.
If this variable is not set, the live SQL Server tests do not run.

1. Start the `mcr.microsoft.com/mssql/server:2022-latest` container and create the test database, with the commands in the [SQL Server driver page](../crates/driver-mssql/README.md).
2. Set `CHOSCORDB_TEST_SQLSERVER`.
3. Run the driver tests:

   ```sh
   cargo test -p choscordb-driver-mssql --locked -- --include-ignored --test-threads=1
   ```

4. Run the core tests:

   ```sh
   cargo test -p choscordb-core --test sqlserver --locked -- --include-ignored --test-threads=1
   ```

## ClickHouse fixture

The ClickHouse tests need a disposable ClickHouse 26.12 server.
`CHOSCORDB_TEST_CLICKHOUSE` names the server as `user/password@host:port/database`. The port is the HTTP port.
If this variable is not set, the live ClickHouse tests do not run.

1. Start the server:

   ```sh
   docker run --detach --name choscordb-clickhouse --publish 127.0.0.1:8123:8123 \
     --env CLICKHOUSE_USER=choscor --env CLICKHOUSE_PASSWORD=Choscordb_test1 \
     --env CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT=1 clickhouse/clickhouse-server:26.12
   ```

2. Name the server:

   ```sh
   export CHOSCORDB_TEST_CLICKHOUSE=choscor/Choscordb_test1@127.0.0.1:8123/default
   ```

3. Run the driver tests:

   ```sh
   cargo test -p choscordb-driver-clickhouse --locked -- --include-ignored --test-threads=1
   ```

4. Run the core tests:

   ```sh
   cargo test -p choscordb-core --test clickhouse --locked -- --include-ignored --test-threads=1
   ```

## CockroachDB, YugabyteDB and TiDB fixtures

CockroachDB and YugabyteDB use the PostgreSQL driver. TiDB uses the MySQL driver.
The `compatible_servers` tests of the two drivers need one disposable server of each product.
The tests replace the tables that have a name that starts with `compatible_`.

1. Start the servers:

   ```sh
   docker run -d --name cockroachdb -p 127.0.0.1:26257:26257 cockroachdb/cockroach:latest start-single-node --insecure
   docker run -d --name yugabytedb -p 127.0.0.1:5433:5433 yugabytedb/yugabyte:latest bin/yugabyted start --background=false
   docker run -d --name tidb -p 127.0.0.1:4000:4000 pingcap/tidb:v8.5.0
   ```

2. Set the addresses:

   ```sh
   export CHOSCORDB_TEST_COCKROACHDB='host=127.0.0.1 port=26257 user=root dbname=defaultdb'
   export CHOSCORDB_TEST_YUGABYTEDB='host=127.0.0.1 port=5433 user=yugabyte password=yugabyte dbname=yugabyte'
   export CHOSCORDB_TEST_TIDB_PORT=4000
   ```

3. Run the tests:

   ```sh
   cargo test -p choscordb-driver-postgres -p choscordb-driver-mysql --test compatible_servers --locked -- --include-ignored --test-threads=1
   ```

## DuckDB engine

The DuckDB tests need the engine library that ChoscorDB downloads. They need no server.
`CHOSCORDB_TEST_DUCKDB_LIBRARY` gives the path of the library.

1. Download the engine into a directory:

   ```sh
   export CHOSCORDB_TEST_DATA_DIRECTORY=/tmp/choscordb-duckdb
   mkdir -p "$CHOSCORDB_TEST_DATA_DIRECTORY"
   cargo test -p choscordb-bridge --test driver_engine --locked -- --include-ignored
   ```

2. Set `CHOSCORDB_TEST_DUCKDB_LIBRARY` to the library in `engines/duckdb-2.0.1` of this directory.
3. Run the tests:

   ```sh
   cargo test -p choscordb-driver-duckdb --locked -- --include-ignored
   cargo test -p choscordb-core --test duckdb --locked -- --include-ignored
   ```

4. After a change in `crates/driver-duckdb/src/ffi.rs`, look for memory errors with AddressSanitizer. On Linux:

   ```sh
   RUSTC_BOOTSTRAP=1 RUSTFLAGS=-Zsanitizer=address cargo test -p choscordb-driver-duckdb \
     --target x86_64-unknown-linux-gnu --target-dir target/asan --locked -- --include-ignored
   ```

### MySQL fixtures in Docker

Some MySQL fixtures need Docker.
Each fixture starts its own containers, runs its tests and then removes the containers and keys.

| Script | What it tests | Needs |
| --- | --- | --- |
| `scripts/integration/mysql_ssh_fixture.py` | SSH public-key forwarding, host-key rejection, SSH passwords, encrypted private keys | Docker, OpenSSH, a MySQL container |
| `scripts/integration/mysql_jump_fixture.py` | SSH ProxyJump with an isolated agent and host trust | Docker, OpenSSH |
| `scripts/integration/ssh_hop_credentials_fixture.py` | Separate credentials for each SSH hop | Docker, OpenSSH |

`mysql_ssh_fixture.py` uses a MySQL container that you start.
Set `CHOSCORDB_MYSQL_CONTAINER` to the container name.
The default name is `choscordb-mysql-implementation`.
To start a container, run:

```sh
docker run --detach --rm --name choscordb-mysql-implementation \
  -e MYSQL_ROOT_PASSWORD=choscordb-test-password \
  -e MYSQL_DATABASE=choscordb_test \
  -p 127.0.0.1:33306:3306 mysql:8.4
```

Wait until `docker exec choscordb-mysql-implementation mysqladmin ping --silent` succeeds.
Then run the fixture.

## Crash and full-disk tests

`crates/crash-tests` proves that saved work survives. Run it on Linux:

```sh
python3 scripts/ci/quality.py crash-tests
```

A seed makes each sequence of saves, and also selects the stop points when a call has more than 60 of them.
Thus the same seed always gives the same test.

| Test file | Fault | Rule |
| --- | --- | --- |
| `engine.rs` | `strace` stops the process at each write of the data file, or fails that write | After a restart, tabs, connections, passwords, settings and history are the last confirmed save or the save in progress. |
| `documents.rs` | The same faults for SQL files, pins, imports, cell files and each export format | A file is the complete old version or the complete new version. |
| `full_disk.rs` | A real disk of 2 MB becomes full | The app starts and shows the saved work. Saves work again when space is free. |

A failed save must give one error that names the cause. It must never report success.
A process stop does not lose data that is in the system cache. Thus these tests do not simulate a power failure.

## Samples of released versions

`crates/storage/tests/released` has one data file for each released version, written by the storage code of that version.
The JSON file beside it is what that version read back.
`released_versions.rs` opens each sample with the present code and makes sure that nothing is lost.
Read [Version and changelog](release-macos.md#version-and-changelog) to add a sample for a release.

## SSL, SSH and network matrix

These tests make sure that a connection is safe, or that it fails with an error that names the cause.
Two levels run them.

| Level | Tests | What they need |
| --- | --- | --- |
| Light | `ssl_handshake` and `network_faults` in `crates/core/tests/`, `ssh_inspection` in `crates/driver-api/tests/` | No server. `ssl_handshake` runs on Linux only. |
| Full | `ssl_matrix`, `network_faults`, `ssh_tunnels` and `oracle_ssl` in `crates/core/tests/` | Docker, OpenSSL, OpenSSH with `sshd`. Oracle also needs Java. |

Run the full level:

```sh
python3 scripts/integration/network_matrix.py
python3 scripts/integration/oracle_ssl.py
```

- To test some servers only, give their names, for example `network_matrix.py postgres mysql`.
- To keep the servers for more than one test run, add `--hold`. It opens a shell that has the servers in `CHOSCORDB_NETWORK_MATRIX`. Leave the shell to remove the servers.
- If Docker Hub refuses a download, give a mirror, for example `--mirror mirror.gcr.io`.

The scripts make new certificate authorities, certificates and SSH keys for each run.
They delete the containers and the files at the end.

The full level examines these cases:

- Each SSL mode with a correct server and with a server without SSL.
- Each SSL mode with a wrong authority, an old certificate and a wrong host name.
- Client certificates: correct, encrypted, from a wrong authority, and with a key that does not agree.
- The user name must not leave the computer without encryption when the mode is Require or stricter.
- SSH: an unknown host key, a changed host key and a wrong user key.
- An SSH tunnel that stops during a session.
- A query that ends because of a timeout, a cancel or a lost network.
- A slow link, and a server that accepts a connection but does not answer.

SQL Server and Oracle do not take a CA file. The tests run two times: with an authority that the client trusts, and with one that it does not trust.
These tests do not run on macOS or Windows, and they do not use Azure SQL.

To add a server, do these steps:

1. Add a `Product` to `PRODUCTS` in `network_matrix.py`. Give it an image with a digest, its SSL settings and its ready command.
2. For a new driver, add an arm to `driver` and to `Target::options` in `crates/core/tests/network_support/mod.rs`.
3. Add the driver to `DRIVERS` and to `sleep_sql` in `network_faults.rs`.

## Network round-trip budgets

The `round_trips` tests count the network round trips of the PostgreSQL and MySQL drivers.
`crates/driver-api/tests/support/round_trip_proxy.rs` is a TCP proxy between the driver and the fixture.
The proxy counts the accepted connections and the turnarounds.
A turnaround is a client message that gets a server reply.

Each test compares the count with a budget constant in the test file.
For example, the PostgreSQL tests have `PAGE_BUDGET` and `SELECT_BUDGET`.
The MySQL tests have `BASELINE_CONNECT` and `BASELINE_SECOND_OPEN`.
If a change adds round trips, the test fails.
Do not increase a budget to make a test pass. Find the cause.

A server ignores a cancel request that arrives before its statement.
The `a_cancel_that_overtakes_its_statement_still_stops_it` tests delay the client messages of the first connection.
Thus the cancel arrives first. The driver must send the cancel again until the statement stops.

Run the tests with the applicable fixture:

```sh
cargo test -p choscordb-driver-postgres --test round_trips --locked -- --include-ignored --test-threads=1
cargo test -p choscordb-driver-mysql --test round_trips --locked -- --include-ignored --test-threads=1
```

The proxy itself has unit tests in `crates/driver-api/tests/round_trip_proxy.rs`.

`scripts/integration/mysql_ssh_fixture.py` records each OpenSSH call in the `ssh-calls` file of the fixture.
The `one_connect_uses_one_ssh_login` test counts the master calls (`-M`) and the calls without a control socket (`-S`).
It does not count the `-G` calls, because they only print the configuration.

## Query settings fixture

`scripts/integration/query_settings_fixture.py` tests the recovery from corrupt query settings.
It creates SQLite metadata databases with bad query preferences.
Then it runs the native `query_settings_corruption_test` binary on each database.
CTest runs this fixture as the `query-settings-corruption` test.

## Performance tests

`crates/core/tests/load` gives the engine a high load through its public API.
The tests browse, sort, filter, export and import large data, open many connections and results, cancel long queries and run long sessions.
Each test has a memory limit, so it fails when the memory grows with the data.

`CHOSCORDB_LOAD_LEVEL` sets the size of the data to `light`, `full` or `release`. The default is `light`.
Use an optimized build for `full` and `release`:

```sh
cargo test -p choscordb-core --test load --locked
CHOSCORDB_LOAD_LEVEL=full cargo test --release -p choscordb-core --test load --locked
```

`gate.py` runs the ignored tests, because they need the PostgreSQL fixture:

```sh
python3 scripts/performance/gate.py load
python3 scripts/performance/gate.py soak 10
python3 scripts/performance/gate.py app-soak build/ci/native/choscordb-desktop-probe 10
```

- The number is the duration in minutes. No workflow runs `soak` or `app-soak`, so run them by hand when you change the use of memory.
- `load` and `soak` read the server from the `CHOSCORDB_TEST_POSTGRES_` variables of the fixture.
- A test stops with an error when the engine makes no progress for 120 seconds.
- [Performance budgets](ci.md#performance-budgets) gives the levels and the baseline.

## Desktop performance probe

`tests/performance/desktop_probe.cpp` measures the desktop frontend in a Release build.
It links the production desktop library and uses a temporary metadata database.
It adds no controls to the UI.

### Build and run the probe

1. Configure a Release build with the probe:

   ```sh
   cmake --preset release -DCMAKE_PREFIX_PATH=/opt/homebrew -DCHOSCORDB_BUILD_PERFORMANCE_PROBE=ON
   ```

2. Build the probe:

   ```sh
   cmake --build --preset release --target choscordb-desktop-probe
   ```

3. Run the probe through the wrapper script:

   ```sh
   python3 scripts/performance/desktop.py build/release/choscordb-desktop-probe build/performance/report.json
   ```

`CHOSCORDB_BUILD_PERFORMANCE_PROBE` is off by default.
The native CI build turns it on, so a bridge change that breaks the probe fails CI. The `performance-app` stage runs the probe.
The probe is a plain executable, not an app bundle, on all platforms.
The probe takes the path of the JSON report. An optional second argument gives the duration of the session in minutes.
A Debug build writes a report with the status `unverified` and stops.
The script stops the probe after 600 seconds by default.
Use `--timeout` to change this limit.

### What the probe measures

`tests/performance/desktop_probe.cpp` gives the measured steps: startup, idle memory, typing latency, one million paged rows, a wide 10,000-row page and a session.
The session opens 30 tabs, runs queries, scrolls, changes tabs, opens quick search and Settings, and closes tabs.
The `session_` keys give its memory and its number of Qt objects after the warm cycles and at the end.
`phase_notify_max_ms` gives the longest event of each phase.
`phase_blocked_p90_ms` gives the 90th percentile of the longest events, one for each visit of the phase. `calibration_ms` gives the speed of the computer.
The report records memory peaks and the longest event dispatch of each phase.
For the wide result, the report has `wide_page_ready_ms`, `wide_sort_ms` and `wide_filter_ms`.
Each of these has a `_notify_max_ms` key with the longest dispatch of the step.
`wide_page_rows` gives the rows on the first page.
The engine page byte budget can stop a wide page before 10,000 rows.
The report includes the platform, the CPU, the Qt version, the build mode and the rendering backend.

`scripts/performance/desktop.py` adds times that it observes from outside the process.
These are the time to ready, the time from the shutdown marker to exit and the total time.

### Limits of the probe

- A fresh profile is not a cold-cache start.
- The first-paint time does not include process creation and loader time.
- The `offscreen` platform cannot measure displayed input latency.
- Memory samples can miss short peaks.
- The probe measures only a SQLite connection.
- The sort and the filter of the wide result use the engine result view directly.

The report lists its limitations.
A metric that is not available is unverified.
Do not report it as zero or as a pass.
