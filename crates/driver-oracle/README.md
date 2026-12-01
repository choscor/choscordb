# Oracle driver

This crate implements `DatabaseDriver`, `Connection`, `ResultCursor` and `CancelHandle` from `choscordb-driver-api` for Oracle Database.
The driver id is `oracle`.
The crate owns the Oracle connection setup, statement execution, value conversion, transactions, metadata and error translation.

## Client library

The driver uses the `oracle` crate 0.6.3.
The `oracle` crate calls ODPI-C, and ODPI-C loads the Oracle Client libraries at run time.
The `odpic-sys` crate compiles the ODPI-C source into ChoscorDB.
ODPI-C has the UPL-1.0 or Apache-2.0 license.
The release notices and the SBOM record ODPI-C as a separate native package.

We examined the pure Rust `oracle-rs` crate 0.1.7 first.
It failed a live test against Oracle Database 23ai Free:

- An SQL error closed the session.
- A result of 2,500 rows stopped after 100 rows and did not report an error.
- The driver decoded `BINARY_DOUBLE` values incorrectly.

Thus the driver uses the `oracle` crate.

## Run-time requirement

The computer that runs ChoscorDB must have Oracle Instant Client 19 or later.
ChoscorDB does not include the Oracle Client libraries.

- On macOS, put the Instant Client directory in `DYLD_LIBRARY_PATH`, or copy its libraries to `~/lib`.
- On Windows, put the Instant Client directory in `PATH`.
- On Linux, put the Instant Client directory in `LD_LIBRARY_PATH`, or register it with `ldconfig`.

If the driver cannot load the Oracle Client, the connection fails with a typed error.
The error has the ODPI-C code `DPI-1047` and tells you which library is missing.

## Connection settings

A connection profile has a host, a port, a user and a password.
The default port is 1521.
The profile connects by a service name or by an SID.
`OracleService` in `choscordb-driver-api` holds this choice and validates the name.

The driver supports SSH tunnels and SOCKS proxies.
For the TLS modes `Disable` and `Prefer`, the driver uses TCP.
For the TLS modes `Require`, `VerifyCa` and `VerifyFull`, the driver uses TCPS.
TLS uses the trust configuration of the Oracle Client.
The driver rejects a root certificate file and a client certificate file with an `Unsupported` error.
The profile form rejects these files before it saves the profile.

## Features that ChoscorDB does not support for Oracle

These features return a typed `Unsupported` error or have no Oracle form:

- Backup and restore. Use Oracle Data Pump.
- Database create, rename and drop.
- The database switch.
- Rename, clone, truncate and drop actions on tables and views.

## Tests

The live tests need a disposable Oracle server and the Instant Client.
Set `CHOSCORDB_TEST_ORACLE` to `user/password@host:port/service`.
If this variable is not set, the usual test runs skip the live tests, because they have the `#[ignore]` attribute.

```sh
docker run --detach --rm --name choscordb-oracle \
  -e ORACLE_RANDOM_PASSWORD=true \
  -e APP_USER=choscordb_test -e APP_USER_PASSWORD=choscordb_test_password \
  -p 127.0.0.1:1521:1521 gvenzl/oracle-free:slim
export CHOSCORDB_TEST_ORACLE=choscordb_test/choscordb_test_password@127.0.0.1:1521/FREEPDB1
cargo test -p choscordb-driver-oracle --locked -- --include-ignored --test-threads=1
cargo test -p choscordb-core --test oracle --locked -- --include-ignored --test-threads=1
```

The `oracle-integration.yml` workflow runs the same tests on Linux.
