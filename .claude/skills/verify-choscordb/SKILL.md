---
name: verify-choscordb
description: Launch and drive the real ChoscorDB desktop app (Qt 6 Widgets over the Rust engine) on macOS the way a user does. It drives the macOS Accessibility tree with an isolated data directory. It captures screenshots, accessibility dumps and stored-data proof. Use to prove a UI or engine change works in the running app (connections, SQL workspace, history, navigator, quick search), not just in ctest.
---

# Verify ChoscorDB

This skill starts the real `build/dev/choscordb.app` with isolated data. It drives the app through the macOS Accessibility (AX) API with Qt object names as handles, and records evidence.
Read `features/README.md` and the matching feature file before you drive anything.
Run all commands from the repository root with `V=.claude/skills/verify-choscordb/scripts/verify.py`.

## What this proves

| Path | What it proves | Limits |
| --- | --- | --- |
| `verify.py` + AX (primary) | The dev app, its Cocoa window, the Rust engine and real SQLite files respond to user input. | macOS only. Needs Accessibility and Screen Recording permission for the terminal. |
| `ctest --preset dev` | Widget and bridge behavior with real SQLite. | Tests call widget APIs directly. Supporting evidence only. |
| `--smoke-test` / `--screenshot` | The app starts and paints. | Drives no feature. |

Do not report a feature as verified from ctest or a startup screenshot alone.
If AX fails, ask the user to grant the permission. Do not work around it.

## Commands

```sh
$V build [--all]                 # configure build/dev if needed, build the app (and tests), compile the AX helper
$V launch [--run <id>]           # isolated data and home, seed DB; prints run, pid, seed and data_dir as JSON
$V doctor                        # read-only isolation and freshness checks; run it first when something looks wrong
$V ax tree [--depth N] [--menus yes]
$V ax find  --id <objectName> [--role AXRole] [--index n]
$V ax find  --name "<accessible name>" [--role AXRole]
$V ax press --id <objectName>
$V ax focus --id <objectName>
$V ax type  "<text>"
$V ax key   cmd+a delete return escape space tab f2 cmd+return
$V ax menu  View "Quick search…"
$V ax set   --id <objectName> --value "<text>"
$V ax activate
$V wait --id <objectName> --contains "<text>" [--timeout 15]
$V shot <name>                   # PNG and AX dump in build/verify/evidence/<run>/
$V store --save <name> "<SQL>"   # read-only query on the isolated choscordb.sqlite
$V cleanup [--run <id>]          # stop this run's pid, keep evidence, delete the run folder
```

A cold `build` takes several minutes. Run it in the background. Do not start a second Ninja build in `build/dev`.
Run `cleanup` after each attempt, also after a failure. Never kill a process by name.
`doctor` and `cleanup` fail if the real data folder changed. If the user runs their own ChoscorDB at the same time, say so. Do not hide it.

## Handles and user-faithful input

This section is the one copy of the input rules. The feature files refer to it.

- `--id` matches the last segment of `AXIdentifier`, which Qt fills with the object-name chain. Prefer it. `test_skill_object_names.py` checks each `--id` name against `desktop/`.
- `--name` matches `AXTitle` or `AXDescription` exactly. Use it only for a widget without an object name.
- Use `wait` in place of `sleep`.
- Text field: `ax focus`, then `ax key cmd+a delete`, then `ax type`. `ax set` skips `textEdited`, so dirty-state logic does not run. If you use `set`, say so in the report.
- Checkable button or list row: `ax focus`, then `ax key space`. AXPress on a checkable button only toggles it and does not emit `clicked`.
- SQL editor: `--role AXTextArea --name "SQL editor"`. Focus it, then `type`.
- There is no click command. Use `focus`, `key` and `press`.
- The ellipsis in menu titles is the single character `…`.

## Proof

- Drive the real user path. No test hooks and no direct writes to `choscordb.sqlite`.
- Take a shot before the final action and one after it.
- Prove stored side effects with `store`. Values are JSON in the `data` column; use `json_extract`.
- Name each artifact `<feature-id>-<entry-point>-<nn>-<state>`.
- A visible result plus the stored row is the proof. A toast alone is not.
- Report an entry point that you did not drive as not verified, with the reason.
- A server journey needs a fixture from `scripts/integration/`. If none is available, report the journey as not run.

## Not isolated

- The keychain. A saved password writes an item under `com.choscor.ChoscorDB`. Do not tick `Save credentials in OS credential store`. If a journey needs it, delete the profile in the app, check with `security find-generic-password -s com.choscor.ChoscorDB -a <credential_ref>` and report what is left.
- The screen, the frontmost app, the pasteboard and the mouse. The app takes keyboard focus at launch. A modal sheet from another app can still take focus.
- Several runs can exist at the same time. The helper targets windows by pid. Do not drive the user's own ChoscorDB.

## Known traps

- Qt item views can show dead AX elements (empty role, frame `[0,0,0,0]`) after a model change. This is QTBUG-149612 in the Cocoa plugin up to Qt 6.11. Use `wait` or the screenshot as the proof for that step.
- stderr `QAccessibleList::child: Invalid index at: 0 0` and `Requested invalid tree cell: 0 0` do not show a fault.
- A shot taken directly after a key can show the frame before the repaint. `wait` for the result first.
- A stale `component-gallery` process from an earlier `ctest` run can hang preview tests. Kill only processes that you started.
