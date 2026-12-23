# MySQL and MariaDB adapter

This crate implements the `choscordb-driver-api` contracts for MySQL. The
`mysql_async` client types stay inside the adapter. The common contracts do not
require PostgreSQL-style portals.

The adapter uses a copy of `mysql_async` in `third_party/mysql_async`. The copy
keeps the upstream licenses, and `CHOSCORDB_PATCH.md` describes the local delta.
The workspace root patches `mysql_async` for the full dependency graph.

`MariadbDriver` (id `mariadb`) shares this implementation through `Flavor`. The
MariaDB flavor maps sequences and system-versioned tables in the catalog, edits
and reads the history of system-versioned tables, and decodes columns with a
`json_valid` check as JSON. Each driver connects with its own flavor and reports a
notice when the server is the other product. Accounts that require MariaDB's
`parsec` plugin fail with an authentication error; `ed25519` accounts connect.

TiDB uses `MysqlDriver`. The driver finds TiDB from the server version and then
uses the `Tidb` flavor. TiDB does not enforce read-only transactions, so a table
opens in a usual transaction, and the driver refuses a read-only session instead of
giving a false guarantee. The `compatible_servers` test covers TiDB.

The shared driver conformance tests run against a disposable fixture:

```sh
cargo test -p choscordb-driver-mysql --test driver_contract -- --ignored
```

The fixture uses `127.0.0.1:33306` (override with `CHOSCORDB_MYSQL_PORT`), database
`choscordb_test`, user `root`, and the repository's test-only password. See
`scripts/integration/mysql_ci_fixture.py` for fixture setup.

To run the same suites, plus the MariaDB-only tests, against MariaDB 11.4:

```sh
python scripts/integration/mysql_ci_fixture.py start --flavor mariadb --bin-dir "$(brew --prefix mariadb@11.4)/bin"
CHOSCORDB_MARIADB_PORT=33307 cargo test -p choscordb-driver-mysql --lib --test live --test editing --test driver_contract --test mariadb -- --include-ignored --test-threads=1
```
