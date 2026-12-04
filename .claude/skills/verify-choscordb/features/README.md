# ChoscorDB verification map

This directory is the maintained source for what to drive in the ChoscorDB desktop app. Keep it current when the UI changes. `../SKILL.md` gives the commands, the input rules and the proof rules.

## Baseline

- `$V build`, `$V launch` and `$V doctor` ran for this checkout. The run has no connection yet.
- `SEED` holds the `seed` path that `launch` printed: tables `customers`, `products`, `orders`, `order_items`, view `order_summary`, eight orders.
- Start each recipe from the state that its `Preconditions:` names. Most recipes need the `Verify demo` connection from [connections](./connections.md).

## Feature entry contract

Each feature file has an H1 title and one paragraph on the user-visible behavior, then four H2 sections in this order: `Sub-features`, `How to get to it (user POV)`, `Driving it with verify.py`, `Gotchas`. The driving section starts with `Preconditions:` and pairs each user action with an exact command and an observable result.

## Features

- [Connections](./connections.md): create a SQLite connection from the sidebar or the File menu, save it, and select it. Proven end to end in run `proof-1`.
- [Run a query](./run-query.md): type SQL and run it from the button, the shortcut or the Query menu.
  Read the result grid and status, and check the stored history row. Proven in run `proof-1`.
- [Query history](./query-history.md): see executed statements in the sidebar history tab and filter them.
- [Object navigator](./object-navigator.md): show a connection's schema tree and filter objects.
- [Structure grid editing](./structure-grid.md): edit, add and drop columns in the Columns grid, then review and apply the SQL. Proven in runs `inline-3` and `inline-5`.
- [Quick search](./quick-search.md): open quick search from the View menu or the shortcut and find SQL text, history and objects.
