<h1 align="center">
  <img src="desktop/resources/icons/app-mark.svg" alt="ChoscorDB logo" width="128">
  <br>ChoscorDB
</h1>
<p align="center">
  Fast, native SQL client. It works with SQLite, PostgreSQL, MySQL, MariaDB, Oracle, SQL Server, ClickHouse and DuckDB.
  <br />
  <a href="#about">About</a>
  ·
  <a href="https://github.com/choscor/choscordb/releases">Download</a>
  ·
  <a href="docs/README.md">Documentation</a>
  ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshot-dark.png">
    <img src="docs/images/screenshot-light.png" alt="ChoscorDB SQL editor, result grid and schema navigator" width="900">
  </picture>
</p>

## About

ChoscorDB is a database client that is fast, native and safe.
Many good SQL clients are available.
But most of them make you choose between a native app, speed with large results and safety on production databases.
ChoscorDB gives you all three.

A Rust engine runs each query and reads large results page by page.
A Qt 6 frontend gives a native window on macOS, Windows and Linux.
Passwords stay in the credential store of the operating system.
Each connection has a safety level, from no confirmation to read-only.
CockroachDB and YugabyteDB work with a PostgreSQL connection, and TiDB works with a MySQL connection.
In CockroachDB, the rows of a query result with more than 10,000 rows are read-only. Add a `LIMIT` to edit them.
A ClickHouse connection uses the HTTP interface. It runs SQL, inserts rows, and imports and exports data, but it does not edit existing rows.
A DuckDB connection opens a local file. ChoscorDB downloads the DuckDB engine one time, when you add the first DuckDB connection.
The result grid shows the exact value of each column type. If ChoscorDB cannot read a type, the cell tells you that it is unavailable.
A server connection can use SSL with a check of the server certificate, client certificates and an SSH tunnel.

## Download

Get ChoscorDB from [GitHub Releases](https://github.com/choscor/choscordb/releases).

- macOS 26 or later on Apple silicon: open the signed and notarized `.dmg` file and drag ChoscorDB to `Applications`.
- Windows x64: start the `-setup.exe` installer. It is not signed, so SmartScreen can show a warning.
- Linux x86_64: make the `.AppImage` file executable with `chmod +x`, then start it. It is not signed.

## Build from source

```sh
python3 -m pip install -r scripts/ci/requirements.txt
python3 scripts/ci/quality.py native-dependencies
python3 scripts/ci/quality.py native-build
```

[docs/build.md](docs/build.md) gives the full build procedure.

## Contributing

You can create an issue to report a bug or to ask for a change. ChoscorDB does not accept external pull requests.
[CONTRIBUTING.md](CONTRIBUTING.md) gives the full policy.

## License

ChoscorDB is licensed under GPL-3.0-or-later. See [LICENSE](LICENSE).
