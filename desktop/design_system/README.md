# Design-system component map

This library owns reusable presentation and Qt control customization. It has no
application, feature-widget, database, QScintilla or Rust dependency. Existing Qt
classes, dynamic properties, signals, input handling and visual output are
preserved by the component extraction.

## Ownership

| Component | Files and responsibility |
| --- | --- |
| Button | `button/`: semantic `Button` subclass, painting, stock QPushButton rules |
| Button group | `button_group/`: `ButtonGroup` layout and adjoining edges |
| Text | `text/`: semantic `Text` label and typography-aware sizing |
| Label, badge, keyboard hint | `label/`, `badge/`, `kbd/`: QLabel role/state styles; `KeyHints` shows a row of `kbd` keys, each with a Caption description (quick search, ERD); the Badge `driver` variant names a driver with a neutral badge beside its unmodified logo |
| Fields | `field/`: shared single-line input, key-sequence and field-state rules; keyboard focus frame and focus painting |
| Text area | `text_area/`: QPlainTextEdit/QTextEdit rules |
| JSON text view | `json_text_view/`: selectable read-only JSON text with theme-aware syntax coloring |
| Select | `select/`: QComboBox rules and owner-contained Qt popup preparation |
| Spin box | `spin_box/`: QSpinBox/QDoubleSpinBox rules |
| Checkbox | `checkbox/`: checkbox painting and disabled-state handling |
| Switch | `switch/`: `createSwitch` for each on/off setting, and the `designRole="switch"` track and thumb painting |
| Tool button | `tool_button/`: QToolButton states and menu-indicator rules |
| Toolbar | `toolbar/`: toolbar geometry, separators, and muted workspace variant |
| Panel state | `panel_state/`: one centered placeholder `Text` for empty, no-match and failed panels; failed uses the `fieldError` role, the others the `description` role |
| Status line | `status_line/`: shared single-row workspace layout, Body typography, paging, overflow, `kumo-<status>-tint` fills with status text (neutral uses `kumo-elevated`), loading icon, and complete Details |
| Tabs | `tabs/`: segmented pane and document variants, `SegmentedControl` for button segments, left-aligned document labels, and tab-close painting |
| Table | `table/`: table font, row styles, and interactive result headers |
| Tree | `tree/`: navigation rows and branch painting |
| List | `list/`: list item styles |
| Item view | `item_view/`: selectors genuinely shared by table/tree/list |
| Saved connection row | `navigation_profile_row/`: Kumo sidebar database profile delegate, neutral driver-logo tile and selection state |
| Recent history row | `history_row/`: SQL excerpt, database metadata, status badge (`historyStatusTint`, shared with the history dock), and hover delegate |
| Column row | `column_row/`: iconless navigation name with a right-aligned database type on the same row; `RowMark` rows with a trailing status icon and a red failed row (`previewStatusRows`) |
| Header | `header/`: header and table-corner styles |
| Scrollbar | `scrollbar/`: scrollbar dimensions and states |
| Splitter, separator | `splitter/`, `separator/`: handles and horizontal/vertical rules |
| Progress | `progress/`: progress track/chunk styles |
| Menu | `menu/`: owner-contained menus and shared popup presentation, shadow, submenu placement and check painting |
| Tooltip | `tooltip/`: owner-contained painted surface and event lifecycle |
| Dock | `dock/`: existing dock-title styles |
| Dialog presentation | `dialog_presentation/`: owner-contained modal surfaces, shared backdrop, focus boundary and restoration |
| Modal dialog | `modal_panel/`: `ModalDialog` surface; the dimmed overlay belongs to `dialog_presentation/` |
| Right sheet | `right_sheet/`: right-aligned modal shell with header, scrolling body and fixed muted footer |
| Quick search | `quick_search/`: Kumo command palette with a search header, reusable icon/title/detail result rows, states and keyboard/pointer interaction |
| Dialog shell | `dialog_shell/`: reusable nonmodal `QDialog` shell, content/status styles, and `createSections()` for edge-to-edge dialog sections (`ModalDialog` has the same) |
| Dialog sections | `dialog_sections/`: Kumo dialog header, growing body, and elevated padded footer for dialogs; an empty footer and its separator stay hidden; `addDismissButton()` adds the shared header close button |
| Confirmation dialog | `confirmation_dialog/`: reusable QMessageBox contract and presentation |
| Toast region | `toast_region/`: host-attached queued notices with `kumo-<status>-tint` fills, status text and a status icon; a neutral progress notice; reading-time and focus/hover pauses, pinned failures, one replacing notice with a count (`previewToast_replacing`), and bounded full Details |
| Shared glyphs | `control_glyphs/`: select/spin overlays and arrow painting; Qt retains hit testing |

Stock Qt widgets remain stock widgets. Their owning modules supply styles and,
where already present, private painting/event helpers. For example, input and
key-sequence fields share selectors in `field/`; radio/group captions share a
color rule there. They do not need empty subclasses to count as organized
components. Runtime helpers in `design::detail` are implementation details.
The ERD's stock `QGraphicsView` receives the application palette; its scene
uses semantic theme colors and metrics in the feature widget.

## Foundations and integration

The token vocabulary, scales, typography roles and state model are documented in
`docs/design-system.md`.

- `colors/`: `design::Colors` (the Kumo named colors in `colorTokens`), contrast and forced-contrast
  resolution. Literal palette colors live only here.
- `metrics/`: the Kumo `Dimension`, `Spacing` and `Radius` scales, elevation,
  motion, and `LayoutMetrics` for window defaults and initial pane sizes.
- `fonts/`: font registration and the macOS built-in `TextStyle` text styles.
- `tokens/`: discoverable token catalog used by the developer gallery.
- `icons.h/.cpp`: icon roles, resource lookup and themed rendering of upstream
  Phosphor icons and brand logos.
- `theme.h/.cpp`: resolved-theme value, widget-scope lookup and Qt palette.
- `theme_manager.h/.cpp`: application/root theme lifecycle.
- `platform_accessibility.h/.cpp`: platform preference integration.
- `control_style.h/.cpp`: Qt style coordinator; dispatches to component helpers,
  preserves event order and delegates unhandled primitives to the base style.
- `style/`: the one stylesheet assembly. `stylesheet.cpp` concatenates the
  component QSS files in its `sharedCascade` order and expands named `@token`
  placeholders; `themedStyleSheet` resolves a single file for a scoped widget.
  It does not own component selectors or widget implementations.

Use `ThemeManager` for a complete themed root. The existing property API
(`variant`, `designRole`, `invalid`, etc.) stays unchanged. Cascade order is
deliberate: a later file wins over an earlier rule of equal specificity, and each
selector and property pair is defined in one file.

Keep a component's presentation and private behavior together, put workflow state
in `desktop/widgets/` or application controllers, and register new source files
in `cmake/DesktopComponents.cmake`. Public headers must compile independently.
Internal consumers include the owning component header directly. The temporary
compatibility headers from the first split have been removed after verifying
that no source, test or tool uses them. `theme.h` remains the used aggregate API
for resolved themes and their foundation types.

The gallery host is `desktop/tools/preview/`. It exposes Tokens, Typography,
Icons, and Components. Every user-visible component family in the Ownership
table must have a rendered control in the gallery. Several related modules may
share one specimen; internal style, painting, and presentation helpers are
exercised through the controls that use them. The specimens use real design
system controls and styles with synthetic content. Source labels point to the
owning modules.

| Preview specimen | Component families shown |
| --- | --- |
| Typography | Text, label, keyboard hint |
| Icons | Shared icons |
| Buttons, Button groups | Button, button group |
| Tool buttons and dropdowns | Tool button |
| Text and password fields, Shortcut entry | Field, focus indicator |
| Numeric fields | Spin box, shared control glyphs |
| Text areas and diagnostics | Text area |
| Selects and popup rows | Select, shared control glyphs |
| Checks and toggles | Checkbox, switch, radio button |
| Switches | Switch thumb and track in both states |
| Hover, pressed, selected and focus states | Field, item view rows and cells, pane tabs, tool button, check box, focus indicator |
| Lists and navigation | List, tree, shared item view styles |
| Columns with database types | Column row |
| Saved connection rows | Navigation profile row |
| Recent query history rows | Recent history row |
| Dock panel | Dock |
| Tabs with close and overflow | Tabs |
| Workspace toolbar | Toolbar |
| Result, object, and history status lines | Status line |
| Empty, no-match and failed panel states | Panel state |
| Scroll areas and scrollbars | Scrollbar |
| Separators and splitters | Separator, splitter |
| Table headers, cells and selection | Table, header, shared item view styles |
| Tooltips and popovers | Tooltip |
| Dialog header, body and footer | Dialog sections |
| Modal dialog, Nonmodal content, Destructive confirmations | Modal dialog, dialog shell, confirmation dialog, shared dialog presentation |
| Right sheet | Right sheet, JSON text view, and shared dialog presentation |
| Quick search overlay | Quick search and shared dialog presentation |
| Menus and submenus | Menu |
| Feedback and toast states | Badge (including the driver variant), progress, toast region |

Whenever adding or changing code in a design-system component, add or update its
visible Light/Dark specimen in `preview_window.cpp` and the matching check in
`tests/desktop/preview_test.cpp`. Use the real control with synthetic content.
When introducing a component family, update the specimen table above in the
same change. Tokens, fonts, colors, metrics,
theme, accessibility, and stylesheet assembly are foundations used by the
gallery; they are not separate controls.

## Verification

Run the development build, `ctest --preset dev`, the `choscordb-header-check`
target and `scripts/ci/ui_policy.py`. For appearance changes, also compare gallery
specimens under both themes. A source refactor should preserve the assembled QSS
and rendering; platform-specific visual/accessibility behavior still needs native
platform verification.

Extraction verification on 2026-09-13: both assembled raw stylesheet cascades
matched their pre-extraction contents exactly (8,740 control bytes and 2,238
application bytes). Of 42 offscreen Light/Dark comparison captures, 41 were
pixel-identical; the token page differed only in the source-column header
position after its source paths changed. All 33 desktop tests and four source
policy tests passed, as did standalone-header and development/release builds.
The release linker reported cached Rust objects targeting a newer macOS version;
older macOS compatibility and Windows/Linux/native accessibility were not
validated by this extraction check.

Compact design system, 2026-10-10: the phase 1 consolidation (one stylesheet
assembly, named tokens, removed density and accent) rendered every offscreen
Light/Dark gallery capture byte-identical except the token catalog, whose names
changed. Phase 2 changed values deliberately (orange brand, compact sizes,
unified states, seven type roles).

Kumo design system, 2026-11-14: the tokens, sizes, type scale, icons and
components now copy Cloudflare Kumo exactly, with Light and Dark only. The
brand is Kumo blue, the font is Inter and the icons are Phosphor regular.
