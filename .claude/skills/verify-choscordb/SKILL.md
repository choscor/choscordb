---
name: verify-choscordb
description: Launch and drive the real ChoscorDB desktop app (Qt 6 Widgets over the Rust engine) on macOS. Drive it the way a user does, through the macOS Accessibility tree. Use an isolated data directory, then capture screenshots, accessibility dumps and stored-data proof. Use to prove a UI or engine change works in the running app (connections, SQL workspace, history, navigator, quick search), not just in ctest.
---

# Verify ChoscorDB

This skill starts the real `choscordb.app` from `build/dev` and isolates its data.
It drives the app through the macOS Accessibility (AX) API with Qt object names as handles, and records evidence.
Read `features/README.md` and the matching feature file before you drive anything.

All commands run from the repository root. `V` below means:

```sh
V=.claude/skills/verify-choscordb/scripts/verify.py
```

## What this proves and what it does not

| Path | What it proves | Limits |
| --- | --- | --- |
| `verify.py` + AX (this skill, primary) | The packaged dev app, real Cocoa window, real event loop, real Rust engine and real SQLite files respond to user input: AX presses on buttons and menu items, keyboard events posted to the app's process. | Needs Accessibility and Screen Recording permission for the terminal. The window comes to the front. macOS only. |
| `ctest --preset dev` (Qt Test, offscreen) | Widget and bridge behavior with real SQLite through Rust. | The tests build `MainWindow` inside the test binary and often call widget APIs directly. That is not the user path. Use it as supporting evidence only. |
| `--smoke-test` / `--screenshot` | The app starts and paints. | Set `CHOSCORDB_TEST_DATA_DIR` (see Isolation). `--smoke-test` quits after at most 10 s. Neither drives a feature. |

Do not report a feature as verified from ctest or a startup screenshot alone.

## Isolation

- `launch` sets `CHOSCORDB_TEST_DATA_DIR` to `build/verify/runs/<run>/data`. The app keeps `choscordb.sqlite`, `diagnostics/`, saved SQL (`sql/`) and pins in that folder. The Rust engine (`resolve_data_directory` in `crates/core`) applies this override to each launch mode: a normal launch, `--screenshot` and `--smoke-test`.
- The variable can name a folder that is empty, relative or cannot be created. Then the app prints the error to stderr and exits with code 2. It does not fall back to the real data folder. A normal launch also shows the error in a dialog.
- With the override, the app does not start the native updater. Thus it does not write update consent or Sparkle preferences.
- `launch` also sets `CFFIXED_USER_HOME` and `HOME` to `build/verify/runs/<run>/home`. Keep it. macOS and Qt can write per-user files outside the data folder, for example user defaults and saved window state. CoreFoundation honors `CFFIXED_USER_HOME` (it ignores `HOME`).
- To take a quick screenshot, set the override: `CHOSCORDB_TEST_DATA_DIR=$PWD/build/verify/shot-data QT_QPA_PLATFORM=offscreen build/dev/choscordb.app/Contents/MacOS/choscordb --screenshot build/verify/shot.png`.
- `launch` records a size and mtime fingerprint of the real data dir. `doctor` and `cleanup` fail if it changed. The user can run their own ChoscorDB at the same time. Then that check can fail for a reason that is not this run. Then say so; do not hide it.
- Not isolated: the macOS keychain. `CHOSCORDB_TEST_DATA_DIR` does not change the credential service, which is fixed at build time. A profile with a saved password writes a keychain item under service `com.choscor.ChoscorDB` (`crates/credentials`). The SQLite journeys in this map store no secret (`credential_ref` is `null`). Do not tick `Save credentials in OS credential store` during verification. If a journey needs it, delete the profile in the app before cleanup. Then check the keychain with `security find-generic-password -s com.choscor.ChoscorDB -a <credential_ref>`, and report what is left. `cleanup` does not touch the keychain.
- Not isolated: the screen, the frontmost app, the global pasteboard and the mouse. The helper never uses the pasteboard or mouse clicks.
- Several runs can exist at the same time (each has its own `--run` id, home, pid and window). The helper targets windows by pid, never by app name. Do not drive the user's own ChoscorDB.

## Prerequisites

- macOS with Homebrew Qt and QScintilla (`docs/build.md`), Xcode command line tools (`swiftc`), `python3`.
- The terminal app that runs the agent has Accessibility and Screen Recording permission. `doctor` reports `accessibility tree readable` and `window on screen`. If AX fails, ask the user to grant the permission. Do not work around it.

## Build

```sh
$V build          # configures build/dev if needed, builds target choscordb, compiles the AX helper
$V build --all    # also builds all native test targets
```

`build` runs `cmake --preset dev -DCMAKE_PREFIX_PATH=/opt/homebrew` only when `build/dev/build.ninja` is missing. A cold build takes several minutes; run it in the background and wait. Do not start a second Ninja build in `build/dev` while one runs.

## Launch

```sh
$V launch [--run <id>] [--timeout 60]
```

It seeds the example SQLite database (`examples/databases/setup_sqlite.py`, five customers, eight orders, view `order_summary`) at `build/verify/runs/<run>/choscordb-demo.sqlite`.
Then it starts the binary with the isolated data folder and home, and waits until:

- the pid has an on-screen window,
- the isolated `choscordb.sqlite` exists (migrations ran),
- the AX tree shows `navigatorAddConnection`.

Then it prints JSON with `run`, `pid`, `seed`, `evidence` and `data_dir`, and writes `build/verify/current`. Later commands use the current run unless you pass `--run`. A fresh run has no connection; the feature files create what they need through the UI.

## Doctor

```sh
$V doctor
```

Read-only. Checks: the pid is this run's `build/dev` binary, and `CFFIXED_USER_HOME` and `CHOSCORDB_TEST_DATA_DIR` are in its environment. The isolated store exists, and the real data dir is unchanged. A window is on screen, and the AX tree is readable. No file in `desktop/` or `crates/` is newer than the binary (else rebuild). Run it first whenever something looks wrong.

## Drive

```sh
$V ax tree [--depth N] [--menus yes]       # JSON lines: path, role, title, description, value, identifier, frame
$V ax find  --id <objectName> [--role AXRole] [--index n]
$V ax find  --name "<accessible name>" [--role AXRole]
$V ax press --id <objectName>              # AXPress: QPushButton, QToolButton, menu buttons
$V ax focus --id <objectName>              # set keyboard focus on a widget
$V ax type  "<text>"                       # unicode key events posted to the app pid
$V ax key   cmd+a delete return escape space tab f2 cmd+return
$V ax menu  View "Quick search…"           # menu bar path by title
$V ax set   --id <objectName> --value "<text>"
$V ax activate
$V wait --id <objectName> --contains "<text>" [--timeout 15]
```

Handles:

- `--id` matches the last segment of `AXIdentifier`. Qt fills it with the object-name chain, so `--id profileSaveConnect` matches `...profileDialog...profileSaveConnect`. Prefer it. Get names from `ax tree` or from `setObjectName` in `desktop/`.
- `--name` matches `AXTitle` or `AXDescription` exactly (Qt accessible name or label text).
- `wait` polls the AX tree for an element whose title, description or value contains the text. Use it instead of `sleep`.

Rules for user-faithful input:

- To change a text field, `focus` it, then `key cmd+a delete`, then `type`. This emits `textEdited` the way a user does. `ax set` writes the value without `textEdited`, so dialog dirty-state logic does not run. Use `set` only when you say so in the report.
- Checkable buttons (sidebar tabs `sidebarConnections`, `sidebarSaved`, `sidebarHistory`, driver choices `profileDriver*`) and list rows: `focus` then `key space`. AXPress on a checkable button only toggles it and does not emit `clicked`.
- There is no click command. AX frames of Qt child widgets match their screen position, so a coordinate click is possible. Prefer `focus`, `key` and `press`.
- The QScintilla editor is `--role AXTextArea --name "SQL editor"`. Focus it, then `type`.

## Evidence

```sh
$V shot <name>                    # build/verify/evidence/<run>/<name>.png (+ -1, -2 for extra windows) and <name>.ax.jsonl
$V store --save <name> "<SQL>"    # read-only query on the isolated choscordb.sqlite, saved as <name>.json
```

Proof standards:

- Drive the real user path: buttons, menus and keys. No test hooks, no direct writes to `choscordb.sqlite`.
- Capture the action and the result: a shot before the final action (for example the filled dialog) and one after.
- Verify side effects in storage with `store`: `connection_profiles`, `query_history`, `settings`, `editor_documents`, `recent_items`. Values are JSON in the `data` column; use `json_extract`.
- Name the feature ID and the entry point in each shot name, for example `connections-create-sidebar-03-saved`.
- The engine owns all behavior, so a visible result plus the stored row is the proof. A toast alone is not.
- A journey that needs a PostgreSQL or MySQL server uses a disposable fixture from `docs/testing.md` (`scripts/integration/postgres_fixture.py`, `mysql_ci_fixture.py`) or `examples/databases/compose.yaml`. Report it as not run if the fixture is not available.

## Cleanup

```sh
$V cleanup [--run <id>]
```

It sends SIGTERM to the run's pid only if that pid still runs this build's binary (SIGKILL after 10 s).
It copies the run's `diagnostics/` into the evidence folder, writes `isolation.json`, and deletes `build/verify/runs/<run>` (isolated data folder, home and seed database). Evidence stays in `build/verify/evidence/<run>/`. It exits non-zero if the real data dir changed. Run cleanup after every failed attempt too. Never kill by process name.

## Known traps

- The app comes to the front at launch and takes keyboard focus. Do not let other work post keys while you drive. `type` and `key` go to the app pid, but a modal sheet from another app can still take focus.
- Qt item views (saved connections list, navigator tree) can show dead AX elements after their model changes. A dead element has an empty role and the frame `[0,0,0,0]`. This is Qt bug QTBUG-149612 in the Cocoa plugin up to Qt 6.11. When an AX client releases a synthesized row element, Qt deletes the accessible interface of the table or its cells. Qt 6.12 has the fix. The app cannot correct it. Use `wait` or take the screenshot as the proof for that step.
- stderr `QAccessibleList::child: Invalid index at: 0 0` and `Requested invalid tree cell: 0 0` come from the AX frame of the column of an empty list or tree. They do not show a fault.
- A stale `component-gallery` process from an earlier `ctest` run can hang preview tests. Kill only processes that you started.
- `build/verify/` is under the ignored `build/` folder. Nothing in this skill writes outside the repository except the window on screen.

## Feature map

`features/README.md` is the index. It is the maintained source for what to drive. Keep it current when the UI changes.
