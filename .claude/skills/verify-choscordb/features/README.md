# ChoscorDB verification map

This directory is the maintained source for verifying the user-facing behavior of the ChoscorDB desktop app. Read this index, then use the matching feature file as the recipe. The harness is `verify.py` in `../scripts/`; `../SKILL.md` explains each command.

## Baseline preconditions

- `build/dev/choscordb.app` is built from the checkout under test (`$V build`).
- `V=.claude/skills/verify-choscordb/scripts/verify.py`, run from the repository root.
- `$V launch` started the instance for this run. It keeps its data in `build/verify/runs/<run>/data` and has no connection yet.
- `$V doctor` reports all checks `ok`.
- The seed database is the path that `launch` printed as `seed` (`build/verify/runs/<run>/choscordb-demo.sqlite`). It has the tables `customers`, `products`, `orders`, `order_items`, view `order_summary`, eight orders.
- Never drive an instance that this run did not start.

## Driving conventions

- Start each recipe from the state that its `Preconditions:` names. Most recipes need the `Verify demo` connection from [connections](./connections.md) first.
- Prefer `--id <objectName>`. Use `--name` only where a widget has no object name (for example the SQL editor).
- Text fields: `ax focus`, `ax key cmd+a delete`, `ax type`. Checkable buttons and list rows: `ax focus`, `ax key space`.
- Wait with `$V wait --id <name> --contains <text>`, not `sleep`.
- Keep commands literal. The ellipsis in menu titles is the single character `…`.

## Proof and skip reporting

- Capture the user action and the resulting state: a `shot` before the final action and a `shot` after it.
- Prove stored side effects with `$V store --save <name> "<SQL>"` on the isolated `choscordb.sqlite`.
- Name each artifact `<feature-id>-<entry-point>-<nn>-<state>`.
- Report an entry point that you did not drive as not verified, with the reason. Do not count a different entry point.
- Evidence lives in `build/verify/evidence/<run>/` and survives `$V cleanup`.

## Feature entry contract

Each feature file has an H1 title and one paragraph on the user-visible behavior, then four H2 sections in this order: `Sub-features`, `How to get to it (user POV)`, `Driving it with verify.py`, `Gotchas`. The driving section starts with `Preconditions:` and pairs each user action with an exact command and an observable result.

## Features

- [Connections](./connections.md): create a SQLite connection from the sidebar or the File menu, save it, and select it. Proven end to end in run `proof-1`.
- [Run a query](./run-query.md): type SQL and run it from the button, the shortcut or the Query menu. Read the result grid and status, and check the stored history row. Proven in run `proof-1`.
- [Query history](./query-history.md): see executed statements in the sidebar history tab and filter them.
- [Object navigator](./object-navigator.md): show a connection's schema tree and filter objects.
- [Structure grid editing](./structure-grid.md): edit, add and drop columns in the Columns grid, then review and apply the SQL. Proven in runs `inline-3` and `inline-5`.
- [Quick search](./quick-search.md): open quick search from the View menu or the shortcut and find SQL text, history and objects.
