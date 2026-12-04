# Design system instructions

These rules add to the root `CLAUDE.md`. The gates and the tests in `tests/desktop/` pin the tokens and the values.
`docs/design-system.md` gives the reasons and the Kumo provenance.

- A status uses `kumo-<status>-tint` with `text-kumo-<status>`.
- If Kumo has a Phosphor icon for a role, use that icon.
- For a new component, add a Light and Dark specimen in `desktop/tools/preview/preview_window.cpp`.
  Also add a check for both themes in a `tests/desktop/preview*_test.cpp` file.
