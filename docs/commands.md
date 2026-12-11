# Command reference

Authoritative list of every command rFEA understands. The command bus is the only way the
application changes (see `.clinerules/40-command-first.md`), so this file is part of the
deliverable, not optional documentation:

- Adding, renaming or removing a command requires updating this file in the same change.
- The order of the `## Commands` sections below must match `CommandRegistry` (the order `help`
  prints). A unit test in `src/command/registry.rs` compares the two lists and fails otherwise.

Everything listed here can be typed into the command-line console panel
(`View ▸ Command Line`) and behaves exactly like the GUI control bound to it.

## Syntax

| Rule | Detail |
|---|---|
| Verb position | First token of the line; matched case-insensitively (`CONSOLE` = `console`). |
| Arguments | Remainder of the line, whitespace-separated; **case-sensitive**. |
| Quoting | `"…"` keeps one argument together (spaces included) and is stripped: `echo "a  b"` prints `a  b`. |
| Colors | `#rrggbb`, the `#` is optional on input; output is always uppercase `#RRGGBB`. No named colors, no alpha. |
| Empty line | Ignored (nothing is logged). |
| Unknown verb | Prints `unknown command "xyz" - type "help" for the command reference`. |
| Bad arguments | Prints `usage: <usage line>` for the command; nothing is changed. |
| Log markers | `> ` echo of the input, `! ` error, no prefix for output and application messages. |
| History | `Up`/`Down` in the prompt recall previous commands; `Esc` releases the prompt. |

## Defaults

| Setting | Default |
|---|---|
| Console panel | visible, docked `bottom`, `220` points thick |
| Tool sidedock | visible, docked `right`, `280` points wide, showing the `geometry` tab |
| Background frame color | `#181818`: application bar, status bar, tool sidedock strip, dialog frames, inactive dialog tabs (see [`colors`](#colors)) |
| Background dialog color | `#303030`: open tab and the content beside/below it - the tool sidedock pane and every dialog body |
| Drag edge color | `#CCCCCC`: highlight of every edge the user can drag (console panel, tool sidedock) while hovered or dragged |
| Viewport background | gradient `#5B9EE8` -> `#999B9F`, direction `vertical` |
| Console colors | background `#121214`, text `#7FEB80` (outline = 50/50 blend of both) |
| UI font | menus `13` points, command line `13` points; both in the range `8 … 32`, set separately |
| Context menus | background `#1B1B1F` at opacity `0.85` (range `0.2 … 1`), text `#EBEBEB` at `13` points (range `8 … 32`); right-click the orientation gizmo to open one |
| Interface language | `english` (or `french`); commands and the command reference stay English in both |
| 3D navigation | `viewer` standard: `Ctrl` + middle drag orbits, middle drag pans, wheel zooms |
| Camera | Z-up view: focus `(0, 0, 0.9)`, radius `9`, yaw `0.7 rad` measured from `+X`, pitch `0.35 rad` above the ground plane |
| Projection | `perspective`; `view projection parallel` switches to the orthographic view (not persisted) |
| Orientation gizmo | `top-right` corner of the 3D view, `96` points across (range `48 … 240`) |
| Ground grid | visible, cell size `1` unit with `10` cells per major line, fading distance `200` units; grey lines, red `X` axis, green `Y` axis |
| Snapping | grid snapping `off`; **project** state - session-only, **not** saved in `current.toml` (see [`snap`](#snap)) |
| Node tool | disarmed; **project** state - session-only, **not** saved in `current.toml`; the status bar reads `Select` until a tool is armed, `Creating Node` while it is (see [`model`](#model)) |
| Nodes | none at first start; the model attributes the id (`1`, `2`, `3`, …), and a node carries its position only - one colour (`nodes color`) paints every marker; the nodes are **project** state - session-only until `io/` saves them (see [`model`](#model)) |
| Node table | hidden, `320` points wide; **view** state, stored in `current.toml` (see [`nodetable`](#nodetable)) |
| Selection | none; **view** state - session-only, **not** saved in `current.toml`, not undoable (see [`select`](#select)) |
| Node markers | `10` cm across (range `0 … 10`), painted `#F2A01E`; the hover circle `6` points wider than the marker in `#F6C16C`, the selection circle `10` points wider in `#FFFFFF` (both `0 … 40`); **view** state, stored in `current.toml` (see [`nodes`](#nodes)) |
| Units | length `m`, angles `rad`, forces `kN`; **project** state - session-only, **not** saved in `current.toml` (see [`units`](#units)) |
| Window | `1280 x 720` physical pixels, placed by the window manager, not maximized |
| Settings files | `user_settings/current.toml` (the live settings, always written) plus `user_settings/defaults.toml` (read-only defaults) and any snapshot saved with `save as` - see [Persistence](#persistence) |

## GUI bindings

| GUI control | Command |
|---|---|
| `File ▸ Load user settings…` | `settings load` (opens the load picker; the picker then sends `settings load "<file>"`) |
| `File ▸ Save user settings…` | `settings save as` (opens the save picker; the picker then sends `settings save as "<file>"`) |
| `Edit ▸ Undo` | `undo` |
| `Edit ▸ Redo` | `redo` |
| `View ▸ Command Line` (checkbox) | `console toggle` |
| `View ▸ Tool sidedock` (checkbox) | `sidebar toggle` |
| status bar, right edge | the display units of the project, e.g. `Unit: m \| rad \| kN`, read from the [`units`](#units) state: a left click queues `units dialog` |
| status bar icon, counted from the right edge after the units section | the first one is the grid snapping mode: `snap grid toggle` |
| status bar, left edge | a read-out, not a control: the editing tool in hand (`Creating Node`) or `Select` while none is armed, followed by the number of selected objects (`3 selected`) while the selection is not empty |
| tool sidedock icon, one per tab | `sidebar tab <geometry\|transform\|materials\|sections\|joints\|supports\|loads>` |
| tool sidedock frame header (`geometry` tab) | opens or closes that frame - a panel view state, deliberately **not** a command and not persisted |
| tool sidedock `Nodes` frame, node tool icon | `model node tool toggle` (lit while the tool is armed) |
| tool sidedock `Nodes` frame, table icon | `nodetable toggle` (lit while the table is open) |
| tool sidedock `Nodes` frame, `Style` group, size field | `nodes size <cm>`, sent once when the drag or the typed edit ends - one command per gesture |
| tool sidedock `Nodes` frame, `Style` group, colour swatch | `nodes color <#rrggbb>`, sent once the picker's gesture ends - it repaints **every** node at once, and it shares the size field's row (a bar too narrow to hold both stacks them) |
| tool sidedock `Nodes` frame, `Style` group, `Hover` row | `nodes hover diameter <points>` from the `Over diameter:` field and `nodes hover color <#rrggbb>` from the swatch, each sent once its gesture ends |
| tool sidedock `Nodes` frame, `Style` group, `Selected` row | `nodes selection diameter <points>` from the `Over diameter:` field and `nodes selection color <#rrggbb>` from the swatch, each sent once its gesture ends |
| node table, id cell | `select node <id>`, or `select node <id> toggle` with `Shift` held - the same lines the 3D view queues, so the row and the node marker are chosen together |
| node table, coordinate fields | `model node move <id> <x> <y> <z>`, sent once when the drag or the typed edit ends - one command per gesture; when the edited row is part of a **multi-node selection**, one line per selected node, each keeping its own other two coordinates |
| node table, picking cells | a click picks a coordinate cell, `Ctrl`/`Shift` adds or drops one, and a click on a picked cell keeps the set; a picked cell lights the rounded plate of its field (`colors set highlighted`, with a derived ring and lettering) instead of painting over the cell; a value entered in a picked cell sends one `model node move <id> <x> <y> <z>` per picked node it moved (a fill) - a click anywhere in a cell starts its edit, and only a value that really changed is a command |
| node table, column separators | dragged to resize a coordinate column (gesture, remembered for the session); a sheet wider than the panel pans in the well |
| node table, `×` | `model node delete <id>` |
| node table, `+` row and `Add` | `model node add <x> <y> <z>`, with the coordinates typed in the row |
| node table edge drag | follows the pointer and writes `NodeTableLayout.width` directly (gesture), the same field `nodetable width` writes; a drag that reaches the window edge queues `nodetable hide` instead of leaving a sliver; the edge is drawn in the **drag edge color** |
| 3D view, node tool armed, left click | `model node add <x> <y> 0` for the point under the pointer (on the grid while `snap grid` is on) |
| 3D view, no tool armed, pointer over a node | highlights that node (a pointer transient of the viewport - no command, nothing in the log) |
| 3D view, no tool armed, left click on a node | `select node <id>` - the previous selection is dropped |
| 3D view, `Shift` + left click on a node | `select node <id> toggle` - adds it, or drops it when it is already selected |
| 3D view, no tool armed, left click on the empty view | `select clear` (nothing is logged while nothing is selected) |
| 3D view, right click while something is selected | opens the node context menu at the pointer |
| node context menu, `Delete` | one `model node delete <id>` per selected node, in id order |
| node context menu, `Move…` | `model node move` - opens the **Move nodes** dialog |
| Move nodes dialog, `OK` | one `model node move <id> <x> <y> <z>` per selected node that the offset moves, in the project unit |
| `Esc`, while an editing tool is armed | `model node tool off` - the shortcut queues the line, and it is inert while a dialog, a popup or the console prompt owns the keyboard |
| `Esc`, while no tool is armed and something is selected | `select clear` |
| tool sidedock edge drag | writes `SidebarLayout.width` directly (gesture), the same field `sidebar width` writes; the bar grows or shrinks over the 3D view, and the edge is drawn in the **drag edge color** while hovered or dragged |
| `View ▸ Perspective mode` (submenu) | one radio item per mode: `view projection perspective` / `view projection parallel` |
| `Settings ▸ Units…` | `units dialog` |
| `Settings ▸ UI Settings…` | `ui settings` |
| Units dialog `OK` | three lines, one per family: `units length …` + `units angle …` + `units force …` (the lines `units` prints) |
| `Help ▸ Command Reference` | `help` |
| UI Settings dialog `OK` | `colors set background …` + `colors set frame …` + `colors set dialog …` + `colors set top …` + `colors set intermediate …` + `colors set highlighted …` + `colors set edge …` + `colors set console …` + `font menu size …` + `font console size …` + `language …` + `view navigation …` + `gizmo corner …` + `gizmo size …` + `menu background …` + `menu text …` + `menu font size …` (the lines `colors`, `font`, `language`, `view navigation`, `gizmo` and `menu` print) |
| UI Settings ▸ `Colors` tab | the pickers labelled `Background frame`, `Background dialog`, `Background top level`, `Background intermediate`, `Background highlighted` and `Drag edge color` send `colors set frame <#rrggbb>`, `colors set dialog <#rrggbb>`, `colors set top <#rrggbb>`, `colors set intermediate <#rrggbb>`, `colors set highlighted <#rrggbb>` and `colors set edge <#rrggbb>` on `OK`; the whole chrome previews the colour live while the dialog is open |
| UI Settings ▸ `Language` tab | `language <en\|fr>` on `OK`; previews the language live while the dialog is open |
| UI Settings ▸ `View control` tab | `view navigation <style>` on `OK`; previews the style live while the dialog is open, so the new mouse chords can be tried before accepting |
| UI Settings ▸ `Gizmo` tab | `gizmo corner <corner>` + `gizmo size <points>` on `OK`; previews the corner and size live while the dialog is open, so the gizmo moves while it is being set |
| UI Settings ▸ `Context menu` tab | `menu background <#rrggbb> <opacity>` + `menu text <#rrggbb>` + `menu font size <points>` on `OK`; previews the appearance and the text size live while the dialog is open |
| UI Settings ▸ `Grid` tab | `grid show`/`grid hide` + `grid scale <units>` + `grid subdivision <cells>` + `grid fade <units>` + the two `grid color …` lines on `OK`; previews the grid live while the dialog is open, and its `Reset to defaults` button puts every control of the tab back to the `grid reset` values (applied on `OK`) |
| orientation gizmo, click a ball | `view axis <x\|-x\|y\|-y\|z\|-z>` |
| orientation gizmo, drag it | orbits the camera directly (gesture, like the console edge drag) and cancels a running `view axis` flight |
| orientation gizmo, right-click | opens the contextual menu; its first item sends `view projection parallel` (or `perspective`, whichever is not in use) |
| console prompt `Enter` | the typed line, verbatim |
| console edge drag | writes `ConsoleLayout.size` directly (gesture), same field `console size` writes; the edge is drawn in the **drag edge color** while hovered or dragged |
| settings file picker, `Open`/`Save` | `settings load "<file>"` / `settings save as "<file>"` - the picker only queues the command |
| settings file picker, drag its title bar | moves the dialog (gesture, the same title-bar move as `ui settings`) and never changes a setting |
| window move / resize / maximize | written to `current.toml` directly (gesture), restored on the next start |

## Persistence

The settings live in one folder. `current.toml` is the **live** file the application owns and always
writes; `defaults.toml` is the read-only reference; every other `*.toml` there (or anywhere else the
user points the picker at) is a **snapshot** taken with `settings save as`.

| File | Role |
|---|---|
| `user_settings/current.toml` | **Live settings**: created on the first start and rewritten whenever a setting changes. Every change goes here, always. |
| `user_settings/defaults.toml` | **Defaults of this build**, rewritten when it is out of date. It documents every key, can be loaded (`settings load defaults`) and is **never** written by a snapshot. |
| any other `*.toml` | **Snapshot** of the live settings, written by `settings save as <file>` and read back by `settings load <file>`. The application never writes it again. |

| Platform | Folder |
|---|---|
| Windows | `%APPDATA%\rFEA\user_settings` |
| macOS | `~/Library/Application Support/rFEA/user_settings` |
| Linux/BSD | `$XDG_CONFIG_HOME/rfea/user_settings`, else `~/.config/rfea/user_settings` |

- The path of the live file is the anchor of the layout: `RFEA_CONFIG` replaces `current.toml` itself
  (`/portable/current.toml`), and `defaults.toml` plus the snapshots live in its folder;
  `settings path` prints the folder and the two files it owns.
- The first start creates `current.toml` from the defaults. An installation of the previous version is
  imported instead of starting over: the profile its pointer named, the profile it created
  (`rfea.toml`), or its single-file `settings.toml` becomes the content of `current.toml`
  (`settings: imported … into …`), and the now dead pointer file is deleted.
- Stored in `current.toml` today: GUI and console colors, the menu and command-line font sizes, the
  interface language, the 3D navigation style, the console's visibility, dock and size, the tool sidedock's
  visibility, dock, tab and width, the node table's visibility and width, the size and colour the node
  markers are drawn with, the orientation gizmo's corner and size, the contextual menus' background colour, opacity,
  text colour and text size, the ground grid's fading distance and two grey levels, the window size and
  position and whether it is maximized. The camera pose, the projection and the console history are
  **not** stored.
- Also **not** stored: the grid's visibility, cell size and subdivision count. They describe the ground
  plane of the model, so they belong to the project rather than to the user - they are session state
  until `io/` saves them with the project file (see [`grid`](#grid)).
- Also **not** stored: the project's display units (length, angle, force). They describe the model, so
  they belong to the project rather than to the user - they are session state until `io/` saves them
  with the project file (see [`units`](#units)).
- Also **not** stored: the **nodes** of the model, the snapping mode and the armed tool. They are the
  project itself, so they are session state until `io/` saves them with the project document (see
  [`model`](#model) and [`snap`](#snap)).
- `current.toml` is written on exit (window close or `quit`) and at most once per second while the
  application runs; `settings save` writes it immediately.
- `save as` takes a **copy**: it never moves the live file, so every later change keeps landing in
  `current.toml`. `load` applies a snapshot's values and rewrites `current.toml` with them, so a
  restart restores what was loaded and the next change still goes to `current.toml`.
- A missing key keeps its default and an unknown key is ignored, so `current.toml` can be edited by
  hand - stop rFEA first, because the running application owns and rewrites it. Deleting it restores
  every default on the next start.
- A file that cannot be parsed is copied next to itself as `.bak` and the defaults are used; a file
  written by a newer rFEA is neither loaded nor overwritten.
- `defaults.toml` is read-only for snapshots: `settings save as defaults` (or picking it in the save
  picker) is refused with `… holds the defaults of this build and is read-only - save under another
  name`. Loading it is the "back to the defaults" path: the values are applied and written into
  `current.toml`, which stays the live file.
- Window geometry is stored in physical pixels and fitted to the monitors that exist at start, so a
  window saved on a screen that is no longer connected comes back on screen instead of off the
  desktop. Loading a snapshot also moves the window to the geometry it records.
- Extending this: a new setting belongs in `SettingsFile` (`src/app/persist.rs`) or in a struct it
  reaches, with serde defaults. The round-trip test in that module then fails to compile until the
  new field is covered, and its fixture comment says what to do.

## Commands

### `help`

```
help [command]
```

| Form | Behaviour |
|---|---|
| `help` | Opens the **Command Reference** dialog: the whole of this file, scrollable. Nothing is written to the console except the `> help` echo and a one-line confirmation. |
| `help <command>` | Prints that command's usage and summary as a single console line. |

- `[command]` is matched case-insensitively and must be a registered verb; anything else produces an
  `unknown command` error.
- The dialog dismisses on `Close`, `Esc` or a click on the backdrop.
- This file is embedded in the binary at build time (`COMMAND_REFERENCE` in `src/command/mod.rs`),
  so the dialog always shows the verbs the running application registers -
  `the_command_reference_matches_the_registry` fails `cargo test` the moment they drift apart.

Effect: `OpenHelpDialog` (no argument); no effects with `[command]`.

### `echo`

```
echo <text...>
```

- `<text...>` - everything that follows, joined by single spaces (use `"…"` to keep a sequence).
- Without arguments it prints an empty line.

Prints text only.

### `clear`

```
clear
```

Empties the console log. The command's own `> clear` echo is written afterwards, so the log ends up
containing that single line.

Effect: `ClearLog`.

### `undo`

```
undo
```

Reverts the last change made to the **model**: a node, a member, a material, a section, a support or
a load that was created, moved, edited or deleted - from a `model …` command as much as from a
gesture in the 3D view.

- Only model changes are recorded. A camera move (`view axis`, `view reset`), a projection switch, a
  grid display toggle, a console or tool sidedock resize, a colour, font, language or dialog setting
  is **never** on the history, so `undo` cannot touch the view.
- One model change is one entry: dragging a coordinate in the node table or clicking with the node
  tool commits once per gesture, so the console never fills with intermediate states.
- A new model change drops the redo side of the history.
- While nothing has been recorded the command answers `nothing to undo - no action has changed the
  model yet`.

Prints one line: `undid <the line the change printed>` - e.g. `undid node 3 added at (1, 2, 0)` - or
why there is nothing to revert.

### `redo`

```
redo
```

Re-applies the change the last `undo` reverted, and re-records it on the undo side, so `undo` and
`redo` step back and forth through the same model history.

- Same scope as [`undo`](#undo): model changes only, never the view.
- It prints `redid <the line the change printed>`, or `nothing to redo - no action has been undone
  yet` while nothing has been undone.

### `console`

```
console <show|hide|toggle|dock <side>|size <points>|focus>
```

| Sub-command | Arguments | Behaviour |
|---|---|---|
| `show` | - | Shows the panel. |
| `hide` | - | Hides the panel. |
| `toggle` | - | Flips visibility. |
| `dock` | `bottom` \| `top` \| `left` \| `right` (case-insensitive) | Docks the panel to that edge **and shows it**. |
| `size` | positive number of egui points | Thickness along the dock axis; clamped to `80 … 85 %` of the viewport. Applies to a hidden panel when it is shown again. |
| `focus` | - | Moves keyboard focus to the prompt. |

Effects: `Console(ConsoleLayout)` and/or `FocusConsole`.

### `sidebar`

```
sidebar [show|hide|toggle | dock <left|right> | tab <tab> | width <points>]
```

| Sub-command | Arguments | Behaviour |
|---|---|---|
| `show` | - | Shows the docked tool sidedock. |
| `hide` | - | Hides the bar. |
| `toggle` | - | Flips visibility. |
| `dock` | `left` \| `right` (case-insensitive) | Docks the bar to that vertical edge **and shows it**. |
| `tab` | `geometry` \| `transform` \| `materials` \| `sections` \| `joints` \| `supports` \| `loads` (case-insensitive) | Selects the tab whose icon is highlighted and whose pane is shown, **and shows the bar**. |
| `width` | positive number of egui points | Width of the whole bar - the icon strip plus the content pane; clamped to `160 … 640`. Applies to a hidden bar when it is shown again. |

- The bar is a column of icon-only tabs on one vertical edge of the 3D view, with the icon strip on
  the viewport side and the content pane out to the window edge. The tabs, in the order the icons are
  stacked: `geometry` (nodes and members), `transform` (move, rotate and copy), `materials`, `sections`,
  `joints`, `supports`, `loads`. A tab is identified by its glyph alone; its translated name is the
  tooltip, and the token above is what the command line - and the click - uses.
- The open tab is drawn as part of its pane: it takes the pane fill and runs into it, while the other
  icons stay dimmed, so the strip reads as tabs rather than as a row of buttons.
- The chrome colours are fixed: icon strip `#181818`, tab and pane `#303030` (the open tab merges with
  the pane) and, for the resize edge under the pointer or being dragged, `#CCCCCC`.
- The side, the tab, the width and the visibility are stored in the `[sidebar]` table of the
  active user settings file, so the bar reopens where it was left.
- The content pane shows the tab's title and, once the tab has one, that tab's editor - the chrome never
  carries explanatory text - and it is where the domain editors land (`model/`). The `geometry` pane is
  the first one with an editor: it stacks four collapsible frames - `Nodes`, `Beams`, `Helpers` and
  `Settings` - on the **background top level** surface, each headed by an open chevron on its left
  (`>` while the frame is closed, the same chevron turned a quarter turn - `v` - while it is open), the
  frames sitting flush against each other. The whole header row - not just the words - opens and closes
  the frame. Which frames are open is view state of the panel: it has no command and is not written to
  `current.toml`, so a restart shows all four open.
- The `Nodes` frame holds two icon buttons and one size field, and no list: the first button arms the
  [node tool](#model), the second opens the [node table](#nodetable), and the field is the diameter of
  the node markers in centimetres (`0 … 10`, see [`nodes`](#nodes)). Each button is lit while its mode is
  on and its translated name is the hover text; the field sends its line when the gesture ends, and a
  click only ever queues the command. The other three frames stay empty until their editors land.

Effect: `Sidebar(SidebarLayout)`.

### `nodetable`

```
nodetable [show|hide|toggle | width <points>]
```

| Sub-command | Arguments | Behaviour |
|---|---|---|
| `nodetable` | - | Prints the two canonical commands that reproduce the panel: `nodetable show`/`hide` and `nodetable width …`. |
| `nodetable show` \| `hide` \| `toggle` | - | Shows, hides or flips the node table - the docked spreadsheet of the model's nodes. |
| `nodetable width <points>` | positive number of egui points, clamped to `200 … 720` | Width of the panel **and shows it**. |

- The table is docked to the **left edge** of the window, between the application bar and the status
  bar, on the `background dialog` surface; the spreadsheet itself sits in a recessed well on the
  **background intermediate** surface. A left-docked tool bar takes the outer column first, so the
  table hugs the room beside it, and the console and the orientation gizmo keep clear of the table.
- One row per node: its id (the model's own number, **read-only**), its `x`/`y`/`z` coordinates in the
  project unit and a `×` button that deletes it. The sheet's **last row** (`+`) creates a node at the
  coordinates typed beside its `Add` button. A coordinate reaches the model when the gesture ends - one
  `model node move` per drag - so a drag is one log line and one entry on the undo history. The colour is
  not a row: every node is drawn with the one colour of the `Nodes` frame (see [`nodes`](#nodes)).
- Every node the **3D view** has selected is the **chosen line** of the sheet: its whole row takes the
  highlighted surface (`colors set highlighted`, lettered with the foreground derived from it), so a click
  in the viewport is visible in the table as well, and the table is the precise read-out of that selection.
  The picking of *cells* (the fill, below) is a separate, widget-owned thing: a picked cell lights its own
  field, a selected node lights its row.
- The row under the pointer lights a **weaker band** than a chosen one - the highlighted surface tinted
  over the well - so "the pointer is on this row" never reads as "this row is selected". Hovering never
  repaints the *lettering*: the drag edge colour this panel installs for its resizable edge would otherwise
  bleed into a hovered label, button or number, so the table puts the resting stroke back for its body.
- The **id cell is the selection handle** of a row: a click selects that node - in the sheet *and* in the
  3D view, because both read the one selection - and `Shift`+click adds it, or drops it when it is already
  selected. It queues exactly the line the 3D view queues, `select node <id>` or `select node <id> toggle`,
  so the console records a pick made here like any other action.
- The sheet is an `egui_extras` table: the centred header row (`#`, `x`, `y`, `z`) stays visible while the
  rows scroll, every other row is striped, the id and action columns keep their width, and the
  three coordinate columns can be **widened or narrowed by dragging their separators**. A sheet wider than
  the panel pans inside the well, so it never pins the panel edge the user drags.
- A coordinate cell can be **picked**: a click picks it alone, `Ctrl` (or `Shift`) adds a cell or drops
  one, and a plain click on an already picked cell keeps the set (so it can be clicked into to type the
  value). A value entered in **any** picked cell fills **every** picked cell - the model is updated with
  one `model node move` per node the fill moved, in selection order - so one edit is one log line per
  node and one undo entry per node.
- A value typed into a row of a **multi-node selection** fills that same column of the whole selection:
  with the nodes of the 3D view selected, setting `x` on one of their rows queues one
  `model node move <id> <x> <y> <z>` per selected node, each keeping its own `y` and `z`. The model
  decides which nodes really move - a selected node already at that value gets no line - and a row that
  is *not* part of the selection edits only itself. A picked cell and the selection can name the same
  node; it still gets **one** line.
- The table is **view state**, so it is stored in the `[node-table]` table of the active user settings
  file and reopens where it was left. The nodes it lists are **project** state (see
  [`model`](#model)).
- The GUI control is the table icon of the tool sidedock's `Nodes` frame, which queues
  `nodetable toggle`; dragging the panel's edge writes the same width this verb does, and the edge is
  drawn in the **drag edge color**. The edge follows the pointer, the released width is the one the
  panel keeps, and **a drag that reaches the window edge puts the panel down**: it queues
  `nodetable hide`, so the `Nodes` frame's icon goes dark and the console records the gesture - the
  panel never shrinks to a sliver. The width stored by a drag is floored at `200` points, so a panel
  reopened after such a drag comes back at a usable size.

Effect: `NodeTable(NodeTableLayout)`.

### `nodes`

```
nodes [size <centimetres> | color <#rrggbb> | hover [diameter <points> | color <#rrggbb>]
      | selection [diameter <points> | color <#rrggbb>]]
```

| Form | Behaviour |
|---|---|
| `nodes` | Prints the six canonical commands that reproduce how the markers and their two highlight circles are drawn: `nodes size …`, `nodes color …`, then the hover pair and the selection pair. |
| `nodes size <cm>` | Diameter of the sphere a node is drawn as, in centimetres; clamped to `0 … 10` and rounded to a tenth. `0` collapses the markers, which is how they are hidden. |
| `nodes color <#rrggbb>` | Colour **every** node marker is painted with. `#` is optional on input and the line prints it uppercase. |
| `nodes hover` | Prints the two canonical commands of the circle drawn around the node under the pointer: `nodes hover diameter …` then `nodes hover color …`. |
| `nodes hover diameter <points>` | How much **larger than the marker** that circle is drawn, in points; clamped to `0 … 40` and rounded to a tenth. `0` puts the circle on the marker itself. |
| `nodes hover color <#rrggbb>` | Colour of that circle. |
| `nodes selection` | Prints the two canonical commands of the circle drawn around a selected node - and of the id beside it. |
| `nodes selection diameter <points>` | Extra diameter of the selection circle, in points, `0 … 40`. |
| `nodes selection color <#rrggbb>` | Colour of the selection circle **and** of the id tag of a selected node. |

- A node is drawn as an unlit sphere, and `size` is how wide that sphere is while `color` is the one
  colour of every marker: both apply to the whole model at once, because a node carries its position
  and nothing else. The glyph is a unit sphere scaled per marker, so a change costs a rebuild of the
  scene, not a new mesh.
- The node tool's ghost marker takes the same size and colour, so the point about to be created looks
  like the node it will become.
- The two circles are the highlight the viewport draws (see [`select`](#select)): a ring around the node
  under the pointer and around every selected node, with the id of each selected one beside its ring.
  Their **diameter is how much wider than the marker** they are drawn, in screen points, so a circle
  keeps its distance from the node at any zoom; the id itself has no background and is lettered in the
  selection colour, so the viewport shows through.
- Every value is a **display** preference: the model carries none of them, so nothing here is a
  `Scope::Model` change and nothing here can be undone. They are stored in the `[nodes]` table of the
  active user settings file as `size`, `color`, `hover_diameter`, `hover_color`, `selection_diameter`
  and `selection_color`; the `Nodes` frame of the tool sidedock holds the same values in one titled
  `Style` group of three rows - the marker (`Size:`, `Color:`), the hover circle and the selection
  circle (each `Over diameter:`, `Color:`) - and every row stacks its second control under the first
  when the bar is too narrow to hold both. A gesture sends one line: one per drag, typed edit or pick.
- Hovering or selecting a node changes what the viewport **highlights**, never what the `Style` group
  edits: the values are global, so the fields already describe how the highlighted node is drawn - and
  every other node with it.
- A size of `0` keeps the nodes in the model (they are still listed, editable and selectable); it only
  stops drawing them.

Effect: `Nodes(NodeDisplay)`.

### `select`

```
select [node <id>... [add|remove|toggle] | clear]
```

| Form | Behaviour |
|---|---|
| `select` | Prints the line that restores the selection: `select node 1 3`, or `select clear`. |
| `select node <id>...` | Selects exactly those nodes, dropping whatever was selected before. |
| `select node <id>... add` | Adds them to the selection. |
| `select node <id>... remove` | Drops them from the selection. |
| `select node <id>... toggle` | Adds each node that is not selected and drops each one that is - what a `Shift`+click queues, so the click and the line mean the same thing. |
| `select clear` | Empties the selection. |

- Selection is **view** state: the model says nothing about it, so nothing here is undoable and nothing is written to the project or to the user settings file.
- This verb is the only writer of the selection. A click in the 3D view queues exactly these lines: a click on a node sends `select node <id>`, `Shift`+click sends `select node <id> toggle`, and a click on the empty view sends `select clear` (which logs nothing while there is nothing to clear).
- **Hovering is not a command.** The node under the pointer is highlighted by the viewport, a pointer transient deliberately kept out of the log - it changes with every pixel of the mouse. It is *kept* while the pointer is over a panel, so the highlight the user just made is the one the panel is still about.
- The **overlay** marks a selected node with a ring and with its **id**, a hovered one with a thinner ring; both circles take their extra diameter and their colour from [`nodes`](#nodes) (`hover diameter|color`, `selection diameter|color`), and the id is lettered in the selection colour **with no background**, so the viewport shows through. A node that is both keeps the selected look. Rings are drawn in screen space on the 3D view, clipped to the band the docked panels leave free, so nothing is painted over the console, the tool bar or the node table. A marker hidden by `nodes size 0` still selects: its ring falls back to a minimum radius.
- The ids are the numbers [`model node list`](#model) prints. A node the model does not hold fails the whole line with `invalid value "9" - expected the id of an existing node`, and a node that disappears from the model - deleted, or left behind by an undone addition - leaves the selection with it.
- `Esc` queues `select clear` while no tool is armed; with a tool in hand it puts the tool down first, and
  while the node context menu is open it closes that menu instead.
- The **node context menu** is what the selection is for: a right-click on the 3D view opens it with
  `Delete` (one `model node delete` per selected node) and `Move…` ([`model node move`](#model), the dialog
  that moves the whole selection by one offset). It closes on its own item, on `Esc`, on a click outside
  it, or as soon as the selection empties.
- The **node table** follows the selection, and drives it: the row of every selected node is the chosen
  line of the sheet, and a click on a row's **id** queues `select node <id>` (`Shift`+click
  `select node <id> toggle`), so the table is the precise read-out of what was picked in the view - and a
  place to pick it from, with the same gesture.
- The node table keeps a picking of its own - of *cells*, not of nodes ([`nodetable`](#nodetable)) - and
  it is widget state: the two never interfere, and this selection is not what a picked cell means.
- GUI controls: the 3D view itself (see the bindings table above). The node table's `×` deletes through [`model node delete`](#model), which prunes the selection with the node.

Effect: `Selection(<ids>)`.

### `colors`

```
colors [set background solid <#rrggbb>
      | set background gradient <#start> <#end> [<direction>]
      | set frame <#rrggbb>
      | set dialog <#rrggbb>
      | set top <#rrggbb>
      | set intermediate <#rrggbb>
      | set highlighted <#rrggbb>
      | set edge <#rrggbb>
      | set console <#background> <#text>
      | reset]
```

| Form | Behaviour |
|---|---|
| `colors` | Prints the eight canonical commands that reproduce the current colors. |
| `set background solid <color>` | Flat viewport background (also the frame clear color). |
| `set background gradient <start> <end> [direction]` | Two-color background. `direction` ∈ `vertical`, `horizontal`, `diagonal-down`, `diagonal-up`; omitted keeps the current direction. |
| `set frame <color>` | **Background frame color** (default `#181818`): the surface of the application bar, the status bar, the tool sidedock strip, the dialog frames and the tabs of a dialog that are not open. |
| `set dialog <color>` | **Background dialog color** (default `#303030`): the raised surface of the open tab and of the content beside/below it (the tool sidedock pane and every dialog body). |
| `set top <color>` | **Background top level color** (default `#242424`): the fill of every section inside a dialog body (`chrome::section`) and of every collapsible frame of a tool pane (`chrome::collapsible`), e.g. the three groups of the `Colors` tab and the four frames of the `geometry` pane - one step darker than the body, so a section reads as cut into it. |
| `set intermediate <color>` | **Background intermediate color** (default `#363636`): the recessed area inside a section, e.g. the text preview of the `Fonts` tab. |
| `set highlighted <color>` | **Background highlighted color** (default `#656565`): the background of a chosen line, e.g. the row of the style in use in the `View control` table. |
| `set edge <color>` | **Drag edge color** (default `#CCCCCC`): the highlight of **every edge the user can drag** - the console panel edge and the tool sidedock edge - while it is hovered or being dragged. |
| `set console <background> <text>` | Console panel fill and text/hint color; the outline is a 50/50 blend of both. |
| `reset` | Every GUI color (background, the five chrome surfaces, the drag edge **and** console) back to the defaults. |

Effect: `Colors(GuiColors)`.

A tab is drawn as the tab of its content: the open one takes the **dialog** colour and runs into what
it opens, the others stay flat on the **frame** colour. Inside a body, a group of controls is a
**top level** section and a recessed preview inside it is an **intermediate** well; a chosen line takes
the **highlighted** colour. Foregrounds (icons, tab labels, dialog text, section titles) are derived from
the surface they sit on, so a light colour stays readable. Any edge that can be dragged uses the
**drag edge** colour for its hover/drag highlight - a new draggable edge takes the same colour, never one
of its own.

### `font`

```
font [menu|console] [size <points>|reset]
```

| Form | Behaviour |
|---|---|
| `font` | Prints the two canonical commands that reproduce the current sizes (`font menu size …` and `font console size …`). |
| `font <target>` | Prints the canonical command for that one size. |
| `font <target> size <points>` | Sets that size. The value is clamped to `8 … 32` points. |
| `font <target> reset` | Puts that size back to the default `13` points; the other size is untouched. |

- `<target>` is `menu` (menu bar, dialogs, labels and the command reference) or `console` (the
  command-line log and prompt). The two sizes are independent settings with the same limits and the
  same default, so tuning one never moves the other.
- Both sizes are stored in the `[fonts]` table of the active user settings file, as `menu` and `console`. The text
  size of a contextual menu is part of [`menu`](#menu), not of `font`.

Effect: `Fonts(FontSettings)`.

### `menu`

```
menu [background <#rrggbb> <opacity> | text <#rrggbb> | font size <points> | reset]
```

| Form | Behaviour |
|---|---|
| `menu` | Prints the three canonical commands that reproduce the current appearance (`menu background …`, `menu text …` and `menu font size …`). |
| `menu background <color> <opacity>` | Sets the background colour of every contextual menu and its opacity. `<opacity>` is a fraction in `0 … 1`, clamped to `0.2 … 1`. |
| `menu text <color>` | Sets the colour of the menu items. |
| `menu font size <points>` | Sets the menu text size, clamped to `8 … 32` points like every other text size. |
| `menu reset` | Background, opacity, text colour and text size back to their defaults (`#1B1B1F`, `0.85`, `#EBEBEB`, `13` points); the line it ran is echoed. |

- A contextual menu opens on a **right-click on the orientation gizmo** (see [`gizmo`](#gizmo)); its
  first item switches the projection, i.e. it sends `view projection parallel` or
  `view projection perspective`.
- The colours are stored opaque and the transparency separately (`background`, `opacity`, `text` and
  `font-size` in the `[menu]` table of the active user settings file), so fading a menu never loses the colour that
  was picked and the text colour is never faded along with the frame.
- The text size lives here rather than in [`font`](#font) because a menu is the only surface it sizes.
- The `Context menu` tab of `ui settings` edits all four values and previews them on a checkerboard.

Effect: `Menu(MenuSettings)`.

### `language`

```
language [en|fr]
```

| Form | Behaviour |
|---|---|
| `language` | Prints the canonical `language …` command that reproduces the current interface language. |
| `language <code>` | Switches the interface language. `<code>` is `en`/`fr`, also accepted as `english`/`french` (case-insensitive). |

- Only the interface chrome (menus, dialog titles, tabs, labels, buttons and the console prompt hint)
  is translated. **Command names, arguments, usage lines and console log output are always English**
  in every language - see `.clinerules/50-localization.md`.
- The strings live in `res/i18n/<language>.toml`, compiled into the binary at build time (`build.rs`
  -> `static Translations`); nothing is read or parsed at runtime.

Effect: `Language(Language)`.

### `ui`

```
ui settings
```

Opens the modal `UI Settings…` dialog, which has a `Colors` tab, a `Fonts` tab, a `Language` tab, a
`View control` tab, a `Gizmo` tab, a `Context menu` tab and a `Grid` tab. The `Colors` tab is three
titled sections: `3D viewport` (the viewport background), `Global application` (the five chrome surfaces
`Background frame`, `Background dialog`, `Background top level`, `Background intermediate` and
`Background highlighted`, plus the drag edge color, see [`colors`](#colors)) and `Command line` (the
console palette); the `Fonts` tab is two sections, `Size settings` (one slider per text size, menu and
command line) and `Preview` (a sample on the intermediate surface); the `View control` tab holds the
table of the `Orbit`/`Pan`/`Zoom` chords of each style and **clicking a row picks that style** (see
[`view`](#view)) - the row in use takes the highlighted background and its chords are bold, so the
chords that actually apply stand out while the other styles stay comparable; the `Gizmo` tab holds a
live preview of the view in which **clicking a corner places the gizmo there** (the zone under the
pointer is outlined and named) plus the size slider (see [`gizmo`](#gizmo)); the `Context menu` tab is
three sections, `Background` (colour and opacity), `Font` (text colour and size) and `Preview` (a menu
item over a checkerboard, so the transparency is visible, see [`menu`](#menu)); the `Grid` tab is three
sections, `Grid settings` (the `Show grid` switch, cell size, subdivision count and fading distance),
`Line ticks` (the two line colours) and `Reset` (a `Reset to defaults` button, see
[`grid`](#grid)). Every section is drawn on the **background top level** colour. Edits are previewed
live and, on `OK`, the dialog sends the canonical `colors set …`
lines, the canonical `font menu size …` and `font console size …` lines, the canonical `language …`
line, the canonical `view navigation …` line, the canonical `gizmo corner …` / `gizmo size …` lines,
the canonical `menu background …` / `menu text …` / `menu font size …` lines and the canonical
`grid …` lines (so the log records the accepted settings). `Cancel`, `Esc` and a backdrop click restore
the values captured when the dialog opened.

The dialog opens centred on the view and can be moved out of the way by dragging its title bar (the
pointer shows a grab hand there). The position is not a setting: it is never written to
the active user settings file, and the dialog opens centred again the next time.

Effect: `OpenUiSettingsDialog`.

### `view`

```
view [reset | navigation [blender|autocad|maya|viewer] | axis <x|-x|y|-y|z|-z> | projection [perspective|parallel]]
```

| Sub-command | Arguments | Behaviour |
|---|---|---|
| `reset` | - | Puts the orbit camera back to its spawn pose (focus, radius, yaw, pitch) **and** back to `perspective`. |
| `navigation` | - | Prints the canonical `view navigation …` command for the style in use. |
| `navigation` | `blender` \| `autocad` \| `maya` \| `viewer` (case-insensitive) | Switches the mouse bindings of the 3D viewport. |
| `axis` | `x` \| `-x` \| `y` \| `-y` \| `z` \| `-z` (case-insensitive) | Glides the camera onto that axis over 0.3 s, looking at the model from that side: `z` is the top view, `-y` the front view. |
| `projection` | - | Prints the canonical `view projection …` command for the mode in use. |
| `projection` | `perspective` \| `parallel` (case-insensitive) | Switches between the perspective and the orthographic (parallel rays) projection, keeping the apparent size of the model. |

The world is **Z-up**: `+X` and `+Y` span the ground plane and `+Z` points up, so `view axis z` looks
straight down with `+Y` up and `+X` to the right, and `view axis -y` is the classic front view.

- `axis` has no printing form: an axis view is an impulse, not a state the camera keeps, so it is only
  echoed as the line it applied. Every other view setting prints the command that reproduces it.
- An axis view is the same action as clicking a ball of the [orientation gizmo](#gizmo); a running flight
  is cancelled by any manual orbit, pan or zoom, so the mouse always wins.
- The `projection` mode is session state, not a setting: it is not written to the active user settings file, and
  `view reset` puts it back to `perspective`. The `View ▸ Perspective mode` submenu lists both modes as
  radio items and fills the one in use, so the menu, the orientation gizmo's contextual menu and the
  console always agree.
- Switching projection keeps the zoom: the parallel view covers the same world height the perspective
  one sees at the focus distance, and it keeps that height when the window is resized.

The four navigation styles, i.e. the table the `View control` tab of `UI settings` shows:

| Style | Orbit | Pan | Zoom |
|---|---|---|---|
| `blender` | middle drag | `Shift` + middle drag | wheel |
| `autocad` | `Shift` + middle drag | middle drag | wheel |
| `maya` | `Alt` + left drag | `Alt` + middle drag | wheel |
| `viewer` (default) | `Ctrl` + middle drag | middle drag | wheel |

- The wheel zooms in every style; no other chord changes the camera distance.
- The bindings are one function in `src/viewport/orbit.rs`, which is what the `View control` table
  describes, so the text and the behaviour cannot drift apart.
- `autocad` is the AutoCAD bindings: the middle drag pans and `Shift` + middle drag orbits.
- The style is stored as `navigation = "blender" | "autocad" | "maya" | "viewer"` in the active user settings file
  and restored on the next start; the camera pose itself is not persisted.
- Panning, orbiting and zooming only move the camera.

Effects: `ResetCamera` + `Projection(ViewProjection::Perspective)` (`reset`), `Navigation(NavigationStyle)`
(`navigation <style>`), `ViewAxis(ViewAxis)` (`axis <name>`), `Projection(ViewProjection)`
(`projection <mode>`).

### `gizmo`

```
gizmo [corner <top-right|top-left|bottom-right|bottom-left> | size <points>]
```

| Form | Behaviour |
|---|---|
| `gizmo` | Prints the two canonical commands that reproduce the current placement. |
| `gizmo corner <corner>` | Moves the gizmo to that corner of the 3D view (case-insensitive). |
| `gizmo size <points>` | Sets the diameter of the gizmo; clamped to `48 … 240` points. |

- The gizmo is the Blender-style axis ball: a coloured ball with its letter at the `+X`, `+Y` and `+Z`
  ends (each joined to the centre by a coloured spoke) and a hollow ball at the opposite end of each
  axis.
- Hovering a ball lights it up: the labelled ones turn their letter white, the hollow ones reveal `-X`,
  `-Y` or `-Z`. Hovering the gizmo itself shows the grey disc, which is its drag handle: dragging orbits
  the view (a gesture, so nothing is logged). Clicking a ball is the same as `view axis <name>`.
- The gizmo is drawn inside the free part of the 3D view - below the menu bar, clear of a docked console
  - so the corner it names is the corner the user actually sees.
- The placement is stored in the `[gizmo]` table of the active user settings file as `corner` and `size`; the `Gizmo`
  tab of `ui settings` edits the same two values and sends these commands on `OK`.

Effect: `Gizmo(GizmoSettings)`.

### `grid`

```
grid [show|hide|toggle | scale <units> | subdivision <cells> | fade <units> |
      color <minor|major> <#rrggbb> | reset]
```

| Form | Behaviour |
|---|---|
| `grid` | Prints the six canonical commands that reproduce the current grid. |
| `grid show` \| `hide` \| `toggle` | Draws or hides the ground grid on the `z = 0` plane. |
| `grid scale <units>` | Size of one minor cell in world units; clamped to `0.001 … 1000`. |
| `grid subdivision <cells>` | Minor cells between two major lines; clamped to `1 … 100`; `1` draws a single-level grid. |
| `grid fade <units>` | Fading distance in world units; clamped to `5 … 5000`. The grid starts to fade at half of it and is gone at the distance. |
| `grid color <target> <color>` | Repaints one grey level. `<target>` is `minor` or `major` (case-insensitive). |
| `grid reset` | Visibility, cell size, subdivision count, fading distance and the two greys back to their defaults. |

- The grid is the Blender-style ground grid: a thin grey line one cell apart, a line every subdivision,
  a **red** line along the `X` axis (`y = 0`) and a **green** line along the `Y` axis (`x = 0`), all
  through the origin.
- **The axis colours are fixed**: `X` is always red and `Y` always green, in every theme and language.
  They are the orientation cue of the ground plane, not a preference, so neither this command nor the
  `Grid` tab offers them - only the two grey levels are editable.
- It is one infinite plane shaded in the fragment shader: the lines stay about one pixel wide at any
  zoom. **Every level fades with the same curve**: the screen-space density of the minor cells dissolves
  the whole grid where its cells drop below a pixel (which keeps a grazing view from aliasing), and the
  fading distance cuts it at the same place along the view, so the major lines never linger past the
  minor ones.
- The fading distance is measured along the view: in a perspective view it is the distance to the ground
  point, so a bigger value reaches closer to the horizon; a top or parallel view looks at the plane from
  a constant depth, so nothing fades there and the grid stays sharp across the whole view.
- The fading distance and the two greys are user settings (the `[grid]` table of the active user settings file). The
  visibility, the cell size and the subdivision count describe the ground plane of the model, so they
  belong to the **project** - they are session state for now and will be saved with the project file
  rather than per user, and they start at their defaults on every launch.
- The opacity of each level is a fixed style constant (minor lines faintest, then the major ones, the
  axes strongest); the stored greys are opaque, like every other colour the commands print.
- Each level **replaces** the fainter one: a major line is drawn in the major colour instead of a blend
  with the minor line under it, and an axis line hides both greys. What you set is what you see.
- No menu item: the `Grid` tab of `ui settings` is the GUI control, and it sends these commands on `OK`.
  Its `Reset to defaults` button (and the dialog's own `Reset` while the tab is visible) only puts the
  draft back to these defaults - `OK` then records the six lines, so the console stays the truth.

Effect: `Grid(GridSettings)`.

### `snap`

```
snap [grid [on|off|toggle]]
```

| Form | Behaviour |
|---|---|
| `snap` | Prints the canonical command that reproduces the snapping modes: `snap grid on` or `snap grid off`. |
| `snap grid` | Names the target without changing it - same output as `snap`. |
| `snap grid on` \| `off` \| `toggle` | Switches grid snapping on or off; `toggle` flips the mode in use. |

- `grid` is the only snapping target today: with it on, the editing tools land on the nodes of the
  ground grid. The [node tool](#model) is what reads it: a node it places lands on the nearest grid
  node instead of the exact point under the pointer, and the ghost marker shows where that is before
  the click. The cell size is [`grid scale`](#grid).
- The mode is **project** state, not a user setting: it describes the model being edited, so it is
  **not** written to the live settings file and starts `off` on every launch until `io/` saves it with
  the project file - the same split as the [grid](#grid)'s visibility, cell size and subdivision count
  and the [units](#units).
- The GUI control is the **status bar**, the strip along the bottom edge of the window (below the
  console when it is docked at the bottom, drawn on the **background frame color** like the application
  bar). Its right edge carries the display units of the project (see [`units`](#units)), and the
  **first icon** counted in from that section is the grid snapping mode: it is lit while the mode is on
  and queues `snap grid toggle`, so clicking it and typing that line are the same action. The controls
  are icon-only - the translated name is the hover text, no explanatory prose. The **left edge** of the
  same strip is the read-out of the tool in hand (see [`model`](#model)): `Select` while no editing tool
  is armed.

Effect: `Snap(SnapSettings)`.

### `units`

```
units [length <m|cm|mm> | angle <deg|rad> | force <N|daN|kN> | dialog]
```

| Form | Behaviour |
|---|---|
| `units` | Prints the three canonical commands that reproduce the current units. |
| `units length <m\|cm\|mm>` | Sets the length unit of the project. |
| `units angle <deg\|rad>` | Sets the angle unit of the project. |
| `units force <N\|daN\|kN>` | Sets the force unit of the project. |
| `units dialog` | Opens the **Units** dialog (the `Settings ▸ Units…` item and the status bar's units section); its `OK` sends the three `units …` lines. |

- Units are **project** state, not user settings: they are **not** written to the live
  settings file and start at their defaults (`m`, `rad`, `kN`) on every launch until
  `io/` saves them with the project file - the same split as the [grid](#grid)'s
  visibility, cell size and subdivision count.
- The symbols are SI and identical in every language, so they are not translated; the
  argument is matched case-insensitively (`units force KN` = `units force kN`).
- There is no `reset` form: the defaults are what the model starts from, so selecting
  them is just another `units …` line.
- Units are edited in their own `Settings ▸ Units…` dialog rather than in a tab of
  [`ui settings`](#ui), because they describe the model, not the user.
- The **status bar's right edge** reads them back, e.g. `Unit: m | rad | kN`. The section is a
  control: a left click queues `units dialog`, so it opens the same dialog as `Settings ▸ Units…` and
  the console records the line like any other action. The symbols stay SI in every language; only the
  word in front of them is translated.

Effect: `Units(UnitSettings)` (`length`/`angle`/`force`), `OpenUnitsDialog` (`dialog`).

### `model`

```
model node [list | add <x> <y> <z> | move [<id> <x> <y> <z>] |
            delete <id> | tool [on|off|toggle]]
```

| Form | Behaviour |
|---|---|
| `model` \| `model node` \| `model node list` | Prints every node in id order as `node 1 at (1, 2, 0)`, or `no nodes in the model` while there is none. |
| `model node add <x> <y> <z>` | Creates a node at those coordinates. The model attributes the id (`1`, `2`, `3`, …) and **never reuses** it. |
| `model node move <id> <x> <y> <z>` | Moves an existing node. |
| `model node move` | Opens the **Move nodes** dialog for the selection: `OK` sends one `model node move <id> <x> <y> <z>` per selected node, with the offset typed in the project unit. It fails with `no nodes are selected - select the nodes to move first` while the selection is empty. |
| `model node delete <id>` | Deletes an existing node. |
| `model node tool [on\|off\|toggle]` | Prints or arms the node tool; the bare form prints `model node tool off` or `… on`. |

- Every form that changes the model is **one entry on the undo history**: the command prints the change it made (`node 3 added at (1, 2, 0)`) and [`undo`](#undo) reverts exactly that change, printing `undid node 3 added at (1, 2, 0)`.
- Coordinates are typed and printed in the **project length unit** (see [`units`](#units)); the model stores SI metres, so in a project measured in `mm` the line `model node add 1000 0 0` creates the node one metre from the origin.
- `<id>` is the number `model node list` prints. An id the model does not hold fails with `invalid value "9" - expected the id of an existing node`.
- A node carries its **position and nothing else**: there is no per-node colour and no per-node size. One colour paints every marker and one size scales them all, both set with [`nodes`](#nodes) and stored with the user settings, so two nodes can never disagree about how they look.
- The **node tool** places nodes with the pointer: while it is armed, a click on the ground plane (`z = 0`) queues the `model node add` line for the point under the cursor, so a click and a typed coordinate are the same action, one log line and one undo entry. A dragging gesture never drops a node (that would be a camera move), a view exactly edge-on to the ground has no point to click, and a ghost marker shows where the next node would land.
- With [`snap grid on`](#snap) the tool lands on the nearest node of the ground grid (its cell size is [`grid scale`](#grid)); with it off it uses the exact point under the pointer.
- **`Esc` puts the tool down**: the shortcut queues `model node tool off`, so the console records it like any other action - it is not a hidden path into the state. It is inert while the UI owns the keyboard (a dialog, a popup or the console prompt), where `Esc` already means "close" or "release".
- Nodes are **project** state: they are not written to the live settings file and the model starts empty on every launch until `io/` saves them with the project document.
- GUI controls: the `Nodes` frame of the tool sidedock carries the **node tool** icon, which queues
  `model node tool toggle`, and the [node table](#nodetable) is where the nodes are listed, edited,
  created and deleted. A coordinate reaches the model when the gesture ends, so dragging a value is one
  command and not one per frame. The colour is not a node table control: it is the swatch of the `Nodes`
  frame, which queues [`nodes color`](#nodes).
- Right-clicking the 3D view while something is selected opens the **node context menu**
  (`Delete`, `Move…`): `Delete` queues one `model node delete <id>` per selected node, and `Move…` queues
  `model node move`, the dialog above. The menu is chrome over the view - it is dismissed by its own item,
  by `Esc`, by a click outside it, or when the selection empties - and it never opens over a panel, a
  dialog or the orientation gizmo, which answer their own right-clicks.
- While the tool is armed the **status bar** names it on its **left edge**: `Creating Node` instead of
  `Select`. It is the read-out of the tool in hand, so it always answers "what does the next click do?" -
  and it follows the state the command bus produced, never a separate flag. Beside it, the strip counts
  the selection (`3 selected`) while it is not empty.

Effects: `Model { edit, label }` (one per change), `Tool(NodeTool)` (`tool`), `OpenMoveNodesDialog`
(`move` with no arguments).

### `settings`

```
settings [path | save | save as [<file>] | load [<file>]]
```

| Form | Behaviour |
|---|---|
| `settings path` | Prints the three paths in effect: the settings folder, the live file (`current.toml`, `RFEA_CONFIG` included) and the read-only defaults file. |
| `settings save` | Writes the **live** file now; the log reports the path it was written to. |
| `settings save as <file>` | Writes a **snapshot** of the live settings to `<file>`. The live file stays `current.toml`, so later changes never touch the snapshot. |
| `settings save as` | Opens the **save picker**; its `Save` sends the same command with the chosen path. |
| `settings load <file>` | Applies every setting of `<file>` and rewrites `current.toml` with them, so the next start restores them and later changes keep going to `current.toml`. Loading `defaults.toml` is the reset path. |
| `settings load` | Opens the **load picker**; its `Open` sends the same command with the chosen path. |

- `<file>` is used as typed when it is an absolute path; a bare name (or a relative path) is resolved
  inside the `user_settings/` folder, and `.toml` is appended when the name has no extension:
  `settings save as ada` writes `user_settings/ada.toml`.
- A path with spaces is quoted, like any other argument: `settings save as "C:\my profiles\ada.toml"`.
- `<file>` may not be the read-only defaults file: `settings save as defaults` fails with
  `invalid value "defaults" - expected a name other than the read-only defaults file`, and picking
  `defaults.toml` in the save picker is refused with its own message. The picker lists it marked as
  `(read-only defaults)` so it can be loaded, and marks the live file `(current)`.
- Everything the application remembers lives in `current.toml` (see [Persistence](#persistence)); it is
  written on exit anyway, so `save` is for writing it while rFEA is still running - before taking a
  snapshot or editing it by hand, for example.
- The two pickers are the GUI controls (`File ▸ Load user settings…` / `File ▸ Save user settings…`);
  `settings save` has none and is typed into the console. (It used to be the
  `Settings ▸ Save Settings Now` menu item, which was removed.)
- Both pickers can be carried out of the way by dragging their title bar, exactly like `ui settings`:
  the dialog follows the pointer in the same frame, egui keeps it inside the window, and it opens
  centred again the next time (where a dialog was left is not a setting).
- Without a configuration folder (no `%APPDATA%`/`$HOME`, and no `RFEA_CONFIG`) every form fails with
  `settings are not available: this platform has no configuration folder`; the `File` menu items are
  disabled in that case.
- A file written by a newer rFEA is never overwritten, and `save` / `save as` say so instead of
  pretending; `load` refuses it too.

Effects: `SaveSettings` (`save`), `SaveSettingsAs(Option<PathBuf>)` (`save as`; `None` opens the
picker), `LoadSettings(Option<PathBuf>)` (`load`; `None` opens the picker).

### `quit`

```
quit
```

Closes the application (`AppExit::Success`). No confirmation, no save.

Effect: `Exit`.

## Planned (not implemented yet)

Reserved names, added to the list above only when the owning subsystem lands:

- `file new|open|save|save-as` (needs `io/`)
- `model member|material|section|support|load …` (the rest of `model/`; the nodes land above)
- `solver run|results …` (needs `solver/`)
- `history` (reads the undo stack; the stacks themselves are in `src/command/history.rs`)
- `script run <file>` (needs the plugin/script host)
