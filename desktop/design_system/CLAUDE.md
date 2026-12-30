# Design system instructions

These rules add to the root `CLAUDE.md`. The gates and the tests in `tests/desktop/` pin the tokens and the values.
The colors, sizes and buttons follow Cloudflare Kumo at commit `eaa9e173`. `scripts/design/kumo_colors.py` converts its colors.

- A status uses `kumo-<status>-tint` with `text-kumo-<status>`.
- If Kumo has a Phosphor icon for a role, use that icon.
- For a new component, add a Light and Dark specimen in `desktop/tools/preview/preview_window.cpp`.
  Also add a check for both themes in a `tests/desktop/preview*_test.cpp` file.

## Where a screen shows an outcome

Show each outcome one time, in one location:

| Event | Location |
| --- | --- |
| Query failure | The Messages pane has the full text. The status line has the headline and the recovery hint. |
| Failed command, connection or file operation | A danger toast through `reportFailure`. |
| Blocked action | A warning toast through `reportNotice` or `reportBlocked`. |
| Failed filter | The error text of the filter bar. The previous result stays. |
| Success of a command | A success toast. Its title names the result. |
| Work or failure in a dialog | The dialog status line. |
| Wrong value in a field | `design::FieldValidation`, below the field. |

## Dialogs and controls

- `Cancel` drops a draft. `Close` closes a dialog that has no draft. Do not use `Yes` or `No`.
- If the decision is destructive, the dismiss action is the default button.
- Use `design::createSwitch` for an on/off setting. Use a check box only to select items, and for a tri-state value.
- Put a new command in a menu. Add a button only for a frequent command.
- Paint a border or a filled shape with `pixelFrame`. It keeps lines sharp at 125% and 150%.
