# Design-system component map

This library owns reusable presentation and Qt control customization.
`scripts/ci/ui_policy.py` rejects an include of a higher layer.

## Ownership

| Component | Files and responsibility |
| --- | --- |
| Button | `button/`: semantic `Button` subclass, painting, stock QPushButton rules |
| Button group | `button_group/`: `ButtonGroup` layout and adjoining edges |
| Text | `text/`: semantic `Text` label and typography-aware sizing |
| Label, badge, keyboard hint | `label/`, `badge/`, `kbd/`: QLabel role/state styles; `KeyHints` shows a row of `kbd` keys, each with a Caption description (quick search, ERD); the Badge `driver` variant names a driver with a neutral badge beside its unmodified logo |
| Fields | `field/`: shared single-line input, key-sequence and field-state rules; keyboard focus frame and focus painting; `PathRow` joins a path field, its error and its "Browse…" button; `createFieldError` and `showFieldError` make the error label of a form |
| Text area | `text_area/`: QPlainTextEdit/QTextEdit rules; `configureCodePreview` sets up each read-only SQL or text preview |
| JSON text view | `json_text_view/`: selectable read-only JSON text with theme-aware syntax coloring |
| Select | `select/`: QComboBox rules and owner-contained Qt popup preparation |
| Spin box | `spin_box/`: QSpinBox/QDoubleSpinBox rules |
| Checkbox | `checkbox/`: checkbox painting and disabled-state handling |
| Switch | `switch/`: `createSwitch` for each on/off setting, and the `designRole="switch"` track and thumb painting |
| Tool button | `tool_button/`: QToolButton states and menu-indicator rules |
| Toolbar | `toolbar/`: toolbar geometry, separators, and muted workspace variant |
| Panel state | `panel_state/`: one centered placeholder `Text` for empty, no-match and failed panels; failed uses the `fieldError` role, the others the `description` role |
| Status line | `status_line/`: shared single-row workspace layout, Body typography, paging, a leading tag (`previewStatusTagged`), overflow, `kumo-<status>-tint` fills with status text (neutral uses `kumo-elevated`), loading icon, and complete Details |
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
| Spinner | `spinner/`: the Kumo loader for busy states; it stays still with reduced motion |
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
| Toast region | `toast_region/`: host-attached queued notices with `kumo-<status>-tint` fills, status text and a status icon; a neutral progress notice; reading-time and focus/hover pauses, pinned failures, one replacing notice with a count that shows the earlier error after a dismissal (`previewToast_replacing`), and bounded full Details |
| Shared glyphs | `control_glyphs/`: select/spin overlays and arrow painting; Qt retains hit testing |

Stock Qt widgets remain stock widgets. Their owning modules supply styles and,
where already present, private painting/event helpers. For example, input and
key-sequence fields share selectors in `field/`; radio/group captions share a
color rule there. They do not need empty subclasses to count as organized
components. Runtime helpers in `design::detail` are implementation details.
The ERD's stock `QGraphicsView` receives the application palette; its scene
uses semantic theme colors and metrics in the feature widget.

## Foundations and integration

`docs/design-system.md` gives the Kumo provenance and the decisions.
The non-component files (`colors/`, `metrics/`, `fonts/`, `tokens/`, `style/`, `icons`, `theme*`, `control_style`) are the foundations.

Use `ThemeManager` for a complete themed root. Cascade order is deliberate: a
later file wins over an earlier rule of equal specificity, and each selector and
property pair is defined in one file.

Keep a component's presentation and private behavior together, put workflow state
in `desktop/widgets/` or application controllers, and register new source files
in `cmake/DesktopComponents.cmake`. Public headers must compile independently.

The gallery host is `desktop/tools/preview/`. Every user-visible component
family in the Ownership table must have a rendered control in the gallery.
Several related modules may share one specimen; internal style, painting, and
presentation helpers are exercised through the controls that use them. The
specimens use real design system controls and styles with synthetic content.

Whenever adding or changing code in a design-system component, add or update its
visible Light/Dark specimen in `preview_window.cpp` and the matching check in
`tests/desktop/preview_test.cpp`.

## Verification

For appearance changes, also compare gallery specimens under both themes. A
source refactor should preserve the assembled QSS and rendering;
platform-specific visual and accessibility behavior still needs native platform
verification.
