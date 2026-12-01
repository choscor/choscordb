# Structure grid editing

A user edits the columns of a table directly in the Columns grid of the object tab. An inline edit stages a change in the same change list as `Add change`. The last grid row adds a column. Delete drops a column. `Apply…` shows the SQL review, and `Apply changes` runs it.

## Sub-features

- `structure-grid-rename` renames a column in its Name cell.
- `structure-grid-type` changes a column type in its Type cell (PostgreSQL and MySQL).
- `structure-grid-blocked` shows the driver reason for a cell that the driver cannot edit (SQLite Type, NULL rule and Default).
- `structure-grid-add` adds a column through the `New column` row.
- `structure-grid-drop` drops a column with Delete.
- `structure-grid-apply` reviews and applies the staged changes.

## How to get to it (user POV)

- Open a table from the object navigator, choose the `Columns` tab, then choose `Edit structure`.
- Select a cell and press F2, Return or double-click to edit it.

## Driving it with verify.py

Preconditions:

- A selected connection from `connections.md`. `SEED` holds the seed path.

- **Open the table.** Run `$V ax focus --id navigatorFilter`, `$V ax type customers`, `$V ax focus --id databaseNavigator --role AXOutline` and `$V ax key down down down return`. Then `$V ax focus --id objectTabs` and `$V ax key left left left left left left`. `$V wait --id objectStructureEdit --contains "Edit structure"` passes.
- **Edit mode.** Run `$V ax press --id objectStructureEdit`. `$V wait --id objectMetadata --contains "New column"` passes.
- **Blocked cell.** Run `$V ax focus --id objectMetadata` and `$V ax key down down down right f2`. On SQLite, the status line shows `SQLite needs a table rebuild to change a column type, NULL rule, default or comment.`
- **Rename.** Run `$V ax key left f2 cmd+a delete`, `$V ax type town` and `$V ax key return`. `$V wait --id structureEditorSql --contains "town"` passes.
- **Drop.** Run `$V ax key down delete`. `$V wait --id structureEditorSql --contains "DROP COLUMN"` passes.
- **Add.** Run `$V ax key down down f2`, `$V ax type phone` and `$V ax key return`. `$V wait --id structureEditorSql --contains "phone"` passes.
- **Review and apply.** Run `$V ax press --id objectStructureReview`, `$V wait --id structureChangeReview --contains "phone"` and `$V ax press --id structureChangeApply`. Then `sqlite3 -readonly "$SEED" "select name, type from pragma_table_info('customers')"` shows the new columns.
- **Proof.** Runs `inline-3` (SQLite) and `inline-5` (PostgreSQL fixture) proved the full flow.

## Gotchas

- A shot taken directly after a key can show the frame before the repaint. Run `wait` on the result first.
- On SQLite only the Name cell of an existing column is editable. Use a PostgreSQL fixture to change a type.
- To switch the theme, open `ChoscorDB > Preferences...`, run `$V ax press --id appearanceTheme`, then `$V ax key down down return`. `ax focus` on the theme combo does not move Qt focus.
