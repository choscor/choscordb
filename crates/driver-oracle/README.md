# Oracle driver

This crate implements the `choscordb-driver-api` contracts for Oracle Database.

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

TLS uses the trust configuration of the Oracle Client.
Thus the driver rejects a root certificate file and a client certificate file with an `Unsupported` error.
Through an SSH tunnel or a proxy, the Oracle Client connects to a local port and cannot check the host name of the server.
Thus the driver rejects `VerifyFull` with a tunnel or a proxy. Use `VerifyCa`.

ChoscorDB has no Oracle backup and restore. Use Oracle Data Pump.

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
