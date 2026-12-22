# SQL Server driver

This crate implements the `choscordb-driver-api` contracts for SQL Server and Azure SQL.

## Client library

The driver uses the `mssql-tds` crate 0.5.
Microsoft writes this crate in Rust. It has the MIT license.
It speaks the TDS protocol directly and encrypts with the TLS library of the operating system. Thus ChoscorDB needs no ODBC driver and no other client library.

## Sessions

- One worker owns the TDS connection of a session. It runs one command at a time.
- To cancel a command, the worker sends an attention signal. The session, its transaction and its temporary tables stay available.
- If the server does not confirm the signal in 5 seconds, the driver closes the connection and returns an error that says so.
- The driver divides a script into batches at each `GO` line. `GO 5` runs its batch 5 times.
- The driver writes the rows to temporary disk storage and reads them back in bounded pages.

## Connection settings

- The driver uses SQL Server authentication: a user name and a password.
- If you do not enter a database, the driver opens `master`.
- TLS uses the system certificates. Thus the driver rejects a root certificate file and a client certificate file with an `Unsupported` error.
- `VerifyCa` is also `Unsupported`, because the client library always checks the host name with the certificate. Use `VerifyFull`.
- When `Prefer` is set, the login is encrypted. The remaining data is encrypted only if the server requires it.

ChoscorDB has no SQL Server backup and restore. Use the `BACKUP DATABASE` statement.

## Tests

The live tests need a disposable SQL Server.
Set `CHOSCORDB_TEST_SQLSERVER` to `user/password@host:port/database`.
The test database must have a UTF-8 collation, because the shared driver tests write text into `VARCHAR` columns.
The usual test runs skip the live tests, because they have the `#[ignore]` attribute.

```sh
docker run --detach --rm --name choscordb-sqlserver \
  -e ACCEPT_EULA=Y -e MSSQL_PID=Developer -e MSSQL_SA_PASSWORD=Choscordb_test1 \
  -p 127.0.0.1:1433:1433 mcr.microsoft.com/mssql/server:2022-latest
docker exec choscordb-sqlserver /opt/mssql-tools18/bin/sqlcmd -C -S localhost -U sa -P Choscordb_test1 \
  -Q "CREATE DATABASE choscordb_test COLLATE Latin1_General_100_CI_AS_SC_UTF8"
export CHOSCORDB_TEST_SQLSERVER=sa/Choscordb_test1@127.0.0.1:1433/choscordb_test
cargo test -p choscordb-driver-mssql --locked -- --include-ignored --test-threads=1
cargo test -p choscordb-core --test sqlserver --locked -- --include-ignored --test-threads=1
```

The `sqlserver-integration.yml` workflow runs the same tests on Linux.
