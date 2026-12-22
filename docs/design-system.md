# Design system

`desktop/design_system/` is the only source of visual tokens and shared components.
The code gives each value and each look.
This page gives the Kumo provenance, the decisions and the Qt limits that the code does not show.
[CLAUDE.md](../CLAUDE.md) gives the screen rules.
The [design system README](../desktop/design_system/README.md) maps each component and foundation to its directory.
For changes in `desktop/design_system/`, also obey its [CLAUDE.md](../desktop/design_system/CLAUDE.md).

QSS files refer to tokens by kebab-case name, for example `@kumo-elevated`, `@radius-md` or `@font-callout`.
`scripts/ci/qss_policy.py` enforces the QSS token rules.

## Colors

The colors are the Cloudflare Kumo tokens at commit `eaa9e173`, from `packages/kumo/src/styles/theme-kumo.css`.
Each token has the Kumo name and the exact Kumo Light and Dark value.
`scripts/design/kumo_colors.py` converts the Kumo `oklch` values to sRGB hex values.
The `code-*` colors come from the Shiki themes `github-light` (Light) and `vesper` (Dark), as Kumo `Code` uses them.
`colors.cpp` contains only the Kumo tokens that a component uses.
Two Kumo tokens can have the same value. This is the Kumo design.
`segment-selected` is not a Kumo token. In Dark, the Kumo segment (`kumo-base`) and its track (`kumo-recessed`) are almost equal, and the selected tab is hard to see.

| Token | Use |
| --- | --- |
| `kumo-canvas` | Window canvas |
| `kumo-elevated` | Tab bars, navigator, headers, footers, kbd |
| `kumo-recessed` | Dialog backdrop at 80% |
| `kumo-overlay` | Command palette backdrop and highlight |
| `kumo-base` | Panels, editors, tables, fields, dialogs, popovers |
| `kumo-control` | Fields, selects and text areas |
| `segment-selected` | Selected tab in a segmented track |
| `kumo-tint` | Hover and selected rows, hover fills |
| `kumo-fill` | Pressed fills |
| `kumo-contrast` | Checked checkbox and radio fill |
| `kumo-badge-inverted` | Primary badge fill |
| `kumo-brand` | Primary buttons, checked controls, the focus ring |
| `kumo-brand-hover` | Primary hover |
| `kumo-line` | Field, check box, radio and switch rings |
| `kumo-hairline` | Hairlines, grid, dividers |
| `kumo-focus` | Outline button hover ring at 25% |
| `kumo-shadow-edge` | Switch thumb edge shadow |
| `kumo-shadow-drop` | Switch thumb drop shadow |
| `kumo-arrow-edge` | Tooltip arrow edge |
| `kumo-arrow-stroke` | Tooltip arrow stroke |
| `kumo-danger` | Destructive fill |
| `kumo-success-tint` | Success status fill |
| `kumo-warning-tint` | Warning status fill |
| `kumo-danger-tint` | Error status fill |
| `text-kumo-default` | Primary text |
| `text-kumo-strong` | Outline button hover text |
| `text-kumo-inverse` | Checkbox check mark |
| `text-kumo-subtle` | Help, metadata, inactive tabs |
| `text-kumo-inactive` | Disabled text |
| `text-kumo-placeholder` | Field placeholder text |
| `text-kumo-success` | Success text |
| `text-kumo-danger` | Error text, invalid text |
| `text-kumo-warning` | Warning text |
| `text-kumo-badge-inverted` | Primary badge text |
| `text-kumo-badge-neutral-subtle` | Secondary badge text |
| `white` | Text and glyphs on `kumo-brand` (Tailwind `text-white`) |
| `code-keyword` | SQL keywords |
| `code-string` | SQL and JSON strings |
| `code-number` | SQL numbers, JSON numbers and literals |
| `code-comment` | SQL comments |
| `code-key` | JSON keys |

`docs_policy.py` compares the token names in this table with `colorTokens()` in `colors/colors.cpp`.
A desktop test compares each name and value with a fixed Kumo table.
The `design_system_test.cpp` contrast tests check the pairs that pass.
These Kumo values are below the contrast target, and they stay the same as Kumo:

- `text-kumo-inactive`, `text-kumo-placeholder` and `text-kumo-warning` are below 4.5:1 in Light.
- `kumo-line` is below 3:1 on `kumo-base`. It is the Kumo hairline. The field fill and the label also mark a field.
- `white` is below 4.5:1 at the light end of the brand and danger emphasis gradients.
  The flat `kumo-brand` and `kumo-danger` tokens pass.

`colors.cpp` computes some colors from a token and an opacity (Tailwind `/NN`). They are not tokens.
A disabled field uses `kumo-control/50` with a `kumo-line/50` ring in place of the Kumo `opacity-50`, because QSS has no opacity.

## Sizes

`Dimension` in `metrics/metrics.h` is the only source of sizes.
The values are logical pixels. They are the Kumo class values (`h-9` is 36 px).

| Dimension | Kumo source |
| --- | --- |
| `ControlExtraSmall` / `ControlSmall` / `Control` | Button and input `xs` / `sm` / `base` (`h-5`, `h-6.5`, `h-9`) |
| `Row` | Sidebar menu button (`h-8.5`) |
| `TableRow` / `Header` | Compact table cell and head |
| `MenuRow` | Dropdown item (`py-1.5` with `text-base` line) |
| `Tab` / `DocumentTab` | Tabs `base` and `sm` |
| `IconSmall` / `Icon` / `IconLarge` | `size-3.5` / `size-4` / `size-5` |
| `Logo` / `PanelStateIcon` | `size-7` / `size-12` |
| `Checkbox` | `size-4` |
| `Badge` | Badge line box |
| `SwitchWidth` × `SwitchHeight`, `SwitchThumb`, `SwitchRadius` | Switch `base` (`h-4.5 w-9`, `w-4.5`, `rounded-[5px]`) |
| `Progress` | Meter `h-2` |
| `ToastWidth` | Toast viewport |
| `MenuWidth` | Dropdown `min-w-36` |
| `QuickSearchWidth` | Command palette `max-w-2xl` |

The other dimensions, `DialogSize` and `LayoutMetrics` are layout constants. They are not on the design scale.

### Qt limits

Qt cannot draw some Kumo effects. The design system uses these replacements:

- Qt has no shadow spread. The menu shadow erodes or dilates the alpha mask by the spread before the blur.
  Each dialog shadow layer shrinks by its spread before the blur.
- Qt has no backdrop blur. A dialog dims the window with `kumo-recessed` at 80% and no blur.
- Qt has no inset shadow. The top inner row of an emphasis button uses the lighter emphasis color in place of the Kumo inner highlight.
- Qt cannot draw the Kumo `shadow-sm` of a segment, the `kumo-hairline/70` ring of a track or the 0.3px toast ring.
- A line of 1 px is blurred at a display scale of 125% or 150%. Paint a border or a filled shape with `pixelFrame`.
  It moves the edges to the pixels of the display. `screen-scaling` checks each screen.
- The QSS border painter draws each corner as two square-capped arcs, and the corners look rough.
  Thus `ControlStyle` paints the field ring as one anti-aliased rounded path (`field/field.cpp`).
- Qt 6.8 ignores the padding of a table item without a border or a background.
  Thus each `::item` rule of a list, tree or table view sets `border: none`. Desktop tests measure the text inset.
- The `QTableView::item` rule stops the style from painting `backgroundBrush`. The delegate paints the status tint before the item.
- QSS has no opacity. A disabled control that the stylesheet styles uses `text-kumo-inactive`. A painted control uses 50% opacity, as in Kumo.
- A non-modal dialog is a native window, so it has no ring.
- An open menu, select list or completion list is a child of its owner window.
  On Linux, Qt 6.12 reads the native window of a popup before it shows it. Thus `EmbeddedPopup` makes the popup a window until its show event.

### Deviations from Kumo

- Kumo uses a dash between a quick search title and its detail. The `ui_policy.py` separator rule keeps `·`.
- Kumo shows a trailing arrow on the highlighted quick search row. ChoscorDB shows the `Return` key hint in the footer.
- Kumo has no pressed fill for buttons, rows, tool buttons and tabs, and has no inactive selection. ChoscorDB does the same.
- On a banner (`designSurface="banner"`), Ghost and tool buttons hover with `kumo-fill`, because `kumo-tint` is lighter than the banner.

## Typography

The `TextStyle` names come from the Apple macOS [text styles](https://developer.apple.com/design/human-interface-guidelines/typography).
The sizes come from the Kumo type scale (`theme-kumo.css`). Kumo `text-lg` has no ChoscorDB use, so it has no style.
All UI styles use Inter 4.1, bundled in `desktop/resources/fonts/` under the OFL 1.1 license.
`SOURCE-INTER.json` records the release, the archive and the SHA-256 of each file.
Thus each platform shows the same typeface.

Each UI style has the letter spacing and the OpenType features of the Kumo documentation site.
Qt keeps a letter spacing in 1/64 px steps, so the value is the nearest step.
Fonts prefer vertical-only hinting. This keeps small text sharp on Windows and Linux.
`ThemeManager` sets the application font after the style sheet, because the first style sheet loads the per-class platform fonts again.
This order makes each plain label use the bundled font.

`design::Text::setSectionLabel()` makes a sidebar section label from `Caption`. It is not a separate text style.
The source text, the `tr()` text and the accessible name keep their case.

ChoscorDB does not bundle a monospace font. `FontDesign::Monospaced` uses the first installed family of the Kumo monospace stack.

## Icons

- Each UI icon is an unmodified Phosphor file of the regular weight, from `@phosphor-icons/core` 2.1.1.
  Kumo (commit `eaa9e173`) resolves `@phosphor-icons/react` 2.1.10, which uses this core release.
- Where Kumo uses a specific icon for a role, ChoscorDB uses the same icon.
- No ChoscorDB role matches a Kumo `weight="bold"` use, so all icons are regular.
- `themedIcon` changes `currentColor` to the theme color of the role. There is no icon stroke token.
- The app mark and the database logos are the only adapted icons. They keep their brand colors.
  `LICENSE-LUCIDE` gives the Lucide license for the app mark.

The icon rules in [CLAUDE.md](../CLAUDE.md) apply.
`icon_asset_rules` and `icon_size_rules` in `scripts/ci/ui_policy.py` enforce them, and they accept no `ui-ok` marker.
`ICON_DIMENSION_OWNERS` gives the owner of each exception size.

## State model

- **Focus:** The 2px `kumo-brand` ring shows only for focus from the keyboard.
  Item views set the keyboard focus flag on each row, so the flag alone does not show keyboard focus.
  Painted rows use `showsKeyboardFocus` (`field/focus_indicator.h`) to read the window attribute.
  A combo box has only the field focus frame.
  The frame belongs to the window or to the scroll area. A tight parent cuts the ring.
- **Areas of the window:** Tab indents in the SQL editor and goes to the next cell in a grid.
  F6 and Shift+F6 leave them. `focusNextArea` (`desktop/app/window_areas.h`) selects the last control that had the focus in that area.
- **Focus in a dialog:** Tab goes one time to a group of choices, on the selected choice. The arrow keys go to the other choices.
  `DialogSections::addFormRow` gives the text of the label to the field as its accessible name.
- **Focus after a dialog:** `DialogPresentation` gives the focus back to the control that had it before the dialog opened.
  A field that starts work becomes read-only and keeps the focus.
  If a query toolbar control becomes disabled or hidden, the editor gets the focus.
  If a control in the bar for unsaved changes becomes disabled or hidden, the grid gets the focus.
  If another control of an object tab becomes disabled or hidden, the open pane gets the focus.
  `moveLostFocus` (`field/focus_indicator.h`) does this.
- **Status line notice:** `StatusLine::showNotice` is neutral. When the notice ends, the line shows its state and tone again.
- **Previous and next:** A page control (result pager, history pager) shows only the chevron icons. The tooltip gives the label.
  A control that moves between items (find, value detail) shows a chevron icon and its text label.
- **One bar for each area:** The query toolbar has Run, the connection and the query options.
  The result bar has the result tabs, the row filter, Add row and Export.
  An object tab has one bar: the view tabs, then the filter or the structure tabs, then the commands.
  Put a new command in a menu. Add a button only for a frequent command.
- **Stop:** Stop takes the place of Run in the query toolbar, and the place of Refresh in an object tab.
- **Row commands:** The row commands are in the right-click menu and in the Rows menu. Only Add row has a button.
- **Primary button icon:** A dialog footer button shows text only. It has no icon.
- **Toast title:** The title of a success toast names the result, for example `SQL generated` or `Object renamed`.
  The title of a warning or an error toast is the severity: `Warning` or `Error`.
  Rust removes a first sentence from the toast body when it only repeats the title.
  Do not use `Success` as a title.
- **Danger toast:** A danger toast stays until the user closes it.
  A new danger toast replaces a visible success toast. The earlier errors stay behind it, and the title gives their number.
  When the user closes the danger toast, the earlier error shows again.
- **Toast place:** A toast stays clear of the buttons of an open dialog. It returns to the corner of the window when the dialog closes.
- **One outcome, one place:** A success or a warning outcome shows only in a toast.
  A failure shows one time, in the location that the table gives. Do not send the same failure to two locations.
  A dialog status line shows only work in progress, errors and the neutral cancelled state.
  If no toast host is available, the status line keeps the outcome.
- **Event locations:** Each class of event has one location.

  | Event | Location |
  | --- | --- |
  | Query failure | The Messages pane has the full text. The status line has only the headline and the recovery hint. |
  | Query result | The result grid and the status line metrics. |
  | Failed command, connection or file operation | A danger toast (`MainWindow::reportFailure`, `QueryWorkspace::reportFailure`). |
  | Blocked action | A warning toast (`MainWindow::reportNotice`, `QueryWorkspace::reportBlocked`). |
  | Failed filter from the filter bar | The error text of the filter bar. The previous result stays. Messages has no filter bar. |
  | Success of a command | A success toast. |
  | Work or failure in a dialog | The dialog status line. |

- **Failed status line:** A temporary notice does not cover the headline of a failed query.
- **Field error:** `design::FieldValidation` shows each error of an input field.
  The field gets a danger border, and one short message shows below it. The message goes away when the user changes the text.
  The message tells the cause and the correction. It does not show internal SQL.
- **Deleted row:** `paintCellChangeMark` draws one continuous `text-kumo-danger` line through all cells of a deleted row.
  Do not use a strikeout font for each cell.
- **Changed cell fill:** `paintCellChangeTint` keeps the change color on a selected or hovered cell, in a deeper shade.
  Thus a deleted row is red in each cell. A changed cell has no border.
- **Unsaved changes:** `StatusLine::setPendingWidget` puts a `PendingBar` at the start of the status line.
  The bar shows the change count, Undo, Redo, Discard and Apply….
  The accessible names of the last two buttons are `Discard changes…` and `Apply changes…`, the same as in the Rows menu.
  It shows only while the tab has changes to apply, undo or redo.
  It takes the place of the outcome and the duration. An error, a notice or busy work also shows its text.
  Rust makes the count text (`pending_changes_text`, `change_count_text`).
- **Status line fields:** The line does not show the source name or the memory size. The tooltip and the accessible description give them.
- **Status line tag:** `StatusLine::setLeadingWidget` puts the connection tag in the status line. Thus the fill starts at the pane edge.
- **Failure text:** Rust makes the sentence of a failure: what failed, the reason and the next step (`failure_text`).
  Use `reportFailure` or `EngineAdapter::failureMessage`. The `ui-policy` gate refuses a "Could not" text without a next step.
- **Next step:** `failure_hint` in `crates/driver-api/src/row_status.rs` gives one next step for each error type.
  When you add an `ErrorKind`, Rust does not compile until you give it a next step.
  A failure shows one next step only.

- **Loading:** The spinner shows each load in the place of its result.
  A navigator row shows the `IconSmall` `Loader` mark, because a row has no space for a spinner.
- **Row status:** The status text is only in the tooltip and the accessible description, never in the name.
- **Quick search:** Without results, the placeholder takes the place of the list, and the dialog keeps its height.
  Call `setPurpose` when the dialog searches one type of item, for example databases.
- **Panel state:** `design::createPanelStateText` makes the one centered placeholder of a panel.
  Rust gives its text and kind.
  It has no card, border or fill, so it does not look like a field in a narrow pane.
  An object pane hides its page while it shows its panel state.
  Thus an empty table header does not show below the message.
- **Switch:** `design::createSwitch` makes the control for each on/off setting.
  Use a check box only to select rows or items in a list, and for a tri-state value.
- **Form label:** `ControlStyle` does not underline a mnemonic on any platform.
  An underline breaks the kerning of the caption. The mnemonic keys still work on Windows and Linux.

## Buttons

`design::Button` paints the Kumo button (`components/button/button.tsx`).
The shared cascade paints stock `QPushButton` controls with the same values.

- Kumo mixes the emphasis colors in OKLCH with `color-mix`.
  `scripts/design/kumo_colors.py` calculates the `button-emphasis-*` values from the Kumo tokens.
- The cascade gives painted buttons a transparent background. Thus a Ghost or Outline button shows its surface.
- Sidebar tabs show only icons, because the sidebar is narrow. The tooltip and the accessible name give the label.
- **Refresh:** One `Refresh` command reloads each panel. F5 refreshes the navigator when it has focus.
  Ctrl+R reloads the current object tab.

## Dialog contract

`design::DialogSections` owns the layout of each dialog.
`dialogFooterPlacesEachRoleInOneOrderWithOneVariant` in `tests/desktop/modal_panel_test.cpp` checks the footer order and variants.

- **Default button:** The `Primary` action is the default button.
  If the decision is destructive, the dismiss action is the default button.
- **Words:** `Cancel` closes and drops a draft. `Close` closes a dialog that has no draft.
  A button label is a verb, for example `Save connection` or `Discard changes`. Do not use `Yes` or `No`.
- **Forms:** A placeholder shows only an example value.
  A search or filter field has a placeholder that starts with its verb and ends with `…`.
  A read-only row with no value is hidden.
  `design::PathRow` makes each row that has a path field and a `Browse…` button.
- **Rows of choices:** A row of logo buttons uses `design::WrapLayout`. When the dialog is narrow, the buttons continue on the next line.
- **Validation:** The dialog validates when you click the primary action.
- **Tabs:** A dialog with many settings shows them in text tabs of a `design::SegmentedControl` (`addTextSegment`).
  Left and Right move between the tabs.
  The fields that identify the item stay above the tabs. A field error opens the tab that has the field.
  `DialogSections::alignFormLabels` keeps one label column on all tabs.
- **Status line:** The status line of a dialog is a rounded band with inner space (`StatusLine::setInset`), as a Kumo banner.
- **Drafts:** `DialogShell` asks before it drops changed fields on Cancel, on Escape or on a click outside.
- **Busy state:** A dialog shows busy work in its status line. It does not open a second dialog.
