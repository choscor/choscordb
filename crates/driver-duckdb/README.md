# DuckDB driver

This crate implements the `choscordb-driver-api` contracts for DuckDB files and for DuckDB databases in memory.

## Engine library

DuckDB has no server. Its engine is a library that runs in the ChoscorDB process.
The library uses 62 to 97 MB on disk, so it is not part of the ChoscorDB package.
The connection dialog shows the download size and downloads the library when the user clicks `Download engine`.

- `src/library.rs` gives one release for each platform: the URL, the sizes and the SHA-256 values.
- The files come from the `@duckdb/node-bindings-*` packages in the npm registry. The DuckDB developers publish these packages.
- `crates/update/src/component.rs` downloads the archive, checks it and installs the library in the `engines` directory of the ChoscorDB data directory.
- The driver calculates the SHA-256 of the library again before it loads the library.
- A platform without a release gets a typed `Unsupported` error.

To use a new DuckDB version, change the releases in `src/library.rs` and run the tests on each platform.

## Unsafe code

`src/ffi.rs` is the only module with unsafe code.
It loads the DuckDB C API with `libloading` and gives safe Rust types to the other modules.

## Memory and threads

- DuckDB can use 1 GB of memory and 4 threads at most. If it needs more memory, it writes temporary files.
- The driver reads the rows in chunks and returns bounded pages.
- To cancel a query, the driver interrupts the DuckDB connection. The session stays available.

## Files

- DuckDB lets only one program write to a file. If another program has the file open, the error gives the name and the PID of that program.
- All sessions of one ChoscorDB connection share one open database.
- The read-only safety level opens the file in read-only mode.
- A backup copies the database into a new file with `COPY FROM DATABASE`. ChoscorDB has no restore for DuckDB. Open the backup file as a new connection.
- ChoscorDB does not install DuckDB extensions automatically. To add one, run `INSTALL` and `LOAD`.

## Tests

The tests need the engine library. [Tests and fixtures](../../docs/testing.md) tells you how to download it and run the tests.
The `duckdb-integration.yml` workflow runs the same tests on Linux, macOS and Windows.
