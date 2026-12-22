# ClickHouse driver

This crate implements the `choscordb-driver-api` contracts for ClickHouse.

## Protocol

The driver uses the HTTP interface of ClickHouse. The usual port is 8123, or 8443 with TLS.
It sends requests with the `hyper` crate, so ChoscorDB needs no ClickHouse client library.
TLS uses the TLS library of the operating system.

## Sessions

- One ChoscorDB connection is one ClickHouse session. Thus `USE`, `SET` and temporary tables stay available between statements.
- The server ends a session that is not used for one hour. If the session had its own settings, database or temporary tables, the next statement returns an error that says so. If not, the driver opens a new session.
- The driver divides a script into statements and runs them one after the other.
- To cancel a statement, the driver sends `KILL QUERY` on a second connection. The session stays available.
- The driver writes the rows to temporary disk storage and reads them back in bounded pages.
- If the server fails after it sent some rows, the statement fails with the error of the server.

## Transactions and edits

- ClickHouse has no transactions. Manual commit returns an `Unsupported` error. The questions before a disconnect do not mention a rollback.
- ClickHouse has no triggers. The Structure view has no Triggers tab.
- A ClickHouse primary key is not unique. Thus the grid inserts rows, but it does not edit or delete them.
- The driver puts the new rows of one save into one `INSERT` for each set of columns. If an `INSERT` fails, the rows of the earlier ones stay, and the error gives their number.

ChoscorDB has no ClickHouse backup and restore. Use the `BACKUP` statement.

## Tests

The live tests need a disposable ClickHouse server.
Set `CHOSCORDB_TEST_CLICKHOUSE` to `user/password@host:port/database`.
[Tests and fixtures](../../docs/testing.md#clickhouse-fixture) gives the commands.
The usual test runs skip the live tests, because they have the `#[ignore]` attribute.

The `clickhouse-integration.yml` workflow runs the same tests on Linux.
