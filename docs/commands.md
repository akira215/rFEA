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
| Colors | `#rrggbb`, or `#rrggbbaa` carrying the alpha factor, in the settings that store a transparency in the color (the view colors, the grid, the ghosts, the selection window and a group); the `#` is optional on input; output is always uppercase `#RRGGBB`, and `#RRGGBBAA` while the color is translucent. No named colors. Settings that store RGB only - `colors`, the command-line palette, the viewport background - refuse an eight-digit color. |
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
| Drag edge color | `#CCCCCC`: highlight of every edge the user can drag (console panel, tool sidedock) while hovered or dragged; a tile separator shows it only while it is dragged |
| Viewport background | gradient `#5B9EE8` -> `#999B9F`, direction `vertical` |
| Console colors | background `#121214`, text `#7FEB80` (outline = 50/50 blend of both) |
| UI font | menus `13` points, command line `13` points; both in the range `8 … 32`, set separately |
| Context menus | background `#1B1B1FD9` (the dark neutral `#1B1B1F` at an alpha factor of `0.85`, any alpha allowed), text `#EBEBEB` at `13` points (range `8 … 32`); right-click the orientation gizmo to open one |
| Interface language | `english` (or `french`); commands and the command reference stay English in both |
| 3D navigation | `blender`: middle drag orbits, `Shift` + middle drag pans, wheel zooms |
| Camera | Z-up view: focus `(0, 0, 0.9)`, radius `9`, yaw `0.7 rad` measured from `+X`, pitch `0.35 rad` above the ground plane |
| Projection | `perspective`; `view projection parallel` switches to the orthographic view (not persisted) |
| Orientation gizmo | `top-right` corner of the 3D view, `96` points across (range `48 … 240`) |
| Ground grid | visible, cell size `1` unit with `10` cells per major line, fading distance `200` units; grey lines, red `X` axis, green `Y` axis. Visibility, cell size and subdivision are **project** state, saved in the project document (`file save`); the fading distance and the two greys are user settings (`current.toml`) |
| Snapping | grid, node and middle snapping `off`, node capture radius `12` points, ortho lock `off`; **project** state - session-only, **not** saved in `current.toml` (see [`snap`](#snap)) |
| Input mode | `auto`: a move's vector fields follow the geometry that aimed the move (`Dist`/`θ` on the free plane, deltas on a capture, one axis field under `snap ortho`); **project** state - session-only, **not** saved in `current.toml`; the choice is the default of every move in both views until it is changed again (see [`input`](#input)) |
| Node tool | disarmed; **project** state - session-only, **not** saved in `current.toml`; the status bar reads `Select` until a tool is armed, `Creating Node` while it is (see [`model`](#model)) |
| Beam tool | disarmed; **project** state like the node tool, and the two are mutually exclusive - arming one puts the other down (see [`model`](#model)) |
| Nodes | none at first start; the model attributes the id (`1`, `2`, `3`, …), and a node carries its position only - one colour (`nodes color`) paints every marker; the nodes are **project** state, saved in the project document (`file save`, see [`file`](#file)) and never in `current.toml` (see [`model`](#model)) |
| Beams | none at first start; the model attributes the id (`1`, `2`, `3`, …), and a beam carries the ids of its two ends, its **group** and an orientation about its own axis, measured from the horizontal - the **group's colour** paints the member; **project** state, saved in the project document (`file save`) (see [`model`](#model)) |
| Groups | one, `Default` (id `1`), painted RGBA `250/250/250/255` (`#FAFAFA`); a group carries a **unique name** and a colour - alpha included, so a group paints its members as see-through as the user asked - every member belongs to one, and the group is what paints it (`model group …`). One group is the **current** one - the group every member created from now on joins (`model group current`), named by the status bar and marked as the chosen line of the group table; like the model, it is **project** state, saved in the project document (`file save`) (see [`model`](#model)) |
| Properties | shown, on the `Nodes` sheet, `320` points wide; **view** state, stored in `current.toml`; the panel holds the node table, the beam table, the group table and the section table as its four **tabs** (see [`properties`](#properties)) |
| Selection | none; **view** state - session-only, **not** saved in `current.toml`, not undoable (see [`select`](#select)) |
| Selection window | crossing (pointer left) outline `#90EE90`, fill `#91F09133`; enclosing (pointer right) outline `#ADD8E6`, fill `#AFD7E633` (each fill is its outline's colour at a fifth alpha); **view** state, stored in `[selection-window]` of `current.toml` (see [`select`](#select)) |
| Node markers | `2.5` cm across (range `0 … 10`), painted `#E15555`; the hover ring `4` points wider than the marker in `#FAC882`, the selection ring `6` points wider in `#FAFAFA` (both `0 … 40`); the ghost marker the node tool previews in `#DF545440` (the marker red at a quarter alpha); **view** state, stored in `current.toml` (see [`nodes`](#nodes)) |
| Beam display | `0.8` cm thick (range `0 … 50`); the hover line `2` points wider than the member in `#FAC882`, the selection line `2` points wider in `#FAFAFA` (both `0 … 20`); the local gizmo of a selected beam draws its axes `34` points long (range `8 … 120`); the mid handle of the middle snapping and the snap handle of the beam snapping are `16` points across (both range `0 … 40`, `0` hides one); the ghost member in `#FBFBFB40` (the default group's near-white at a quarter alpha); **view** state, stored in `current.toml` (see [`beams`](#beams)). The members' **colour** is not a display setting: it is the one of their group (see [`model`](#model)) |
| Creation crosshair | `24` points across (range `6 … 120`), painted `#FFFFFF`; its text - the tool's name and the three coordinate fields - `13` points (range `8 … 32`) in `#FFFFFF`; the field taking the keystrokes plated `#00FF00BF`, a locked one `#FF0000BF` (four-fifths alpha), a field that still reads the pointer plated with the frame colour at the alpha of `cursor field color`; shown while a creation tool is armed, stored in `current.toml` (see [`cursor`](#cursor)) |
| Units | length `m`, angles `deg`, forces `kN`; **project** state, saved in the project document (`file save`), never in `current.toml` (see [`units`](#units)) |
| Recent projects | none; the last seven `.rfea` files opened or saved, most recent first, listed by `File ▸ Open recents` (`file recent`); **user** state, stored in `recent` of `current.toml` (see [`file`](#file)) |
| Unsaved changes | a `file new` or `file open` that would replace a document with unsaved work opens the **Unsaved changes** dialog: `Save` (write first, then continue), `Discard` (continue without saving) or `Cancel` (`Esc`, the backdrop); the held-back action waits until one is chosen (see [`file`](#file)) |
| Keyboard shortcuts | `F8` ortho lock, `F9` grid snapping, `F3` node snapping, `F4` middle snapping, `F5` beam snapping, `F6` tangent snapping, `N` node tool, `B` beam tool, `Del` delete the selection; **view** state, stored in `shortcuts.toml` next to `current.toml` (see [`shortcut`](#shortcut)) |
| Window | `1280 x 720` physical pixels, placed by the window manager, not maximized |
| Settings files | `user_settings/current.toml` (the live settings, always written) plus `user_settings/defaults.toml` (read-only defaults) and any snapshot saved with `save as` - see [Persistence](#persistence) |

## GUI bindings

| GUI control | Command |
|---|---|
| `File ▸ Import…` | `file import` (opens the OS open dialog; it then sends `file import "<file>"`) |
| `File ▸ Export… ▸ DXF 2018` … `DWG R14` | the submenu's 14 lines each queue `file export <format> <version>` (`format` is `dxf` or `dwg`; the OS save dialog opens on that filter and the file is written as that release) |
| `File ▸ Load user settings…` | `settings load` (opens the OS open dialog; it then sends `settings load "<file>"`) |
| `File ▸ Save user settings…` | `settings save as` (opens the OS save dialog; it then sends `settings save as "<file>"`) |
| `Edit ▸ Undo` | `undo` |
| `Edit ▸ Redo` | `redo` |
| `View ▸ Command Line` (checkbox) | `console toggle` |
| `View ▸ Tool sidedock` (checkbox) | `sidebar toggle` |
| `View ▸ Properties` (checkbox) | `properties toggle` |
| workspace, drag a pane's tab | moves the pane to another edge or stacks it in a tab group (gesture); the arrangement and the split shares are written to `[tiles]` in `current.toml` |
| workspace, drag a tile separator | resizes the panes on either side (gesture); the new shares are written to `[tiles]` |
| workspace, pane tab close button | none: a pane has no close button - `console hide`, `sidebar hide` and `properties hide` put it down, and its tab leaves the workspace |
| status bar, right edge | the display units of the project, e.g. `Unit: m \| deg \| kN`, read from the [`units`](#units) state: a left click queues `units dialog` |
| status bar icon, read from the left of the icon group | `Node` snapping (`snap node toggle`, a vector ending on a ringed marker), `Middle` snapping (`snap middle toggle`, a member with a triangle at its middle), `Beam` snapping (`snap beam toggle`, a member with an hourglass on it), `Tangent` snapping (`snap tangent toggle`, a circle with a line touching it at 45 degrees), the `Ortho` lock (`snap ortho toggle`, the perpendicular-lines symbol) and `Grid` snapping (`snap grid toggle`, a lattice with its node ringed) - the grid is the icon nearest the display units; each is lit while its mode is on |
| status bar, input-mode group (left of the snapping icons, a divider between the two groups) | `Auto` (a circular arrow around a dot), `Polar` (a ray ending in a dot with the arc that sweeps to it), `Relative` (an arrow from a start dot to an end dot with the two axis legs that decompose it) and `Absolute` (an axis corner with the ringed point it names), read from the left in that order: each queues `input auto` / `input polar` / `input relative` / `input absolute` (see [`input`](#input)), and the mode in hand is lit - the raised dialog surface, like an open tab. Exactly one is lit, and it stays the default across gestures and tools |
| status bar, right click on the node-snap icon | opens its radius popup; the field queues `snap node radius <points>` once the drag or the typed edit ends |
| status bar, left edge | a read-out followed by two controls: the editing tool in hand (`Creating Node`, `Creating Beam`), `Moving` while a move is in flight, or `Select` while none of them is; the selection (`3 nodes`, `2 beams`, or `5 multiple items` while both kinds are picked); then `Current Group: Walls` - the group every member created from now on joins - which opens the list of the model's groups on a click, and a pick queues `model group current <id>` |
| tool sidedock icon, one per tab | `sidebar tab <geometry\|transform\|materials\|sections\|joints\|supports\|loads>` |
| tool sidedock frame header (`geometry` tab) | opens or closes that frame - a panel view state, deliberately **not** a command and not persisted |
| tool sidedock `Nodes` frame, node tool icon | `model node tool toggle` (lit while the tool is armed) |
| tool sidedock `Nodes` frame, table icon | `properties tab nodes` (lit while the `Nodes` sheet is the open one) |
| tool sidedock `Nodes` frame, `Style` group, size field | `nodes size <cm>`, sent once when the drag or the typed edit ends - one command per gesture |
| tool sidedock `Nodes` frame, `Style` group, colour swatch | `nodes color <color>` (alpha included), sent once the color dialog closes - it repaints **every** node at once, and it shares the size field's row (a bar too narrow to hold both stacks them) |
| tool sidedock `Nodes` frame, `Style` group, `Hover` row | `nodes hover diameter <points>` from the `Over diameter:` field and `nodes hover color <color>` from the swatch, each sent once its gesture ends |
| tool sidedock `Nodes` frame, `Style` group, `Selected` row | `nodes selection diameter <points>` from the `Over diameter:` field and `nodes selection color <color>` from the swatch, each sent once its gesture ends |
| tool sidedock `Nodes` frame, `Style` group, `Ghost` row | `nodes ghost color <color>` from the swatch - the ghost marker's own translucent colour - sent once the color dialog closes |
| tool sidedock `Beams` frame, beam tool icon | `model beam tool toggle` (lit while the tool is armed; arming it opens the `Beams` sheet and puts the node tool down) |
| tool sidedock `Beams` frame, table icon | `properties tab beams` (lit while the `Beams` sheet is the open one) |
| tool sidedock `Beams` frame, `Style` group, size field | `beams size <cm>`, sent once when the drag or the typed edit ends (the member's **colour** is its group's - see the group table below) |
| tool sidedock `Beams` frame, `Style` group, `Local gizmo:` row | `beams gizmo size <points>` from the `Size:` field, sent once when the drag or the typed edit ends |
| tool sidedock `Beams` frame, `Style` group, `Mid handle:` row | `beams middle size <points>` from the `Size:` field, sent once when the drag or the typed edit ends - the size of the mid handle the middle snapping draws |
| tool sidedock `Beams` frame, `Style` group, `Snap handle:` row | `beams snap size <points>` from the `Size:` field, sent once when the drag or the typed edit ends - the size of the hourglass the beam snapping draws |
| tool sidedock `Beams` frame, `Style` group, `Hover` row | `beams hover width <points>` from the `Over width:` field and `beams hover color <color>` from the swatch |
| tool sidedock `Beams` frame, `Style` group, `Selected` row | `beams selection width <points>` from the `Over width:` field and `beams selection color <color>` from the swatch |
| tool sidedock `Beams` frame, `Style` group, `Ghost` row | `beams ghost color <color>` from the swatch - the ghost member's own translucent colour - sent once the color dialog closes |
| tool sidedock frame header (`sections` tab) | opens or closes that frame - the same panel view state, not a command; a frame of this pane cannot be collapsed while the 3D view is the one in front |
| tool sidedock `Sections` tab, `New Custom` button | `section custom` - the name dialog, the very line the `Custom` item of the method menu queues |
| tool sidedock `Sections` tab, three icons beside `New Custom` (a gap between every control) | the **load from library** icon (an up arrow out of a tray) queues `section user` - it opens the user section library dialog at any time; the **save** icon (a floppy disk) queues `section save` and the **save to library** icon (a down arrow into a tray) queues `section user save` - icon-only, each its name on hover, and the two saves inert while the 3D view is the one in front or the draft cannot be saved (an open chain, a loose point) |
| section editor tab, close cross | the **cross** at the right edge of the editor tab queues `section discard` (and a middle click on the tab does the same); it is shown while a draft is open, and `section discard` opens the **Unsaved section** dialog instead of closing while that draft holds work the project does not have |
| section editor tab, right click | `Rename` opens the title field in the tab (its commit queues `section name "<name>"`); below a separator, `Save section` queues `section save` and `Save to library` queues `section user save`, both inert while the draft cannot be saved |
| User library dialog: row `Add` / `Delete`, `Save draft` | `section user add "<name>"`, `section user delete "<name>"`, `section user save` - the dialog the `User library` item of the method menu opens (`section user`) |
| tool sidedock frame header (`materials` tab) | opens or closes that frame - the same panel view state, not a command |
| tool sidedock `Materials` tab, `Material Loading` frame, five icons | icon-only, each its name on hover: load from the default library (`material library default`), load from the user library (`material library user`), create a custom material (`material custom`), save for the project (`material save`) and save in the user library (`material user save`) - the two saves inert while the tab edits no material |
| tool sidedock `Materials` tab, `Material Characteristics` frame | `material name "<name>"`, `material standard "<text>"` and `material set <field> <value>` - one line per field when its drag or typed edit ends; the frame is empty while the tab edits no material |
| Material library dialog: the table, `Close` | a **click on a row** queues `material add default\|user "<name>"` (the entry is added to the project, becomes the material the `Materials` tab shows - its `Material Characteristics` frame opens - and the dialog closes); the `×` of the user library queues `material user delete "<name>"`; a **header click** sorts its column (ascending, then descending) and the **filter field under each header** narrows the rows as text is typed; `Esc`, a backdrop click and any row act close the dialog |
| Unsaved material dialog, `Save` / `Discard` / `Cancel` | `material unsaved save`, `material unsaved discard`, `material unsaved cancel` - the answers to the prompt that holds a tab switch or another material back (`Esc` and a backdrop click are Cancel) |
| tool sidedock `Sections` tab, `Geometry` frame, eight icons | the first icon is the **select** cursor: `section tool select`, lit while no creation tool is in hand; then one icon per creation tool, in point, line, rectangle, circle, arc, fillet order - `section tool <point\|line\|rectangle\|circle\|arc\|fillet> toggle` - icon only, the tool's name on hover; the icon of the tool in the editor's hand reads as lit, and a second click puts it down; the **construction** icon (a dotted segment) closes the row - it is an **action on the pick**, not a tool in hand: `section construction toggle` marks the picked lines (straight or arc) and circles as construction objects, or turns them back, and reads lit while every picked line and circle is a construction object; the **rectangle** icon (a rectangle with its two opposite corners marked) toggles like the point and the line; the **circle** icon opens a menu of its three methods instead, queueing `section tool circle center`, `section tool circle diameter` and `section tool circle 3points`; the **arc** icon (an open quarter circle with its two ends marked) opens a menu of its three methods, queueing `section tool arc 3points`, `section tool arc start-center-end` and `section tool arc start-center-angle`; and the **fillet** icon (an `L` corner with a rounded turn) opens a menu of the two corners it makes, queueing `section tool fillet fillet` and `section tool fillet chamfer`; a method menu **owns the pointer and the keyboard while it is up**: `Esc` closes it, and a click back on the canvas is read as a click on the menu's **first** method - it queues that method (`section tool circle center`, `section tool arc 3points`, `section tool fillet fillet`), closes the menu and places nothing on the canvas, so the next click places the first point; a click on another control only closes the menu; the row is **inert while the 3D view is the one in front** |
| tool sidedock `Sections` tab, `Geometry` frame, second row, eight icons | the **modifiers** of the section editor - the icons that act on the picked geometry instead of drawing - in order `Move` (`section move`), `Rotate` (`section rotate`), `Delete` (`section erase`), `Center on CoG` (`section center cog`), `Symmetry` (`section symmetry`), `Scale` (`section scale`), `Copy` (`section copy`) and `Offset` (`section offset`): icon-only, each its name on hover, and each icon lit while the gesture it arms is in hand. `Move`, `Rotate`, `Delete`, `Symmetry`, `Scale`, `Copy` and `Offset` are enabled **as soon as the draft holds one object** - a point, a line or a circle - and inert on an empty draft: with something picked they start their gesture at once (or remove it at once, for `Delete`) and with nothing picked they ask for the items first (`Select items`, confirmed with `Enter`); `Center on CoG` slides the whole draft so the centroid of its closed contour lands on the origin of the plane, nothing turning, and is inert while no closed contour encloses an area. The whole row is inert while the 3D view is the one in front |
| UI Settings ▸ `Section view` tab, `Point` section | `sections point size <mm>` from the `Size:` field (millimetres, a world size) and `sections point color <color>` from the swatch - sent on `OK`, with the whole tab |
| UI Settings ▸ `Section view` tab, `Line` section | `sections line width <points>` from the `Width:` field and `sections line color <color>` from the swatch - sent on `OK` |
| UI Settings ▸ `Section view` tab, `Construction` section | `sections construction width <points>` from the `Width:` field, `sections construction color <color>` from the swatch and `sections construction style <solid\|dashed\|dotted>` from the `Type:` combo - sent on `OK` |
| UI Settings ▸ `Section view` tab, `Ring` section | `sections ring diameter <points>` from the `Over diameter:` field - how far the ring of an open point is drawn beyond its marker - and `sections ring color <color>` from the swatch - sent on `OK` |
| UI Settings ▸ `Section view` tab, `Fill` section | `sections fill color <color>` from the swatch - the highlight of the material a closed contour encloses, whose alpha factor is the transparency of the fill - sent on `OK` |
| UI Settings ▸ `Section view` tab, `Mesh` section | `sections mesh color <color>` from the swatch - the colour the tessellation's edges and the user's mesh nodes are painted with - sent on `OK` |
| UI Settings ▸ `Section view` tab, `Handle` section | `sections handle size <mm>` from the `Size:` field (millimetres, a world size) and `sections handle color <color>` from the swatch - the handles of an arc edge - sent on `OK` |
| tool sidedock `Sections` tab, `Tessellation` frame, `Size:` field | `section mesh size <mm>` from the target edge length field (millimetres), sent once when the drag or the typed edit ends; the tessellation of the closed contour is rebuilt with it |
| tool sidedock `Sections` tab, `Tessellation` frame, mesh eye icon | `section mesh show toggle` (an icon-only button heading the frame body, just under its title, its name the hover text, lit while the mesh is painted) - the tessellation follows the draft, so no button builds or drops it; inert while the draft has no mesh and while the 3D view is the one in front |
| tool sidedock `Sections` tab, `Tessellation` frame, local-density icon | `section mesh density toggle` (the second icon-only button of the frame, its name the hover text, lit while the gesture is in hand): the canvas then shows `Select items` - pick points, lines (straight or arc edges) and circles and confirm with `Enter` - and a `Factor` field beside the crosshair asks the increase (the default `2` until something is typed); `Enter`, `,`/`Tab` or a click takes the factor and opens the `Distance` field - how far the density reaches, in multiples of the mesh `Size` (the default `6` until something is typed) - and the same strokes there queue `section mesh density <factor> <distance>`, `Esc` queues `section mesh density off`; inert while the draft has no mesh and while the 3D view is the one in front |
| tool sidedock `Sections` tab, `Tessellation` frame, read-out | the read-only numbers of the mesh (`Nodes`, `Triangles`, `Min angle`), rounded to one decimal - a read-out of the draft, not commands |
| custom-section canvas, mesh tool `refine`, click | `section mesh refine node <y> <z>` - the mesh node nearest the pointer (the crosshair snaps to it within the pick radius and rings it) gets a density site of half the local target edge length and stays in the mesh |
| custom-section canvas, mesh tool `node` (add node), click | `section mesh add node <y> <z>` - a new node (a forced vertex with its own density site) inside the material; a point outside the section is refused with a `! ` line |
| tool sidedock `Sections` tab, `Section Properties` frame | the read-only numbers of the closed contour of the draft (`Perimeter`, `Area`, `CoG y`/`CoG z`, `Iy`/`Iyz`/`Iz`, `Iu`/`Iv`, `rGu`/`rGv`, `α`, `Wel.u`/`Wel.v`), rounded to two decimals with a `,` thousand separator, in `mm` or `cm` by the size of the section, and a warning while an unclosed contour is being edited - a read-out of the draft, not commands |
| tool sidedock `Sections` tab, `Section Properties` frame, axes icon | `section axes toggle` (the icon-only button at the top of the frame, just under its title, its name the hover text, lit while the gizmo is shown); inert while no closed contour encloses an area and while the 3D view is the one in front |
| custom-section canvas, line tool, click or `Enter` per point | `section line <y1> <z1> <y2> <z2>`: the first point is the plain `Y`/`Z` block; once it stands, the far end's fields follow the session's **input mode** (see [`input`](#input)): `!` polar `Dist`/`θ` from the first point (`θ` in degrees from `+Y` towards `+Z`), `@` relative `ΔY`/`ΔZ`, `#` absolute `Y`/`Z`, while `auto` follows the aim geometry (`Y`/`Z` free, the one ortho axis field under `snap ortho`, or `From start` on a captured curve). A locked field pins its value and `,`/`Tab` hands over (the last one places); the edge is chained (the next starts where the last ended) and resolves the draft's intersections |
| custom-section canvas, point tool, click or `Enter` | `section point <y> <z>` - one command per point, its `Y`/`Z` fields locked or read from the snap targets (`snap node`, `snap middle`, `snap beam`, `snap grid`) |
| custom-section canvas, circle tool, click or `Enter` per step | `section circle center <y> <z> <radius>` (the centre, then the radius clicked on the view or typed in the `Radius` field), `section circle diameter <y1> <z1> <y2> <z2>` (two opposite points) or `section circle 3points <y1> <z1> <y2> <z2> <y3> <z3>` (three points) - one command per circle when its last step is validated. Each point after the first (the second end of a diameter, the second and third points of a three-point circle) follows the session's **input mode** from the point just placed (see [`input`](#input)); the centre+radius `Radius` step keeps its own field. `snap ortho` confines each point after the first - the radius point, the second end of a diameter, the second and third points of a three-point circle - to an axis through the point it is measured from |
| custom-section canvas, rectangle tool, click or `Enter` per corner | `section rectangle <y1> <z1> <y2> <z2>`: the two **opposite corners** of the rectangle, picked like any other point (the `Y`/`Z` block, `snap node`, `snap middle`, `snap beam`, `snap grid`) - the second corner follows the session's **input mode** from the first (see [`input`](#input)) - one `section rectangle …` line per rectangle, with a ghost rectangle following the crosshair (`snap ortho` is not applied to the second corner: a rectangle needs both its dimensions free, and an axis through the first corner would collapse it) |
| custom-section canvas, arc tool, click or `Enter` per step | `section arc 3points <y1> <z1> <y2> <z2> <y3> <z3>` (the start, a point on the arc, the end - all three picked with the `Y`/`Z` block and the snaps), `section arc start center end <y1> <z1> <y2> <z2> <y3> <z3>` (the start, the centre, an end pick projected onto the circle along its ray - the arc sweeps counter-clockwise from the start to it) or `section arc start center angle <y1> <z1> <y2> <z2> <angle>` (the start, the centre, then the one `Angle` field: live as the counter-clockwise sweep from the start ray to the crosshair ray in degrees, or typed - positive counter-clockwise, negative clockwise) - one `section arc …` line per arc when its last step is validated, and a ghost arc (with the points picked so far) follows the crosshair. Each point after the first follows the session's **input mode** from the point just placed (see [`input`](#input)): the second and third points of a three-point arc, the centre from the start, the end from the centre; the start-centre-angle `Angle` step keeps its own field. `snap ortho` confines each point after the first - the three-point arc's points, the centre from the start, the end from the centre - to an axis through the point it is measured from |
| custom-section canvas, fillet / chamfer tool, click per step | `section fillet <line1> <line2> <radius>` (the block asks `Select 1st line`, `Select 2nd line`, then `Radius`) or `section chamfer <line1> <line2> <distance>` (the same two picks, then `Distance`) - one command per corner, the size typed or clicked, `,`/`Tab`/`Enter` validating it; the size step reads the distance from the corner to the crosshair, which reads the object snaps under the pointer (`snap node`, `snap middle`, `snap beam` - the crosshair turns onto the point, with its ring, as on a creation tool) and, with nothing under it, `snap ortho`'s axis through the corner (the two line picks stay on the pointer); two selected lines that meet at a point arm the tool at its size step |
| custom-section canvas, selection mode, click / box / lasso | `section select point <id>` (one object), `section select point <id>… line <id>… circle <id>…` (a box or the lasso) or `section select clear` (an empty box); `Shift` adds `add`, and `Shift` + a click toggles. A **circle** is picked on its circumference (`section select circle <id>`; its centre stays a point, picked like any other) and boxed or lassoed on the curve the user sees. An edge is covered on the **curve the user sees**: an arc edge (a fillet, a circle segment of a cut circle) is boxed or lassoed on its arc, never on its chord |
| custom-section canvas, selection mode, click on a picked point, line or circle (then move the mouse, then click again) | `section move by <dy> <dz>`: the click grabs the object - a picked circle by its centre - the pointer carries the ghost with the button up, and the next click (or `Enter`) lands it - the 3D view's move gesture; the block reads `Dist`/`θ` on the free plane, `ΔY`/`ΔZ` on a capture and - under `snap ortho` - one `Dist` along the axis through the grabbed point; the move reads the same object snaps its origin pick and a creation tool's crosshair do (`snap node`, `snap middle`, `snap beam`), the crosshair standing where the grabbed point lands and the captured point ringed; the draft is snapped **at the positions it holds** - the geometry the gesture carries is a snap target like any other, so the ghost lands on the old object and the move is what draws it at the offset (a capture on the grabbed point itself is dropped: it would only hold the move where it started); a **pointer away from the canvas pauses the move** - the crosshair keeps its point, and keys or clicks that go to another pane take nothing (`Esc` still cancels); `snap ortho` confines the move to the axis through the grabbed point and `!`/`@`/`#` keep its one distance field, while an **object snap under the pointer wins over the lock** and lands the move on the captured point, `snap grid` putting an uncaptured distance on the 10 mm lattice; an **arc edge** whose one end moved is refitted through its old midpoint and stays an arc (`section move by`) |
| custom-section canvas, a modifier clicked (or typed) while nothing is picked: select items step | the canvas keeps its pick mode with the crosshair and the prompt `Select items`: a click selects the object under it (a click on a picked one takes it out of the pick again), `Shift` adds or toggles, a click on the empty canvas arms the box and a drag the lasso - the selection mode without the move grab - until `Enter` confirms the pick: the modifier then goes on with its own gesture (`Select Origin`, `Select Center`, `Select Base`, `Select 1st axis point`) or, for `Delete`, removes the pick (`delete`). `Enter` with nothing picked does nothing, and `Esc` queues the modifier's own `section <modifier> off` |
| custom-section canvas, construction toggle clicked (or `section construction on\|off\|toggle` typed) while no line or circle is picked: select items step | the canvas keeps its pick mode with the crosshair and the prompt `Select items` - the selection mode without the move grab, the construction icon lit and the status bar reading `Construction` - and `Enter` confirms the pick: the lines and circles it holds then become construction objects (or contour objects; `toggle` flips the pick as a group), the very `section construction on\|off\|toggle` line the action carries queued again with the pick in place. A pick of points alone confirms nothing (points have no construction state), `Enter` with nothing picked does nothing, and `Esc` queues `section construction cancel` |
| custom-section canvas, `Move` icon, or `section move` typed: origin pick, then the move block | the crosshair shows `Select Origin` with the live `Y`/`Z` fields of the point it stands on; `snap node`, `snap middle`, `snap beam` and `snap grid` capture a point, a typed field owns its coordinate, and `Enter` or a click takes the origin - the move block then reads `Dist`/`θ`, `ΔY`/`ΔZ` or the ortho axis exactly as a click on a picked object does, with the ghost of the pick carried along, and the next click lands it as `section move by <dy> <dz>` |
| custom-section canvas, `Copy` icon, or `section copy` typed: origin pick, then the move block | the very gesture of `Move` - the same `Select Origin` pick, the same `Dist`/`θ`, `ΔY`/`ΔZ` or ortho field - with a **ghost of the copy** instead of the moved geometry, landing as `section copy by <dy> <dz>`: the picked geometry is copied at the offset and the originals stay where they are |
| custom-section canvas, `Rotate` icon, or `section rotate` typed: centre, then the `Angle` field | the crosshair asks `Select Center` with the live `Y`/`Z` fields and every snap; taken, the `Angle` field follows the pointer about the centre - the signed angle in degrees from the ray *centre to the first picked point* to the ray through the crosshair, wrapped to (−180°, 180°], positive counter-clockwise - and a ghost turns the geometry with it (with the reference ray dashed from the centre); the crosshair reads the object snaps too (`snap node`, `snap middle`, `snap beam`), turning onto the point with its ring as on a creation tool, and with nothing under it `snap ortho` keeps it on an axis through the centre, so the rotation lands on right angles; a typed number owns the field and `Enter` or a click lands it as `section rotate <cy> <cz> <angle>` |
| custom-section canvas, `Symmetry` icon, or `section symmetry` typed: two axis points | the crosshair asks `Select 1st axis point`, then `Select 2nd axis point`, each with the `Y`/`Z` fields and every snap; `snap ortho` confines the second point to an axis through the first, so the mirror axis is the horizontal or the vertical one; while the second point is picked a **dashed ghost axis** runs from the first point to the crosshair and the ghost of the **mirrored copy** is drawn across it; `Enter` or a click lands it as `section symmetry <y1> <z1> <y2> <z2>` (two points on one spot name no axis and keep the step open) |
| custom-section canvas, `Scale` icon, or `section scale` typed: base point, then the `Factor` field | the crosshair asks `Select Base` with the live `Y`/`Z` fields and every snap; taken, the `Factor` field follows the pointer - the distance from the base relative to the furthest picked point, so the selection reads 1.0 where it stood - and a ghost scales the geometry with it; the crosshair reads the object snaps too (`snap node`, `snap middle`, `snap beam`), turning onto the point with its ring as on a creation tool, and with nothing under it `snap ortho` keeps it on an axis through the base; a typed number owns the field and `Enter` or a click lands it as `section scale <by> <bz> <factor>` |
| custom-section canvas, `Offset` icon, or `section offset` typed: the `Dist` field | with nothing picked first `Select items` (`Enter` confirms the pick); then the `Dist` field follows the pointer - the signed perpendicular distance from the **nearest** picked line, arc edge or circle, negative on the inner side and positive on the outer one, so moving to the other side of the geometry flips inner and outer at once - and a ghost of the offset copy follows it; the crosshair reads the object snaps (`snap node`, `snap middle`, `snap beam`), turning onto the point with its ring as on a creation tool; a typed number owns the field and `Enter` or a click lands it as `section offset <distance>` |
| custom-section canvas, `Delete` icon, or `section erase` typed | with something picked the icon removes the pick at once, the very effect `delete` is; with nothing picked it asks for the items first - `Select items`, the pick built by click / `Shift`-click / box / lasso - and `Enter` confirms the pick, which removes it then (the canvas queues `delete`); `Esc` queues `section erase off` |
| custom-section canvas, selection mode, press on an **arc handle** (the diamond at the middle of an arc edge, the cross at the centre of its circle) | `section arc line <id> middle <y> <z>` or `section arc line <id> center <y> <z>`: the press grabs the handle - no selection first, its hover ring is all the feedback it needs - the pointer carries the ghost of the edge (the three-point arc, or the translated circle) with the button up, and the next click (or `Enter`) lands it; the block reads the move's own fields (`Dist`/`θ`, `ΔY`/`ΔZ`, and under `snap ortho` the one `Dist` along the axis through the handle - an object snap under the pointer still wins over the lock) and `#` shows the handle's landing point as `Y`/`Z`, the very coordinates the command names; `Esc` cancels it. The handles and draft points are captured by `snap node` / `snap middle` like a creation tool's, on every creation tool and during a move - at the old positions, the geometry the move carries included |
| custom-section canvas, right click | opens the context menu: with something picked, `Move` queues `section move` (the graphical move's origin pick) and `Delete` queues `delete`; with nothing picked, `Close contour` queues `section close`; over a circle, a circle's centre or an arc edge (a fillet or a circle segment) it also offers `Radius`, queueing the arming form of the radius edit (`section radius circle <id>` or `section radius line <id>`) for the curve the click landed on; every shape of the menu - picked or not, in the selection mode or with any tool in hand - also offers, below a separator, `Save section`, queueing `section save`, and `Save to library`, queueing `section user save` (both inert while the draft cannot be saved: an open chain, a loose point or a junction), and ends, below another separator, with `Center on CoG`, queueing `section center cog` (inert while no closed contour encloses an area), and `Zoom All`, queueing `section zoom all` (inert on an empty draft) |
| custom-section canvas, double click of the middle mouse button | `section zoom all` - the same line the right-click menu's `Zoom All` item queues, so a gesture and a typed line are one action; inert on an empty draft, on the orientation gizmo and on the click that dismisses the right-click menu |
| custom-section canvas, after context menu `Radius`: radius edit | the crosshair shows the `Radius` field, live as the distance from the circle's centre (a fillet's corner, the centre of the circle a circle segment runs on) to the pointer, and a ghost of the curve at that radius; the crosshair reads the object snaps (`snap node`, `snap middle`, `snap beam`), turning onto the point with its ring as on a creation tool, and with nothing under it `snap ortho` keeps it on an axis through that centre; a typed number owns the field (`,`/`Tab` or `Enter` validates, a click sets the radius at the crosshair) and the edit ends as the `section radius circle\|line <id> <radius>` line; `Esc` queues `section radius off`, and the status bar reads `Editing Radius` |
| custom-section canvas, after context menu `Move`: origin pick | the crosshair shows `Select Origin` with the live `Y`/`Z` fields of the point it stands on; `snap node`, `snap middle`, `snap beam` and `snap grid` capture a point, a typed field owns its coordinate (`Y` first, `,` or `Tab` locks it and hands over to `Z`, `,` on `Z` takes the origin like `Enter`), and `Enter` or a click takes the point - the move block then reads `Dist`/`θ`, `ΔY`/`ΔZ` or the ortho axis exactly as the click grab does |
| 3D view, after context menu `Move`: origin pick | the crosshair shows `Select Origin` with the live `X`, `Y`, `Z` fields of the point it stands on; `snap node`, `snap middle`, `snap beam` and `snap grid` capture a point, a typed field owns its coordinate (`X` first, `,` or `Tab` locks it and hands over, `,` on `Z` takes the origin like `Enter`), and `Enter` or a click takes it - the block then shows `Move` and the move runs as a grabbed node |
| custom-section canvas, moving, `!` / `@` / `#` | queues `input polar` / `input relative` / `input absolute` - the session's **input mode** (see [`input`](#input)), so it is the default of this and every following move in both views, whatever tool is armed, whatever snapping mode aims the pointer: `!` polar (`Dist` + `θ` relative to the move origin), `@` relative (`ΔY` + `ΔZ` from the origin), `#` absolute (`Y` + `Z`: the new absolute coordinates of the origin point). The pointer still aims the move and the ghost follows the fields; `input auto` (its icon) returns to the aim geometry. Under `snap ortho` the keys still set the session's mode but change nothing in hand: the ortho move keeps its one distance field along the axis |
| custom-section canvas, creating with a tool armed, `!` / `@` / `#` | queues `input polar` / `input relative` / `input absolute` for the **creation tools' next points** (see [`input`](#input)): once a point stands as the next point's origin, the next point of the line, rectangle, circle or arc reads the layout the mode names, and the choice stays for every following point and tool |
| 3D view, moving, `!` / `@` / `#` | queues `input polar` / `input relative` / `input absolute` - the session's **input mode** (see [`input`](#input)), so it is the default of this and every following move in both views, whatever tool is armed, whatever snapping mode aims the pointer: `!` polar (`Dist` + `θ` relative to the move origin, in the horizontal plane), `@` relative (`ΔX`, `ΔY`, `ΔZ` from the origin), `#` absolute (`X`, `Y`, `Z`: the new absolute coordinates of the origin point, in the project length unit). The pointer still aims the move and the ghost follows the fields; `input auto` (its icon) returns to the aim geometry |
| `Delete` in the custom-section canvas | `delete` (the `delete-selection` shortcut) - removes the picked points, lines and circles of the draft; a picked point takes the lines through it and the circles centred on it, and a picked circle goes without its centre point (like a picked line without its ends) |
| `Esc` in the custom-section canvas | the tool in hand's own `section tool <name> off`, after a live move or a box is dropped - the console records the escape and the canvas lands in its selection mode; a modifier in its *select items* step queues its own `section move\|rotate\|scale\|symmetry\|copy\|offset\|erase off` line, and the construction toggle in its own select items step queues `section construction cancel`, as does a rotate, a scale or a symmetry gesture that reads a field, while a move or a copy in flight (its origin pick, its block) is dropped without a command, like the 3D move. With **nothing in hand** the next `Esc` clears the pick - `section select clear`, the twin of the 3D view's `select clear` - so a tool in hand takes the first press and the selection the second |
| node table, id cell | `select node <id>`, or `select node <id> toggle` with `Shift` held - the same lines the 3D view queues, so the row and the node marker are chosen together |
| node table, coordinate fields | `model node move <id> <x> <y> <z>`, sent once when the drag or the typed edit ends - one command per gesture; when the edited row is part of a **multi-node selection**, one line per selected node, each keeping its own other two coordinates |
| node table, picking cells | a click picks a coordinate cell, `Ctrl`/`Shift` adds or drops one, and a click on a picked cell keeps the set; a picked cell lights the rounded plate of its field (`colors set highlighted`, with a derived ring and lettering) instead of painting over the cell; a value entered in a picked cell sends one `model node move <id> <x> <y> <z>` per picked node it moved (a fill) - a click anywhere in a cell starts its edit, and only a value that really changed is a command |
| node table, column separators | dragged to resize a coordinate column (gesture, remembered for the session); a sheet wider than the panel pans in the well |
| node table, `×` | `model node delete <id>` - which also deletes the beams attached to that node |
| node table, `+` row and `Add` | `model node add <x> <y> <z>`, with the coordinates typed in the row |
| beam table, id cell | `select beam <id>`, or `select beam <id> toggle` with `Shift` held - the same lines the 3D view queues |
| beam table, orientation field | `model beam orientation <id> <angle>`, sent once when the drag or the typed edit ends - one command per gesture; when the edited row is part of a **multi-beam selection**, one line per selected beam the angle really turns, so all of them take the typed angle at once |
| beam table, group cell | a combo box listing the groups of the model (each with its colour): picking one queues `model beam group <id> <group>` - one command per pick, and when the edited row is part of a **multi-beam selection** one line per selected beam the pick really moves |
| beam table, line eye | `model beam line <id> toggle` - shows or hides the thin cylinder standing for the member: the eye is **lit** while the line is drawn and dim while it is hidden, its name `line` is the hover text, and when the edited row is part of a **multi-beam selection** the click fills the selection with one `model beam line <id> on\|off` per member it really flips |
| beam table, profile eye | `model beam profile <id> toggle` - shows or hides the **profile**: the section of the member's group, extruded along the member; lit while it is drawn, dim while hidden, dimmed further and inert while the group names no section (nothing to show); the same fill over a multi-beam selection |
| beam table, `×` | `model beam delete <id>` (its nodes stay) |
| beam table, `+` row and `Add` | `model beam add <start> <end>`, with the two node ids typed in the row - the new member joins the **current group**, named in the row's group cell |
| group table, id cell | `model group current <id>` - the group becomes the one every member created from now on joins; its whole row is the **chosen line** of the sheet, and the status bar names it too. This is the second door to the pick the status bar opens |
| group table, name cell | the name is read-out and editable: a typed name reaches the model when the field loses the focus, as `model group rename <id> "<name>"`; a name another group holds gets a number appended |
| group table, colour swatch | `model group color <id> <color>` (alpha included, so a group can paint its members translucent), sent once the color dialog closes - it repaints **every member of that group** at once |
| group table, members cell | a read-out, not a control: how many beams belong to the group |
| group table, `×` | `model group delete <id>` - refused while the group holds members or is the last one |
| group table, `+` row and `Add` | `model group add "<name>" <color>`, with the name typed and the colour picked in the row; a name that is already taken gets a number appended by the command (`Walls`, `Walls 2`, …), so the log prints the name actually used |
| group table, material combo | `model group material <id> <material\|none>` - the combo lists `- None -` and the materials of the project |
| group table, right click on a row | opens the group menu; `Select all objects` queues `select group <id>`, which selects every member of the group (see [`select`](#select)) |
| section table, right click on a row | opens the section menu; its first item, `Edit Section`, queues `section edit <id>` - the section's outline, mesh and construction objects become the draft and the custom-section editor tab comes to the front (or switches to it when it is already open) |
| material table, click on a row | queues `material edit <id>` - the material opens in the `Materials` tab of the tool sidedock, which comes to the front; the row under the pointer is highlighted |
| material table, `×` | `material delete <id>` - refused while a group uses the material or the tab is editing it |
| section table, double click on a row | the same action as `Edit Section` of the row menu: queues `section edit <id>` |
| properties pane, tile separator | resizes the pane (gesture) and writes `PropertiesLayout.width`, the field `properties width` writes; a drag that reaches the window edge queues `properties hide` instead of leaving a sliver; the separator is drawn in the **drag edge color** while it is dragged (hovering it only shows the resize cursor) |
| 3D view, creation tool armed, pointer over the view | the pointer becomes the creation crosshair, with the tool's name (`Node`, `Beam`) and the three coordinate fields `X`, `Y`, `Z` beside it - the point the crosshair stands on, in the project unit (see [`cursor`](#cursor)); `X` takes the keystrokes as soon as the tool is armed |
| 3D view, creation tool armed, pointer moved off the view (a panel, another window, outside the window) | the crosshair, the tool's name and the preview line **stay where they were** - frozen on the last point - and that frame's keystrokes are dropped; the entry is paused, not cancelled, so the fields, the locks and, for the beam tool, the member's first end and its ortho axis are kept, and coming back to the view resumes the member being drawn instead of starting it over; `Esc` (or arming the other tool) is what throws it away |
| 3D view, creation tool armed, digits / `.` / `-` typed (top row or numpad) | fills the field taking the keystrokes - nothing is logged, the point is not created yet; `Backspace` erases the last character |
| 3D view, creation tool armed, `,` (or the numpad `,`, or `Tab`) | locks that field at the value it shows and hands the keystrokes to the next one: `1.5 , -2 , 0` fills the whole point from the keyboard; on `Z` it **places** the point, exactly like `Enter`, so a typed `1.5 , -2 , 0 ,` needs no separate validation key; the lock also constrains the aim, so the crosshair keeps following the pointer inside the plane (one lock) or the line (two) it leaves free. `Tab` is the comma's twin at any time - it is the same stroke, kept away from egui's own focus navigation while a block of fields is in hand |
| 3D view, creation tool armed, pointer moved while an axis is locked | the crosshair and the node tool's ghost slide on the locked plane (`X` alone) or up and down the locked line (`X` and `Y`), and the free fields read the moving point; with every axis locked the pointer changes nothing |
| 3D view, beam tool armed with `snap ortho on`, first end placed, pointer moved | the member is drawn on the `X`, `Y` or `Z` axis through its first end - the one the pointer runs along on screen, so toward the top of the first end is `+Z` and toward the bottom `-Z` - and the block replaces `X`/`Y`/`Z` with one field labelled `+X`, `-X`, `+Y`, `-Y`, `+Z` or `-Z`; its number is the distance from the first end, in the project unit. An **object snap under the pointer wins over the axis**: the near end or middle takes the far end and the block shows its three coordinates instead (the lock is not disarmed - leaving the object brings the one field back) |
| 3D view, beam tool armed with `snap ortho on`, first end placed, value typed then `Enter` (or a left click) | places the second node that distance from the first one, on the axis and in the direction the field names: one `model beam add <x1> <y1> <z1> <x2> <y2> <z2>` - or, while an object snap holds the pointer, the captured node/middle itself |
| 3D view, creation tool armed with `snap beam on`, pointer over a member | the crosshair is locked **along** that member, the overlay marks the point with the snap handle (an hourglass), and the block replaces `X`/`Y`/`Z` with one field named `From start`: the distance from the member's start to the crosshair, in the project unit, live as the pointer slides |
| 3D view, creation tool armed with `snap beam on`, distance validated with `Enter` (or a left click) | creates the node on the member and cuts it there: one `model beam split <id> <distance>` (the beam tool's far end instead queues the `model beam add` it was already drawing, and the model cuts the member it lands on); an out-of-range distance places nothing and the console prints the refusal, an end distance creates nothing and answers `beam <id> starts/ends on node <n>` |
| 3D view, creation tool armed, `Enter` (or numpad `Enter`) | places the point the three fields hold - `model node add <x> <y> <z>` for the node tool, and for the beam tool the first `Enter` takes the first end while the second queues one `model beam add <x1> <y1> <z1> <x2> <y2> <z2>` **and starts the next member where that one ended, so members chain**; the entry then restarts at `X` for the next point (or the next member), and `Esc` puts the beam tool down |
| 3D view, node tool armed, left click | places the point the three fields hold - with nothing typed, exactly the point under the pointer (on the grid while `snap grid` is on): `model node add <x> <y> <z>` |
| 3D view, beam tool armed, left click | places the end the crosshair stands on - the first one is taken and the crosshair asks for its pair, the second queues `model beam add <x1> <y1> <z1> <x2> <y2> <z2>` **and the next member starts at that end (members chain)**; an end that lands on a node is taken at that node's exact position, and an end with no node gets one |
| 3D view, no tool armed, pointer over a node or a beam | highlights it (a pointer transient of the viewport - no command, nothing in the log) |
| 3D view, no tool armed, left click on a node | `select node <id>` - the previous selection is dropped |
| 3D view, no tool armed, left click on a beam | `select beam <id>` - the previous selection is dropped; a node under the pointer wins over the beam it belongs to |
| 3D view, `Shift` + left click on a node or a beam | `select node <id> toggle` / `select beam <id> toggle` - adds it, or drops it when it is already selected |
| 3D view, no tool armed, left click on the empty view | arms the **selection window** where the click landed: nothing is logged, and a dashed rectangle follows the pointer from then on |
| 3D view, selection window armed, pointer **left** of the anchor | the **crossing** window, light green (`select window crossing color`): every node inside the box and every beam with any part inside it is highlighted live. The next left click validates - `select node … beam …`, `… add` with `Shift`, or `select clear` while the box is empty (see [`select`](#select)) |
| 3D view, selection window armed, pointer **right** of the anchor | the **enclosing** window, light blue (`select window window color`): only the nodes inside and the beams whose two ends are inside are highlighted live. The validating click queues the same `select …` line |
| 3D view, no tool armed, left **press on the empty view, then drag** | the press becomes a free-form **lasso** (light green - a crossing selection) once the pointer travels more than a few points: it follows the pointer, highlights what it covers live, and the release validates with the same `select …` line |
| `Esc`, while a selection window is armed or being drawn | drops the box and queues **nothing**: like a live move, the gesture never changed the selection |
| 3D view, no tool armed, left click **or press and drag** on a node **of the selection** | starts the graphical **move**: nothing is logged yet, the clicked node is the origin every field is measured from, and everything the selection moves travels with it. The press is what starts it, so a click (press and release) and a drag are the same gesture; a click on a node outside the selection still selects it, and `Shift` + click still toggles it |
| 3D view, no tool armed, left click **or press and drag** on a beam **of the selection** | starts the graphical **move** with the **middle of the member** as the origin: the member is carried like a node - the same `Dist`/`θ`, the same `ΔX`/`ΔY`/`ΔZ`, the same ortho labels, the same captures - and its two end nodes travel with the gesture, exactly as if they had been selected. A press on a **node** under the pointer wins over the beam it belongs to, and a beam outside the selection still selects on release |
| 3D view, moving, pointer over the view | the crosshair stands on the point the grabbed point would take, and the affected geometry - **every node the selection moves** (the selected ones and both ends of every selected beam), and every selected beam or member attached to a moved node - is drawn **only as a ghost** where it would land (the markers, members, selection rings, ids and local gizmos of the real geometry are set aside for the gesture, so the ghost *is* the geometry of the moment); the block reads its fields live. A member grabbed by its **middle** carries the **node snapping's ring** on that middle - the circle a hover paints, `nodes hover color` and `nodes hover diameter` - and the ring **rides on the ghost**, so it follows the pointer with the member it belongs to; only the member being dragged has one, and a node grab needs none (that node's own marker is the handle) |
| 3D view, moving, free plane (`snap ortho` off, nothing captured) | the block shows `Move` with `Dist` (from the grabbed point) and `θ` (from `+X`, in the project angle unit). The move keeps that point's own height, so this move never changes a `z`; `snap grid` puts the free coordinates on the grid. `Dist` takes the keystrokes first, `,` (or `Tab`) locks it and hands over to `θ` |
| 3D view, moving, `snap node` or `snap middle` captures | the block shows `ΔX`, `ΔY`, `ΔZ` - the vector from the grabbed point to the captured point - and the grabbed point lands exactly on it: on another node the two are **merged**, on a member's middle the member is **cut** there. A node or member that moves with the gesture is never captured. The overlay marks the captured point as a creation tool does: the hover ring around the node, the mid handle's triangle on the member |
| 3D view, moving, `snap ortho` on | the block shows one field named after the sign and the axis the pointer is on - `+ΔX`, `-ΔY`, `+ΔZ`, … - and reads the signed distance along that world axis through the grabbed point (negative on the other side). An **object snap under the pointer wins** and shows `ΔX`/`ΔY`/`ΔZ` instead; the axis is back the moment the pointer leaves the object |
| 3D view, moving, `Enter`, a left click, or `,` (or `Tab`) on the last field | queues one `model node move by <dx> <dy> <dz>` and ends the move: the ghost stands one more frame, until the queued line reaches the model, and the geometry comes back **at its new place in its normal appearance** (a displacement of zero queues nothing and the geometry comes back where it was) |
| 3D view, right click while something is selected | opens the context menu at the pointer |
| context menu, `Move` | `model node move` - arms the graphical move of the selection (its origin pick, then the move block) |
| context menu, `Delete` | `delete` (one `model … delete` per object, beams first, so `undo` steps object by object) |
| context menu, `Orientation…` | `model beam orientation` - opens the **Beam orientation** dialog (beams only, the third item) |
| Beam orientation dialog, `OK` | one `model beam orientation <id> <angle>` per selected beam the angle turns, in the project angle unit |
| `Esc`, while an editing tool is armed | `model node tool off` / `model beam tool off` - the shortcut queues the line, and it is inert while a dialog, a popup or the console prompt owns the keyboard. With the beam tool it also **cancels the member the chain is drawing** |
| `Esc`, while a move is in flight or its origin is being picked | drops the gesture and queues **nothing**: the gesture never changed the model, so there is no line to record, and the selection it was moving stays picked |
| `Esc`, while no tool is armed and something is selected | `select clear` (a selection window that is armed takes the `Esc` first, and drops without a line) |
| console | `select window [crossing [color <color>\|fill <color>] \| window [color <color>\|fill <color>]]` - the selection window's colours and fills have **no GUI control** yet; the typed lines are the interface (see [`select`](#select)) |
| tool sidedock pane, tile separator | resizes the pane (gesture) and writes `SidebarLayout.width`, the same field `sidebar width` writes; the separator is drawn in the **drag edge color** while it is dragged (hovering it only shows the resize cursor) |
| `View ▸ Perspective mode` (submenu) | one radio item per mode: `view projection perspective` / `view projection parallel` |
| `Settings ▸ Units…` | `units dialog` |
| `Settings ▸ UI Settings…` | `ui settings` |
| Units dialog `OK` | three lines, one per family: `units length …` + `units angle …` + `units force …` (the lines `units` prints) |
| `Help ▸ Command Reference` | `help` |
| `Help ▸ Keyboard Shortcuts…` | `shortcut dialog` |
| Keyboard Shortcuts dialog, a `Keys` cell and then a key press | the draft of that row takes the chord (`Esc` cancels the capture); `OK` queues one `shortcut set <action> <chord>` per changed row, or `shortcut reset <action>` when the row goes back to its default |
| Keyboard Shortcuts dialog, `Reset to defaults` | puts the draft back on the default chords - nothing is applied until `OK` queues the lines |
| `Ctrl+Z` (`undo`) | `undo` - the same line `Edit ▸ Undo` queues: it reverts **one** change - a model change (a graphical move included, since the block queues one `model node move by …`) or a section-draft edit (one `section line`, `section point`, `section move by`, `delete`, `section mesh …`, …) |
| `Ctrl+Y` (`redo`) | `redo` - the same line `Edit ▸ Redo` queues: it replays the change the last undo reverted - a model change or a section-draft edit |
| `F8` (the default of `toggle-ortho`) | `snap ortho toggle`, queued through the bus like the status bar's `Ortho` icon (see [`shortcut`](#shortcut)) |
| `F9` (`toggle-grid-snap`) | `snap grid toggle` - the status bar's `Grid` icon |
| `F3` (`toggle-node-snap`) | `snap node toggle` - the status bar's `Node` icon |
| `F4` (`toggle-middle-snap`) | `snap middle toggle` - the status bar's `Middle` icon |
| `F5` (`toggle-beam-snap`) | `snap beam toggle` - the status bar's `Beam` icon |
| `F6` (`toggle-tangent-snap`) | `snap tangent toggle` - the status bar's `Tangent` icon |
| `N` (`node-tool`) | `model node tool toggle` - the `Nodes` frame's node-tool icon |
| `B` (`beam-tool`) | `model beam tool toggle` - the `Beams` frame's beam-tool icon; arming it puts the node tool down and opens the `Beams` sheet |
| `Del` (`delete-selection`) | `delete` - the same line the context menu's `Delete` queues: every selected object, beams first, one change each |
| UI Settings dialog `OK` | `colors set background …` + `colors set frame …` + `colors set dialog …` + `colors set top …` + `colors set intermediate …` + `colors set highlighted …` + `colors set edge …` + `colors set console …` + `font menu size …` + `font console size …` + `language …` + `view navigation …` + `gizmo corner …` + `gizmo size …` + `menu background …` + `menu text …` + `menu font size …` + `cursor size …` + `cursor color …` + `cursor text size …` + `cursor text color …` + `cursor field color …` + `cursor locked color …` + `sections point size …` + `sections point color …` + `sections line width …` + `sections line color …` + `sections ring diameter …` + `sections ring color …` + `sections fill color …` + `sections mesh color …` + `sections handle size …` + `sections handle color …` + `sections construction width …` + `sections construction color …` + `sections construction style …` (the lines `colors`, `font`, `language`, `view navigation`, `gizmo`, `menu`, `cursor` and `sections` print) |
| UI Settings ▸ `Colors` tab | the pickers labelled `Background frame`, `Background dialog`, `Background top level`, `Background intermediate`, `Background highlighted` and `Drag edge color` open the color dialog (the wheel, the `RGB`/`HSV`/`Hex` modes; the `A` row is left out for these opaque colors) and send `colors set frame <#rrggbb>`, `colors set dialog <#rrggbb>`, `colors set top <#rrggbb>`, `colors set intermediate <#rrggbb>`, `colors set highlighted <#rrggbb>` and `colors set edge <#rrggbb>` on `OK`; the whole chrome previews the colour live while the dialog is open |
| UI Settings ▸ `Language` tab | `language <en\|fr>` on `OK`; previews the language live while the dialog is open |
| UI Settings ▸ `View control` tab | `view navigation <style>` on `OK`; previews the style live while the dialog is open, so the new mouse chords can be tried before accepting |
| UI Settings ▸ `Gizmo` tab | `gizmo corner <corner>` + `gizmo size <points>` on `OK`; previews the corner and size live while the dialog is open, so the gizmo moves while it is being set |
| UI Settings ▸ `Context menu` tab | `menu background <color>` (alpha included - the color dialog's alpha factor is the transparency of the menu) + `menu text <color>` + `menu font size <points>` on `OK`; previews the appearance and the text size live while the dialog is open |
| UI Settings ▸ `Grid` tab | `grid show`/`grid hide` + `grid scale <units>` + `grid subdivision <cells>` + `grid fade <units>` + the two `grid color …` lines on `OK`; previews the grid live while the dialog is open, and its `Reset to defaults` button puts every control of the tab back to the `grid reset` values (applied on `OK`) |
| UI Settings ▸ `Crosshair` tab | `cursor size <points>` + `cursor color <color>` + `cursor text size <points>` + `cursor text color <color>` + `cursor field color <color>` + `cursor locked color <color>` on `OK` (each color dialog carries its alpha factor, which is the plate transparency); previews the crosshair live while the dialog is open, so an armed creation tool already aims with the new span, colours, text and plate transparency |
| UI Settings ▸ `Section view` tab | the thirteen `sections …` lines on `OK` - the `Point`, `Line`, `Construction`, `Ring`, `Fill`, `Mesh` and `Handle` sections standing for the point marker, the drawn line, a construction object, the open-point ring, the closed-contour highlight, the tessellation and the arc handles; previews the section editor live while the dialog is open, so an open section draft already follows the new look |
| orientation gizmo, click a ball | `view axis <x\|-x\|y\|-y\|z\|-z>` |
| orientation gizmo, drag it | orbits the camera directly (gesture, like the console edge drag) and cancels a running `view axis` flight |
| orientation gizmo, right-click | opens the contextual menu; its first item sends `view projection parallel` (or `perspective`, whichever is not in use) |
| console prompt `Enter` | the typed line, verbatim |
| console pane, tile separator | writes `ConsoleLayout.size` directly (gesture), the same field `console size` writes; the separator is drawn in the **drag edge color** while it is dragged (hovering it only shows the resize cursor) |
| settings file dialogs, `Open`/`Save` | `settings load "<file>"` / `settings save as "<file>"` - the dialog only queues the command |
| window move / resize / maximize | written to `current.toml` directly (gesture), restored on the next start |

## Persistence

The settings live in one folder. `current.toml` is the **live** file the application owns and always
writes; `defaults.toml` is the read-only reference; every other `*.toml` there (or anywhere else the
save dialog is pointed at) is a **snapshot** taken with `settings save as`.

| File | Role |
|---|---|
| `user_settings/current.toml` | **Live settings**: created on the first start and rewritten whenever a setting changes. Every change goes here, always. |
| `user_settings/defaults.toml` | **Defaults of this build**, rewritten when it is out of date. It documents every key, can be loaded (`settings load defaults`) and is **never** written by a snapshot. |
| `user_settings/shortcuts.toml` | **Keyboard shortcuts**: which key each action runs. Created from the defaults on the first start and rewritten the moment a binding changes (see [`shortcut`](#shortcut)). |
| `user_settings/sections/*.toml` | **User section library**: the beam profiles the user saved with `section user save` (or `section user export <id>`), one `<slug>.toml` per section - name, recipe, outline, mesh and construction curves, the same record a project document writes under `[[sections]]` minus its `id` (`version = 1`, see [`sections.md`](sections.md)). The folder is created on the first save; `section user` lists, adds and deletes them. |
| `user_settings/materials.toml` | **User material library**: the materials the user saved with `material user save` (or `material user export <id>`), in the format of the shipped default library (`version = 1`, `[[materials]]` records in engineering units, see [`materials.md`](materials.md)). Created on the first save; `material user` lists and deletes them, and the file may be edited by hand in the same format. |
| `res/materials/default.toml` | **Default material library**: the structural steels shipped with the software (EN 10025 S235…S460, ASTM A572/A572M Gr 42…65). Read-only - the application never writes it. |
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
  visibility, dock, tab and width, the properties panel's visibility, sheet and width, the size and colour
  the node markers are drawn with (with the ghost marker's colour and alpha), the beams' thickness with both
  highlight widths and the ghost member's colour, the creation crosshair's span and colour with the size and
  colour of its text and the two plate colours - each plate carrying its own alpha factor - the selection
  window's two outlines and two fills, the orientation gizmo's corner and size, the contextual menus'
  background colour (alpha included), text colour and text size, the ground grid's fading distance and two
  grey levels (alpha included), the arrangement of the tiled workspace with its split shares (`[tiles]`),
  the window size and position and whether it is maximized. The camera pose, the projection and the console
  history are **not** stored.
- Every transparency is the alpha factor of a colour: the **color dialog** every swatch opens is a
  Blender-style picker - a hue/saturation wheel (red at the bottom, the hue growing clockwise) with a
  value slider beside it, a row of `RGB` / `HSV` / `Hex` mode tabs and the fields of the open mode
  (`R`/`G`/`B` in `0 … 255`, `H`/`S`/`V` in `0 … 1`, or the `#RRGGBB` / `#RRGGBBAA` text field) - plus,
  for the colours that carry one, an `A` field in percent. Settings files written before version 2 carry
  the old separate keys (`menu` `opacity`, `cursor` `opacity`, `section-editor` `fill_opacity`,
  `selection-window` `fill-opacity`, `nodes`/`beams` `ghost_opacity`); they are folded into the alpha of
  the colour beside them when the file is read.
- Also **not** stored: the grid's visibility, cell size and subdivision count. They describe the ground
  plane of the model, so they belong to the project rather than to the user - `file save` writes
  them in the project document (see [`grid`](#grid) and [`file`](#file)).
- Also **not** stored: the project's display units (length, angle, force). They describe the model, so
  they belong to the project rather than to the user - `file save` writes them in the project
  document (see [`units`](#units) and [`file`](#file)).
- Also **not** stored: the **nodes** of the model, the **groups** the members are painted with and the **current group** a new member joins. They are the project itself, so `file save` writes them
  in the project document; the two snapping modes with their capture radius and the armed tool
  stay session state (see [`file`](#file), [`model`](#model) and [`snap`](#snap)).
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
- `defaults.toml` is read-only for snapshots: `settings save as defaults` (or saving to it from the
  save dialog) is refused with `… holds the defaults of this build and is read-only - save under
  another name`. Loading it is the "back to the defaults" path: the values are applied and written
  into `current.toml`, which stays the live file.
- **Keyboard shortcuts have a file of their own**, because they are a mapping rather than a set of
  values: `shortcuts.toml` in the same folder is the one the application writes, and
  `res/shortcuts/default.toml` - shipped with the application, never written - holds the defaults of
  this build. An action missing from the user file keeps its default, an action or a chord this build
  does not know is skipped with one console line, and a file that cannot be read is kept next to
  itself as `.bak` while the defaults are used. Deleting `shortcuts.toml` therefore restores the
  defaults on the next start, exactly like deleting `current.toml`.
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

Reverts the last change made to the **model** or to the **custom-section draft**:

- a **model** change - a node, a member, a material, a section, a support or a load that was
  created, moved, edited or deleted - from a `model …` command as much as from a gesture in the 3D
  view;
- a **draft edit** of the custom-section editor - a line, point or circle placed, a corner rounded,
  a contour closed, a move, a deletion, `Center on CoG`, and the tessellation's size, generation,
  removal and local density edits - puts the draft back as it was before that edit.

- Only **changes** are recorded. The view is **never** on the history: a camera move (`view axis`,
  `view reset`), a projection switch, a grid display toggle, a console or tool sidedock resize, a
  colour, font, language or dialog setting, and in the section editor the **selection**
  (`section select …`), the tool in hand (`section tool …`), `section axes` and
  `section mesh show` - so `undo` cannot touch the view.
- One change is one entry: dragging a coordinate in the node table or clicking with the node tool
  commits once per gesture, and a draft edit is one command, so the console never fills with
  intermediate states.
- A new change drops the redo side of the history.
- Opening another draft (`section custom`, `section edit`) forgets the draft edits of the one it
  discarded - they describe geometry the editor no longer holds - while the model changes around
  them stay undoable. `file open` and `file new` clear the whole history, draft edits included.
- A draft edit does not make the project document unsaved work (the draft is not in the file until
  `section save`); undoing a model change does.
- While nothing has been recorded the command answers `nothing to undo - no action has changed the
  model or the section draft yet`.

Prints one line: `undid <the line the change printed>` - e.g. `undid node 3 added at (1, 2, 0)` or
`undid section line (0, 0) -> (100, 0) added` - or why there is nothing to revert.

### `redo`

```
redo
```

Re-applies the change the last `undo` reverted - a model change or a step of the section draft -
and re-records it on the undo side, so `undo` and `redo` step back and forth through the same
history.

- Same scope as [`undo`](#undo): model changes and section-draft edits, never the view.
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

- The console is a pane of the tiled workspace: it opens under the 3D view by default, and dragging its
  tab moves it to another edge or into a tab group. `dock` moves the pane and `size` sets its share of
  the split; the arrangement is persisted in `[tiles]` and the thickness is mirrored into `[console]`.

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
  active user settings file, and the bar's place in the workspace in `[tiles]`, so it reopens
  where it was left.
- The content pane shows the tab's title and, once the tab has one, that tab's editor - the chrome never
  carries explanatory text - and it is where the domain editors land (`model/`). The `geometry` pane is
  the first one with an editor: it stacks four collapsible frames - `Nodes`, `Beams`, `Helpers` and
  `Settings` - on the **background top level** surface, each headed by an open chevron on its left
  (`>` while the frame is closed, the same chevron turned a quarter turn - `v` - while it is open), the
  frames sitting flush against each other. The whole header row - not just the words - opens and closes
  the frame. Which frames are open is view state of the panel: it has no command and is not written to
  `current.toml`, so a restart shows all four open.
- **The content of any tab scrolls when it is taller than the pane**: a vertical slider appears at the
  pane's edge - only when the content really overflows - and the content also follows the mouse wheel,
  so the last frame or number is never clipped away. The title stays fixed above the scrolled area,
  the scroll offset is per tab, and scrolling is view state of the panel, not a command.
- The `Nodes` frame holds two icon buttons and one size field, and no list: the first button arms the
  [node tool](#model), the second selects the [properties panel](#properties)' `Nodes` sheet, and the
  field is the diameter of the node markers in centimetres (`0 … 10`, see [`nodes`](#nodes)). Each button
  is lit while its mode is on and its translated name is the hover text; the field sends its line when
  the gesture ends, and a click only ever queues the command. The other three frames stay empty until
  their editors land.

Effect: `Sidebar(SidebarLayout)`.

### `properties`

```
properties [show|hide|toggle | tab <nodes|beams|groups|sections|materials> | width <points>]
```

| Sub-command | Arguments | Behaviour |
|---|---|---|
| `properties` | - | Prints the three canonical commands that reproduce the panel: `properties show`/`hide`, `properties tab …` and `properties width …`. |
| `properties show` \| `hide` \| `toggle` | - | Shows, hides or flips the **whole panel** - the sheets have no switch of their own. |
| `properties tab <nodes\|beams\|groups\|sections\|materials>` | `nodes`, `beams`, `groups`, `sections` or `materials` | Lists that sheet **and shows the panel**: the node table, the beam table, the group table, the section table or the material table. |
| `properties width <points>` | positive number of egui points, clamped to `200 … 720` | Width of the panel **and shows it**. |

- The panel is **one pane** of the tiled workspace - stacked **under the tool sidedock** by default -
  drawn on the `background dialog` surface. Its **tab strip** (`Nodes`, `Beams`, `Groups`) is the
  workspace's own tab-bar idiom: the frame colour across the panel, the open sheet filling its tab
  with the dialog colour (which runs into the body below) and each closed one staying flat on the
  frame. The sheet itself sits in a recessed well on the **background intermediate** surface, so the
  four lists are one click apart and never side by side. Dragging the pane's tab moves it anywhere
  in the workspace, and the sheets stay together.
- The panel is the **only switch**: `properties show|hide` is what puts it down or brings it back, so
  the sheets are never shown or hidden one at a time. Its tab strip, the table icons of the tool
  sidedock's `Nodes`/`Beams` frames, arming the beam tool and the [`select`](#select) follow below all
  open it on the sheet they name.
- The panel is **view state**, stored in the `[properties]` table of the active user settings file:
  whether it is shown, which sheet is listed and its width. The objects it lists are **project**
  state (see [`model`](#model)).

- One row per node: its id (the model's own number, **read-only**), its `x`/`y`/`z` coordinates in the
  project unit and a `×` button that deletes it. The sheet's **last row** (`+`) creates a node at the
  coordinates typed beside its `Add` button. A coordinate reaches the model when the gesture ends - one
  `model node move` per drag - so a drag is one log line and one entry on the undo history. The colour is
  not a row: every node is drawn with the one colour of the `Nodes` frame (see [`nodes`](#nodes)).
- One row per beam: its id (**read-only**), the ids of the nodes at its two ends (**read-only
  references**: a beam always has one node at each end), the **group** it belongs to (a combo box of
  the model's groups, each with its colour - the group is what paints the member, see
  [`model`](#model)), its orientation in the project angle unit (editable) and a `×` button that
  deletes it. An angle reaches the model when the gesture ends - one `model beam orientation` per
  drag - and when the edited row is part of a **multiple selection** of beams the typed angle fills
  the whole selection: one line per selected beam the angle really turns (a member already at that
  angle gets none). Picking another group is one `model beam group <id> <group>` per member the pick
  really moves, filled over the same selection. Two eye columns follow the orientation, headed
  `Line` and `Sect.`, one per part of the member's drawing: the **line** (the cylinder standing for
  the member) and the **profile** (the section of its group, extruded along the member, `Sect.`) -
  lit while that part is drawn and dim
  while the user hid it, the profile eye dimmed further and inert while the group names no section.
  A click queues `model beam line <id> toggle` or `model beam profile <id> toggle`, filled over a
  multiple selection exactly like the group and orientation cells. The sheet's **last row** (`+`)
  creates a beam: the
  start id and the end id typed beside its `Add` button, which sends `model beam add <start> <end>` -
  the new member joins the **current group**, whose name the row shows.
- One row per group: its id (**read-only**), its **name** (editable - a typed name reaches the model
  when the field loses its focus, as `model group rename`), its **colour** (a swatch whose color dialog
  paints every member of the group when it closes, `model group color`), the number of **members** it
  holds (a read-out) and a `×` button that deletes it (`model group delete`, refused while the group
  holds members or is the last one). The sheet's **last row** (`+`) creates a group: the name typed and
  the colour picked beside its `Add` button, which sends `model group add "<name>" <color>`. A name that
  is already taken is **not refused**: the command appends a number (`Walls`, `Walls 2`, `Walls 3`, …)
  and the log prints the name that was actually used. The **id cell picks** the group: a click makes
  it the **current** one (`model group current <id>`), so its whole row becomes the chosen line and
  every member created from now on joins it - the same pick the status bar's `Current Group` opens.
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
- Every beam the **3D view** has selected is the **chosen line** of the `Beams` sheet, and a click on a
  row's **id** queues `select beam <id>` (`Shift`+click `select beam <id> toggle`) - the same lines the
  viewport queues, so the two views are one selection.
- The GUI controls are the **tab strip** itself, the table icons of the tool sidedock's `Nodes`/`Beams`
  frames (`properties tab nodes` / `properties tab beams`, lit while their sheet is the open one), arming
  the beam tool (which opens the beam tab) and the panel's tile separator - drawn in the **drag edge
  color** while it is dragged. A separator drag that reaches the window edge puts the panel down instead
  of leaving a sliver: it queues `properties hide`, so the console records the gesture.

Effect: `Properties(PropertiesLayout)`.

### `layout`

```
layout [reset]
```

| Sub-command | Arguments | Behaviour |
|---|---|---|
| `layout` | - | Prints the line that restores the default arrangement: `layout reset`. |
| `layout reset` | - | Restores the default workspace: the console on its dock side, the properties panel **stacked under the tool sidedock**, the tool sidedock on its side and the 3D view taking the rest. |

- The workspace is a tree of panes: the 3D view, the console, the tool sidedock and the properties panel.
  Every pane has a tab, so a drag moves it to any edge or stacks it with another pane, and dragging a
  separator resizes the split. The arrangement and the relative sizes are persisted in the `[tiles]`
  table of the active user settings file.
- The menu strip and the status bar stay fixed; the panes live in the room between them.
- `console dock`, `sidebar dock`, `console size`, `sidebar width` and `properties width` still work: they
  move the pane to the requested edge and set its share of the split.

Effect: `Tiles(TilesFile)`.

### `nodes`

```
nodes [size <centimetres> | color <color> | hover [diameter <points> | color <color>]
      | selection [diameter <points> | color <color>] | ghost [color <color>]]
```

| Form | Behaviour |
|---|---|
| `nodes` | Prints the seven canonical commands that reproduce how the markers, their two highlight rings and the ghost marker are drawn: `nodes size …`, `nodes color …`, the hover pair, the selection pair, then `nodes ghost color …`. |
| `nodes size <cm>` | Diameter of the sphere a node is drawn as, in centimetres; clamped to `0 … 10` and rounded to a tenth. `0` collapses the markers, which is how they are hidden. |
| `nodes color <color>` | Colour **every** node marker is painted with, alpha included (`#rrggbb` or `#rrggbbaa`, `#` optional on input, printed uppercase). |
| `nodes hover` | Prints the two canonical commands of the ring drawn around the node under the pointer: `nodes hover diameter …` then `nodes hover color …`. |
| `nodes hover diameter <points>` | How much **larger than the marker** that ring is drawn, in points; clamped to `0 … 40` and rounded to a tenth. `0` draws no ring. |
| `nodes hover color <color>` | Colour of that ring, alpha included. |
| `nodes selection` | Prints the two canonical commands of the ring drawn around a selected node - and of the id beside it. |
| `nodes selection diameter <points>` | Extra diameter of the selection ring, in points, `0 … 40`. |
| `nodes selection color <color>` | Colour of the selection ring **and** of the id tag of a selected node, alpha included. |
| `nodes ghost` | Prints the canonical command of the ghost marker the node tool previews: `nodes ghost color …`. |
| `nodes ghost color <color>` | Colour - alpha included - of that ghost, the marker shown on the point the next click would use. The default `#DF545440` is the marker red at a quarter alpha. |

- A node is drawn as an unlit sphere, and `size` is how wide that sphere is while `color` is the one
  colour of every marker: both apply to the whole model at once, because a node carries its position
  and nothing else. The glyph is a unit sphere scaled per marker, so a change costs a rebuild of the
  scene, not a new mesh. A translucent `color` blends the markers over the scene.
- The node tool's ghost marker takes the marker's size and is drawn in the ghost colour itself, so the
  point about to be created reads apart from a node that exists. It stays on its point while the pointer
  is away from the view, exactly like the crosshair (see [`cursor`](#cursor)).
- The two rings are the highlight the viewport draws (see [`select`](#select)): a filled band **around**
  the node under the pointer and around every selected node, with the id of each selected one beside its
  ring. The marker shows through the ring's centre - the band starts on the marker's own edge - and its
  **diameter is how much wider than the marker** it is drawn, in screen points, so a ring keeps its
  distance from the node at any zoom; the id itself has no background and is lettered in the
  selection colour, so the viewport shows through.
- Every value is a **display** preference: the model carries none of them, so nothing here is a
  `Scope::Model` change and nothing here can be undone. They are stored in the `[nodes]` table of the
  active user settings file as `size`, `color`, `hover_diameter`, `hover_color`, `selection_diameter`,
  `selection_color` and `ghost_color`; the `Nodes` frame of the tool sidedock holds the same values in
  one titled `Style` group of four rows - the marker (`Size:`, `Color:`), the hover ring, the selection
  ring (each `Over diameter:`, `Color:`) and the ghost (`Ghost:`, `Color:`) - and every row stacks its
  second control under the first when the bar is too narrow to hold both. A gesture sends one line: one
  per drag, typed edit or pick.
- Hovering or selecting a node changes what the viewport **highlights**, never what the `Style` group
  edits: the values are global, so the fields already describe how the highlighted node is drawn - and
  every other node with it.
- A size of `0` keeps the nodes in the model (they are still listed, editable and selectable); it only
  stops drawing them.

Effect: `Nodes(NodeDisplay)`.

### `beams`

```
beams [size <centimetres> | gizmo size <points>
      | middle size <points> | snap size <points>
      | hover [width <points> | color <color>]
      | selection [width <points> | color <color>] | ghost [color <color>]]
```

| Form | Behaviour |
|---|---|
| `beams` | Prints the nine canonical commands that reproduce how the members, their local gizmo, the mid handle and the snap handle of the snapping modes, and their two highlight lines and the ghost member are drawn: `beams size …`, `beams gizmo size …`, `beams middle size …`, `beams snap size …`, the hover pair, the selection pair, then `beams ghost color …`. |
| `beams size <cm>` | Diameter of the cylinder a beam is drawn as, in centimetres; clamped to `0 … 50` and rounded to a tenth. `0` collapses the members, which is how they are hidden. |
| `beams gizmo` | Prints the canonical command of the local gizmo: `beams gizmo size <points>`. |
| `beams gizmo size <points>` | How long each of the three axes of a selected beam's local gizmo is drawn, in points; clamped to `8 … 120` and rounded to a tenth. Each tip is the projection of a world point on that axis, so the gizmo is foreshortened by the view and `x` stays exactly on the drawn member. |
| `beams middle` | Prints the canonical command of the mid handle: `beams middle size <points>`. |
| `beams middle size <points>` | How large the **mid handle** - the outlined triangle the middle snapping draws on the middle it captured - is, in points; clamped to `0 … 40` and rounded to a tenth. Its outline is the node hover colour, `1.5` points thick - thinner than a node highlight - and `0` draws nothing: the mode still captures, the mark is just invisible. |
| `beams snap` | Prints the canonical command of the snap handle: `beams snap size <points>`. |
| `beams snap size <points>` | How large the **snap handle** - the outlined hourglass the beam snapping draws on the point of the member it captured - is, in points; clamped to `0 … 40` and rounded to a tenth. It is drawn in the node hover colour, `1.5` points thick like the mid handle, and `0` draws nothing while the mode still captures. |
| `beams hover` | Prints the two canonical commands of the line drawn over the beam under the pointer: `beams hover width …` then `beams hover color …`. |
| `beams hover width <points>` | How much **wider than the beam** that line is drawn, in points; clamped to `0 … 20` and rounded to a tenth. |
| `beams hover color <color>` | Colour of that line, alpha included (`#rrggbb` or `#rrggbbaa`). |
| `beams selection` | Prints the two canonical commands of the line drawn over a selected beam - and of the id beside it. |
| `beams selection width <points>` | Extra width of the selection line, in points, `0 … 20`. |
| `beams selection color <color>` | Colour of the selection line **and** of the id of a selected beam, alpha included. |
| `beams ghost` | Prints the canonical command of the ghost member the creation crosshair previews: `beams ghost color …`. |
| `beams ghost color <color>` | Colour - alpha included - of that ghost, the member drawn while a beam is being created. The default `#FBFBFB40` is the default group's near-white at a quarter alpha. |

- A beam's **line** is drawn as an unlit cylinder between the positions of the two nodes it names,
  and `size` is how thick that member is. Its **colour is not a display setting**: a member belongs
  to a **group** (`model beam group`), and the group's colour paints it (`model group color`), so a
  run of members takes one colour at once and the 3D view can never disagree with the group table.
  The glyph is a unit cylinder scaled per member, so a change costs a rebuild of the scene, not a
  new mesh. The line is drawn **flat** (unlit), so it shows the colour the user picked and nothing
  else.
- A member is drawn in **two parts**, each with an eye of its own in the `Beams` sheet: its **line**
  - the cylinder `size` and `beams` describe - and its **profile**: when the member's group names a
  section (`model group section`), the section is **extruded along the member** - its side walls
  follow the outline and its holes, and a cap closes each end. The section's **Z** axis stands on
  the member's local `z` (`x` along the member, `y` its reference axis, `z = x × y`), so the profile
  stands upright at a zero orientation and turns with the member whenever its ends or its
  orientation move. The profile carries the **group's colour, alpha included**, exactly like the
  line - one translucent group draws both blended - and `beams size` sizes the line only: a profile
  is drawn at the section's own dimensions. Either part is shown or hidden per beam with
  [`model beam line|profile`](#model). Where the line is flat, the **profile is shaded**: it is
  drawn matte - no metal, no specular reflection - and lit by the view's **studio light**, a
  directional light fixed to the camera (from the upper left of the view, in front of the viewer),
  with enough ambient light that the dark side keeps its colour. Every face of the extrusion takes
  that light at its own angle, so the shape of the section reads in 3D whichever way the model is
  orbited - like the default viewport of a CAD tool. Neither the light nor the ambient is a setting.
- The member being drawn is previewed as a **translucent ghost**: while the creation crosshair
  holds a member's first end, the scene draws the member about to be created as a cylinder in the
  `beams ghost color` and the thickness `beams size` gives it, and the preview line beside the
  crosshair carries that same colour. Once the far end is placed the real member stands in its place -
  the ghost only ever shows a member that does not exist yet. The ghost of the **graphical move**
  carries the colour of each moved member's own group at the alpha factor of `beams ghost color`, so
  the user sees which members are moving.
- The two highlight lines are the selection overlay (see [`select`](#select)): a line over the
  member under the pointer and over every selected one, plus the id of each selected beam - and,
  for a selected beam, its **local gizmo** (three arrows from its start node). Their **width is how
  much wider than the member** they are drawn, in screen points, so a line keeps its distance from
  the beam at any zoom; the id has no background and is lettered in the selection colour, and it is
  **set off the middle of the member across its screen perpendicular** - above it, or to its right
  when the member stands straight up on the screen - so it never sits on the line it names.
- Every value is a **display** preference: the model carries none of them, so nothing here is a
  `Scope::Model` change and nothing here can be undone. They are stored in the `[beams]` table of
  the active user settings file as `size`, `gizmo_size`, `middle_size`, `snap_size`,
  `hover_width`,
  `hover_color`, `selection_width`, `selection_color` and `ghost_color`; the `Beams` frame of the
  tool sidedock holds the same values in one titled `Style` group of six rows - the member
  (`Size:`), the local gizmo (`Size:`), the mid handle of the middle snapping
  (`Mid handle:`, `Size:`), the snap handle of the beam snapping (`Snap handle:`, `Size:`), the
  hover line, the selection line (each `Over width:`, `Color:`) and the ghost
  (`Ghost:`, `Color:`) - and every row stacks its second control under the first when the bar is too
  narrow to hold both. The member's **colour is not among them**: it is the group's (see
  [`model`](#model)).
- Hovering or selecting a beam changes what the viewport **highlights**, never what the `Style`
  group edits: the values are global.

Effect: `Beams(BeamDisplay)`.

### `cursor`

```
cursor [size <points> | color <color> | text [size <points> | color <color>]
      | field [color <color>] | locked [color <color>] | reset]
```

| Form | Behaviour |
|---|---|
| `cursor` | Prints the six canonical commands that reproduce the creation crosshair, its text and its plates: `cursor size …`, `cursor color …`, the text pair, then `cursor field color …` and `cursor locked color …`. |
| `cursor size <points>` | **Span** of the crosshair - the end-to-end length of each of its two strokes - in points; clamped to `6 … 120` and rounded to a tenth. |
| `cursor color <color>` | Colour the crosshair is painted with, alpha included (`#rrggbb` or `#rrggbbaa`, `#` optional on input, printed uppercase). |
| `cursor text` | Prints the two canonical commands of the text written beside the crosshair: `cursor text size …` then `cursor text color …`. |
| `cursor text size <points>` | Size of the tool's name (`Node`, `Beam`) **and** of its three coordinate fields, in points; clamped to `8 … 32`. |
| `cursor text color <color>` | Colour of the tool's name and of its three coordinate fields, alpha included. |
| `cursor field` | Prints the canonical command of the plate the field being entered is drawn on: `cursor field color …`. |
| `cursor field color <color>` | Colour - alpha included - of the plate under the field that takes the keystrokes. A field that still reads the pointer takes the frame colour at this colour's alpha, so the three plates read as one group. |
| `cursor locked color <color>` | Colour - alpha included - of the plate under a field the user has locked with `,`. |
| `cursor reset` | Puts all six values back to the defaults (`24` points, `#FFFFFF`, `13` points, `#FFFFFF`, `#00FF00BF`, `#FF0000BF`) and prints them. |

- While a creation tool is armed the pointer over the 3D view is replaced by a **crosshair**
  standing exactly on the point the tool would create - the ground point under the pointer (on the
  grid while `snap grid` is on), or the node `snap node` captured. The tool's own name is written
  against it and, below that name, the point reads in three fields, `X`, `Y` and `Z`, in the project
  length unit, each on a translucent plate - one field, in the project length unit, while the ortho lock
  draws a member or while the beam snapping captured one (see below).
- **The fields are the input.** `X` takes the keystrokes the moment the tool is armed; a digit, a
  `.` or a `-` fills it, typed on the top row or on the numpad. `,` locks the field it is in at the
  value it shows (what was typed, or the coordinate the crosshair stands on) and hands the keystrokes
  to the next one, so `1.5 , -2 , 0` fills the whole point - and on `Z`, the last field, it **places**
  the point exactly like `Enter`, so a trailing `,` validates without a separate keystroke. `Tab` is
  the same key at any time, for a keyboard that cannot reach the comma. `Backspace` erases the last
  character.
- **A locked field constrains the pointer, it does not freeze it.** The crosshair (and the node tool's
  ghost) keeps moving with the mouse, clamped to what is still free:

  | locked | the pointer moves the point | the fields show |
  |---|---|---|
  | nothing | on the ground plane `z = 0`, on the grid while `snap grid` is on | `X`, `Y`, `Z` live |
  | `X` | along the vertical plane `x = value`: `y` on the grid, `z` free - a node may leave the ground | `X` locked, `Y` and `Z` live |
  | `X`, `Y` | up and down the vertical line `(c, d, ·)`: `z` is the height of that line closest to the pointer | `X`, `Y` locked, `Z` live |
  | `X`, `Y`, `Z` | nothing at all | all locked |

  A locked value is never re-snapped, and typing into a field does not lock it - only `,` does. A view
  exactly parallel to the locked plane (`X` locked while looking straight down) or along the locked
  line (`X` and `Y` locked, looking down the `z` line) has no answer, so the crosshair is not drawn
  rather than inventing a point. While an axis is locked the `snap node` magnet is off: the lock owns
  its coordinate, so nothing may promise an end the member cannot land on.
- `Enter` - or a left click in the view - **places** the point: the node tool queues one `model node
  add <x> <y> <z>` and starts another node, the beam tool takes the end and asks for its pair, then
  queues one `model beam add …` **and starts the next member at that end** - a member chains, so a run
  of members is a run of placements, and `Esc` (the beam tool's own `model beam tool off`) ends the
  chain and drops the member being drawn. A point with nothing typed is exactly the
  point the tool published, so a plain click still creates where the crosshair stands. A field holding
  something that is not a length keeps the keystrokes and places nothing, and a far end on the member's
  own first end queues nothing - the model refuses a member with no length.
- **The member just placed stays previewed until the pointer leaves its far end.** The queued line
  reaches the model on the frame *after* the placement, so the frame that places the far end would
  have nothing to draw at the end of its chain - its preview line is a point - and the member the
  user just drew would blink out until the scene derived it. While the chain preview is that short
  the member just placed is drawn in its place, so the member is on screen from the click to the
  scene, with no gap.
- **Leaving the 3D view freezes the ghost, it does not cancel it.** While the pointer is over a panel,
  over another window or outside the window nothing about it is read: that frame's keystrokes are
  dropped and the aim is not recomputed, so the crosshair, the tool's name and the preview line stay
  drawn on the last point they stood on - and the fields, the locks, the member's first end and the
  ortho axis are kept, so a return to the view resumes the beam being drawn exactly where it stopped.
  A capture that needs the pointer - a node, a middle, a captured member - is released with it, so the
  `From start` field of [`snap beam`](#snap) goes back to the three coordinates (and starts over).
  Only `Esc` (the tool's own `… off` line) and arming the other tool throw the entry away.
- **With the ortho lock on, the beam tool's far end reads in one field instead of three** (see
  [`snap`](#snap)): the member is drawn on the `X`, `Y` or `Z` axis through its first end - the one the
  pointer runs along on the screen, so toward the top of the first end is `+Z` and toward the bottom
  `-Z` - and the block labels that one field `+X`, `-X`, `+Y`, `-Y`, `+Z` or `-Z`. The
  number in it is the **distance from the first end** in the project length unit, and placing it puts
  the second node that far along the labelled direction: the lock says which way, the typed value says
  how far. The node tool, and the first end of a member, keep the three coordinates - nothing about
  their entry changes.
- **With the beam snapping on, the block reads one field named `From start`** (see
  [`snap`](#snap)): while the crosshair is captured on a member it slides **along** that member, and
  the number is the distance from the member's start to the point it stands on, in the project length
  unit - live while the pointer moves. Typing a value and validating it (`Enter`, or a click) queues
  one `model beam split <id> <distance>`, which creates the node there and cuts the member in two;
  a value outside the member is refused, the field stays open and the console says why, and a
  distance that lands on an end creates nothing - the node that is already there is the point the
  next operation uses. With the node tool the entry then starts another node; with the beam tool the
  cut node is where the member being drawn starts, and a far end is an ordinary `model beam add`
  whose landing on the member cuts it in the same change.
- The field taking the keystrokes is plated with `field color`, a locked field with `locked color`,
  and a field that still reads the pointer with the frame surface at the alpha of `field color` - each
  plate carrying its own transparency.
- Every value is a **display** preference: the model carries none of them, so nothing here is a
  `Scope::Model` change and nothing here can be undone. They are stored in the `[cursor]` table of
  the active user settings file as `size`, `color`, `text_size`, `text_color`, `field_color` and
  `locked_color`; the `Crosshair` tab of `UI Settings…` holds the same six controls, in a `Crosshair`
  section, a `Text` one and a `Field` one.

Effect: `Cursor(CursorDisplay)`.

### `select`

```
select [node <id>...] [beam <id>...] [group <id>...] [add|remove|toggle] | select clear |
       select window [crossing [color <color>|fill <color>] | window [color <color>|fill <color>]]
```

| Form | Behaviour |
|---|---|
| `select` | Prints the line that restores the selection: `select node 1 3 beam 2`, or `select clear`. |
| `select node <id>...` | Selects exactly those nodes, dropping whatever was selected before - beams included. |
| `select beam <id>...` | Selects exactly those beams, dropping whatever was selected before - nodes included. |
| `select node <id>... beam <id>...` | Selects both kinds at once: that is the **multiple selection** the status bar counts and the context menu acts on. |
| `select group <id>...` | Selects every **member** of the group - the beams it paints; a node is not grouped. `add`, `remove` and `toggle` work on that expansion like on any named object. |
| `select … add` | Adds the named objects to the selection, leaving the other kind alone. |
| `select … remove` | Drops the named objects from the selection. |
| `select … toggle` | Adds each object that is not selected and drops each one that is - what a `Shift`+click queues, so the click and the line mean the same thing. |
| `select clear` | Empties the selection, nodes and beams together. |
| `select window` | Prints the four canonical lines that reproduce how the selection window is drawn. |
| `select window crossing [color <color>\|fill <color>]` | Prints, or paints, the **crossing** window - the pointer moving left - and the lasso: its outline (`color`, light green `#90EE90` by default) or its fill (`fill`, `#91F09133` by default, the outline colour at a fifth alpha). |
| `select window window [color <color>\|fill <color>]` | Prints, or paints, the **enclosing** window - the pointer moving right: its outline (light blue `#ADD8E6` by default) or its fill (`#AFD7E633` by default). |

- The **selection** is view state: the model says nothing about it, so the `select node|beam …` forms are not undoable and nothing about the selection is written to the project. The `select window …` forms are display preferences and are stored per user in `[selection-window]` of the settings file (see [Persistence](#persistence)).
- This verb is the only writer of the selection. A click in the 3D view queues exactly these lines: a click on a node sends `select node <id>`, a click on a beam sends `select beam <id>` (a node wins when the pointer covers both - it is the handle a member hangs from), and `Shift`+click sends the `toggle` form. A click on the **empty view** no longer clears: it arms the **selection window** (below).
- The **selection window** is what a click on the empty view starts. **Click, then move** draws a dashed rectangle that follows the pointer, and the direction from the point the click landed decides its selection: moving **left** is the **crossing** window (light green, `select window crossing color`) - every node inside the box and every beam with **any part** inside it; moving **right** is the **enclosing** window (light blue, `select window window color`) - only the nodes inside and the beams **whose two ends are inside**. The objects the box covers are highlighted **live** while it is resized with the **hover** highlight - the look of the object the pointer is about to pick, without ids; the validating click then turns them into the selection look (ring/line in the selection colours, with ids). The next left click validates: one canonical `select node … beam …` line (or `select clear` for an empty box), so the whole box is one command and one log line; `Shift` at that click queues the `… add` form instead of replacing. A **press and drag** from the empty view becomes a free-form **lasso** (the crossing colour, filled) once the pointer travels more than a few points; it follows the pointer, highlights what it covers live, and the release validates it with the same line. `Esc` drops a box or a lasso without a line - nothing was selected yet - and arming a tool drops it too.
- The box is **drawn** in the outline colour the user picked (`select window crossing|window color`), with a dashed perimeter and the fill colour beside it (`select window crossing|window fill`) for its fill - each colour carrying its own alpha factor; the lasso is filled the same way from the crossing fill (triangulated, so a concave path fills only what it really encloses). It is clipped to the band the 3D view keeps. Only objects in front of the camera can be inside it: the test is the node's projected centre and the member's projected segment, like the picking.
- An empty box commits `select clear`, which logs nothing while there is nothing to clear; with `Shift` an empty box queues nothing at all.
- `select group <id>` stands for the group's **members**: the beams that belong to it (`model beam group`), in id order. The **group table** binds it: a right click on a group row opens a menu whose `Select all objects` item queues that line. A group with no member names no object, so the replacing form empties the selection (like `select clear`) while `add` adds nothing; a node is not grouped, so it is never a member. Naming a group leaves the sheet focus alone, so the Groups sheet stays open while several groups are selected one after the other.
- **Hovering is not a command.** The object under the pointer is highlighted by the viewport, a pointer transient deliberately kept out of the log - it changes with every pixel of the mouse. It is *kept* while the pointer is over a panel, so the highlight the user just made is the one the panel is still about.
- The **overlay** marks a selected node with a filled ring around its marker and its **id**, a hovered one with a narrower ring; a selected beam with a thicker line, its id and its **local gizmo**, a hovered one with a thinner line. Both take their extra width/diameter and their colour from [`nodes`](#nodes) and [`beams`](#beams). The id is lettered in the selection colour **with no background**, so the viewport shows through; a node's id sits above its ring, a beam's id is set off the middle of the member across its screen perpendicular (above it, or to its right when the member stands straight up on the screen), so it never covers the line it names. A node's marker stays visible inside its ring. An object that is both keeps the selected look. Everything is drawn in screen space on the 3D view, clipped to the band the docked panels leave free. The objects a selection window covers while it is being drawn take that **hover** look (no ids), so a candidate reads as "about to be picked" and only the validating click turns it into the selected look.
- The **local gizmo** of a selected beam is three arrows with their origin on its **start** node: `x` along the member towards its end, `y` the reference axis the orientation angle turns and `z = x × y`, which stands up at zero orientation - the angle is the rotation **about x**, so a quarter turn swings `z` down to the horizontal ([`model beam orientation`](#model) sets it). `x`, `y` and `z` are painted in the fixed axis colours (red, green, blue) used by the corner orientation gizmo, a dot in the selection colour marks the origin, and each arrow is [`beams gizmo size`](#beams) **points** long - a screen length, so the gizmo keeps its size at any zoom - and each tip is the projection of a world point on its axis, so the gizmo is foreshortened by the view and `x` stays exactly on the drawn member (an axis pointing at the camera collapses instead of lying about the depth). A member standing straight up has no horizontal normal, so its gizmo starts from the same fallback the model uses (`y` along `+X`). A hovered beam gets no gizmo - it is the mark of a selection.
- The ids are the numbers [`model node list`](#model) and [`model beam list`](#model) print. A node or a beam the model does not hold fails the whole line with `invalid value "9" - expected the id of an existing node` (or `… of an existing beam`), and an object that disappears from the model - deleted, or left behind by an undone addition - leaves the selection with it.
- `Esc` drops a live **move** (or its pending **origin pick**) and a **selection window** after it - all gestures that queued nothing - then queues `select clear` while no tool is armed; with a tool in hand it puts the tool down, and while the context menu is open it closes that menu instead.
- The **context menu** is what the selection is for: a right-click on the 3D view opens it, and its items follow what is selected - nodes only: `Move` and `Delete`; beams only: `Move`, `Delete` and `Orientation…`; both: the multiple-selection menu, `Move` and `Delete`. `Move` arms the graphical move (`model node move`, whose origin pick comes first) and its `Delete` queues [`delete`](#delete). The menu closes on its own item, on `Esc`, on a click outside it, or as soon as the selection empties.
- The **properties panel** follows the selection, and drives it: the row of every selected object is the
  chosen line of its sheet, and a click on a row's **id** queues `select node <id>` / `select beam <id>`
  (`Shift`+click for the `toggle` form).
- The panel holds the node sheet and the beam sheet as **two of its tabs**, and the open tab follows the
  kind picked last: the selection remembers whether the last group of the line named a `node` or a
  `beam`, and when that kind changes while the panel is **shown**, its sheet switches to that kind (the
  line it queues is [`properties tab …`](#properties); in the old selection order that is
  `select node 1 beam 2` → beams, `select beam 1 node 2` → nodes). A panel the user put down is never
  popped open by a click, so with it closed a pick just selects: the panel stays where the user put it.
  The group table is never opened by a pick - a group is not selectable.
- What the selection is *for*: [`delete`](#delete) removes it, and the context menu offers that and the graphical move (`Move`).
- Graphical controls: the 3D view itself and the node and beam sheets of the properties panel (see the bindings table above); a group is not selectable, so its table never follows the selection.

Effect: `Selection(<nodes and beams>)`; the `select window …` forms return `SelectionWindow(<crossing colour, crossing fill, window colour, window fill>)`.

### `delete`

```
delete
```

| Form | Behaviour |
|---|---|
| `delete` | Deletes every object selected in the **view in front**. With the **custom-section editor** in front it removes the points, lines and circles picked in the draft (`1 point removed`, `2 points and 1 line removed`, `1 point, 1 line and 2 circles removed`; a removed point takes the lines through it and the circles centred on it, a picked circle goes without its centre point, and the pick is cleared because the draft's indices are renumbered) - or prints `nothing is selected in the section draft - click a point, a line or a circle first`. With the 3D view in front it deletes the 3D selection - or prints `nothing is selected - click an object in the 3D view first` while the selection is empty. `Delete` is the `delete-selection` shortcut and the 3D context menu's `Delete` queues it too. |
| `delete <anything>` | Rejected with `usage: delete`: the line takes no argument, because the objects are the selection. |

- It is the **one** deletion the selection has: the context menu's `Delete` and the `Del` key
  (`delete-selection`) queue this same line, so the three are one action.
- **One object per change**: every beam gets its own `beam <id> deleted`, every node its own
  `node <id> deleted` (or `… deleted with 2 beams` when the node takes members that are not
  selected), so [`undo`](#undo) steps back through the selection object by object.
- The **beams go first**, and the beams this command deletes are left out of a node's own
  change: a beam deleted after its node would name a beam the model no longer holds. The
  members a deleted node carried that were *not* selected travel in that node's change, so one
  `undo` puts the node and its members back together.
- It changes the model, so it is on the undo history; the **selection** it reads is view state
  and is pruned afterwards, so a deleted object is never left selected.

Effects: `Model { edit, label }` (one per deleted object).

### `file`

```
file [new | open [<file>] | save [<file>] | save as [<file>] | recent [list|clear] |
      unsaved save|discard|cancel | import [<file>] |
      export [<file> [<version>] | <format> [<version>]]]
```

| Form | Behaviour |
|---|---|
| `file new` | Starts an **empty project**: the model, the project units, the grid's visibility/cell/subdivision and the current group go back to their defaults, the session detaches from its file and the undo history is cleared. The **custom-section editor closes with its draft** (a draft is not part of any project): the editor tab and the tool sidedock pane go, and the console names the draft it dropped (`the custom section "<name>" was discarded`), so the new drawing starts with no editor open. |
| `file open` | Opens the **operating system's open dialog** with the `*.rfea` project filter; the file it returns is sent as the same command with that path. |
| `file open <file>` | Reads a `.rfea` project document and **replaces the model** with it, with its units and grid. Every `[[sections]]` record comes back with it - the project's own copies, wherever they came from (parametric, drawn, or added from the user library) - and each is editable with `section edit <id>` (`Edit Section`). The custom-section editor closes with the draft of the previous project (its `source` id names a section of the old model), as `file new` does. |
| `file save` | Writes the project the session is attached to. A session that was never saved (or opened) asks for a file name first, exactly like `file save as`. Every section of the model goes into `[[sections]]`: the list of the `Sections` sheet is exactly what the file holds, whatever the section's source. |
| `file save <file>` | Writes the project to that `.rfea` file and attaches the session to it. |
| `file save as` | Opens the **operating system's save dialog**; the name it returns is sent as `file save as "<file>"`. |
| `file save as <file>` | Writes the project to that `.rfea` file and attaches the session to it. |
| `file recent` / `file recent list` | Prints the last seven project files opened or saved, one `recent project: <path>` line each, most recent first - or `no recent project`. |
| `file recent clear` | Forgets the list (`recent projects cleared`). |
| `file unsaved save` | The **Save** answer of the "Unsaved changes" dialog: writes the current document (asking for a file name when the session has none) and then performs the `file new` / `file open` that was waiting. |
| `file unsaved discard` | The **Discard** answer: performs the waiting `file new` / `file open` without saving. |
| `file unsaved cancel` | The **Cancel** answer: leaves the project exactly as it was (`cancelled - the project was left as it was`). |
| `file import` | Opens the **operating system's open dialog** with the `DXF` and `DWG` filters; the file it returns is sent as the same command with that path. |
| `file import <file>` | Reads a `.dxf` or `.dwg` drawing and adds its lines, polylines and points to the model. |
| `file export` | Opens the **operating system's save dialog** with both filters at release `2018`; the name it returns is sent as the same command (a name with no extension takes `.dxf`). |
| `file export <format> [<version>]` | Opens the save dialog on that format's filter, named with the release (`DWG 2013 (*.dwg)`); `<format>` is `dxf` or `dwg`. |
| `file export <file> [<version>]` | Writes the beams of the model to that `.dxf` or `.dwg` drawing, as `<version>` (default `2018`). |

- **The project document** is the `.rfea` file of the whole session: the sections and the
  materials (`[[sections]]`, `[[materials]]`), the groups (with their section and material),
  the nodes, the beams (with their group and orientation), the current group, the project
  **units**, the project-level fields of the **grid** (visibility, cell size, subdivision) and
  the reserved sections of the features that will consume the model (`[supports]`, `[loads]`,
  `[load-combos]`, `[joints]`, `[results]`). It carries a **version** so a converter can
  migrate an older file, and a file from a newer rFEA is refused. The full layout is
  described in [`project-file.md`](project-file.md).
- **Opening replaces the model as a whole**: the geometry, the units and the grid come from
  the file, the **undo history and the selection are cleared** (a change of the previous
  document could not be undone against the new one), and the project file name is shown at
  the top of the `File` menu. A document that cannot be read, comes from a newer rFEA, or
  names a missing node or group changes nothing (`nothing opened: …`).
- **Saving never changes the model**: `file save` writes the document of the moment to the
  file the session is attached to, `file save as` asks for a new one and attaches the session
  to it. A failure prints `project not saved: …` and leaves the file as it was.
- **The last seven projects are remembered**: every successful `file open` and `file save`
  records its file (absolute, most recent first, no duplicate), and `File ▸ Open recents`
  lists them with one item per document, each queueing `file open "<path>"`. The list is
  **user** state, stored in `recent = ["…"]` of `current.toml` - never in the project
  document. A file that cannot be opened stays in the list until `file recent clear` (it may
  be on a drive that is not mounted right now).
- **Unsaved work is never thrown away silently**: `file new` and a `file open` (typed or picked)
  that would replace a document whose model, units, grid visibility/cell/subdivision or current
  group changed since it was opened, saved or created **hold the request back** and open the
  **Unsaved changes** dialog. The dialog reads *You have unsaved changes. What would you like to
  do before leaving?* and its three answers are the `file unsaved …` lines: `save` writes the
  document first - asking for a file name when the session has none - and then performs the
  waiting action, `discard` performs it without saving, `cancel` (also `Esc` or a click on the
  backdrop) leaves everything as it was. A save the prompt started is the only thing that can
  release the held-back action; a dismissed save dialog cancels it.
- `file new` resets the **project**, not the application: the model, the display units, the
  grid's visibility/cell/subdivision and the current group go back to their defaults and the
  session detaches from its file (its `File` menu name becomes `Untitled`), while the user's
  own settings (colours, fonts, the grid's fade and greys, panels) stay as they are.
- `<version>` is a drawing release: `2018`, `2013`, `2010`, `2007`, `2004`, `2000` or `R14` (case-insensitive). Both formats support every one of them; the writer down-saves the drawing to the release, converting or omitting what that release cannot hold. An unknown release fails with `invalid value "…" - expected a drawing release (2018, 2013, 2010, 2007, 2004, 2000 or R14)`.
- `<file>` is used as typed when it is a path, and its **extension selects the format**: `.rfea` for the project document, `.dxf` or `.dwg` for the drawing exchange (all case-insensitive). Any other extension fails with `invalid value "…" - expected a .rfea project file` (or `a .dxf or .dwg file`) before anything is read or written. A path with spaces is quoted, like any other argument.
- The bare forms open the **operating system's file dialog** (`rfd`): `IFileDialog` on Windows, `NSOpenPanel` / `NSSavePanel` on macOS, the XDG Desktop Portal on Linux & BSDs (zenity is its fallback). The dialog owns no behaviour: the path it returns is queued as the very line a typed path sends - the export line keeps the release, e.g. `file export "frame.dwg" 2013`, the project save queues `file save as "<file>"`. The OS remembers the folder it was left on. On Linux the desktop must provide a portal backend or zenity at runtime - there is no GTK build dependency.
- **GUI bindings**: `File ▸ New` queues `file new`; `File ▸ Open…`, `File ▸ Save`, `File ▸ Save as…` queue `file open`, `file save` and `file save as`; `File ▸ Open recents` is a **submenu** of the last seven project files (file names, most recent first; a disabled `No recent project` while the list is empty), each item queueing `file open "<path>"`; the **Unsaved changes** dialog binds its three buttons to `file unsaved save`, `file unsaved discard` and `file unsaved cancel`; `File ▸ Import…` queues `file import`, and `File ▸ Export…` is a **submenu** listing the two formats and their seven releases (`DXF 2018` … `DWG R14`), each queueing `file export <format> <version>`, so the save dialog opens on the matching filter and the file is written as that release. The typed `file export` keeps the both-filters, `2018` behaviour.
- **Import mapping** (`docs/cad-exchange.md` has the long version):
  - a `LINE` is one beam;
  - a `LWPOLYLINE`, `POLYLINE`, `POLYLINE2D` or `POLYLINE3D` is split into its **elementary segments**, the closing one included when it is closed - each segment is one beam (an arc segment is its chord: rFEA has no arc members);
  - a `POINT` is a node;
  - every other entity (`CIRCLE`, `ARC`, `TEXT`, a block reference, …) is ignored and counted in one `ignored 5 entities the model does not represent (Text, Circle)` line. Block references are **not** exploded.
- **No node is created twice**: two ends on one point share a node, an endpoint the model already holds is reused, and two points closer than a micrometre are one node. A segment between a pair of nodes that already carries a beam is skipped.
- **A layer is a group**: the members of a layer join a group of the same name (compared case-insensitively), which **keeps its colour** when it already exists; otherwise the import creates a group named after the layer, painted with the **layer's colour** (`model group add`'s numbering rule applies when the name is taken). AutoCAD colour 7 - the default pen - and a layer without a usable colour take rFEA's default group colour RGB `250/250/250`.
- **Units**: the drawing's `$INSUNITS` says what one drawing unit is (1 inch, 4 millimetres, 6 metres, …). A drawing that carries none - or an unknown code - is read in the **project length unit**, so a `mm` project reads a unitless drawing as millimetres. Either way the console names the unit it used.
- The whole import is **one change**: the groups, the nodes and the beams travel as one batch (and the geometry cleaner's fixes with them), so one [`undo`](#undo) takes the import back - including the groups it created.
- **Export writes the beams and nothing else**: one **layer per group** (named after it, with its colour) and one `LINE` per member on the layer of its group; nodes are not written as `POINT` entities. Coordinates are written in the **project length unit**, and `$INSUNITS` names it (`4` mm, `5` cm, `6` m).
- The import changes the model and is on the undo history; the export changes nothing and is not. Opening a project starts a **new** history; saving and exporting never change one. A file that cannot be read, one that holds nothing the model represents, and a drawing already in the model all answer with their reason and change nothing (`nothing imported: …`, `nothing exported: …`).

Effects: `OpenProject(Option<PathBuf>)` (`open`; `None` opens the OS dialog), `SaveProject(ProjectSaveRequest { path, mode })` (`save` / `save as`; a `None` path with `Save` writes the current project, anything else opens the OS dialog), `NewProject` (`new`), `ClearRecent` (`recent clear`), `SaveUnsaved` / `DiscardUnsaved` / `CancelUnsaved` (`unsaved save|discard|cancel`), `ImportDrawing(Option<PathBuf>)` (`import`; `None` opens the OS dialog), `ExportDrawing(ExportRequest { path, format, version })` (`export`; a `None` path opens the OS dialog on the request's format and release).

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
of its own. The **tile separators** of the workspace are the one exception: they take it only while they
are dragged, and rest on the frame colour under the pointer, because a hover highlight would draw a bar
the height of the whole workspace at whatever edge the pointer happens to rest on.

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
menu [background <color> | text <color> | font size <points> | reset]
```

| Form | Behaviour |
|---|---|
| `menu` | Prints the three canonical commands that reproduce the current appearance (`menu background …`, `menu text …` and `menu font size …`). |
| `menu background <color>` | Sets the background colour of every contextual menu, alpha included (`#rrggbb` or `#rrggbbaa`) - the alpha factor is the transparency of the menu. |
| `menu text <color>` | Sets the colour of the menu items, alpha included. |
| `menu font size <points>` | Sets the menu text size, clamped to `8 … 32` points like every other text size. |
| `menu reset` | Background, text colour and text size back to their defaults (`#1B1B1FD9`, `#EBEBEB`, `13` points); the line it ran is echoed. |

- A contextual menu opens on a **right-click on the orientation gizmo** (see [`gizmo`](#gizmo)); its
  first item switches the projection, i.e. it sends `view projection parallel` or
  `view projection perspective`.
- The background carries its own alpha factor (`background`, `text` and `font-size` in the `[menu]`
  table of the active user settings file), so the text colour is never faded along with the frame.
- The text size lives here rather than in [`font`](#font) because a menu is the only surface it sizes.
- The `Context menu` tab of `ui settings` edits all three values and previews them on a checkerboard.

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
`View control` tab, a `Gizmo` tab, a `Context menu` tab, a `Grid` tab, a `Crosshair` tab and a
`Section view` tab. The `Colors` tab is three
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
three sections, `Background` (the translucent background colour), `Font` (text colour and size) and
`Preview` (a menu item over a checkerboard, so the transparency is visible, see [`menu`](#menu)); the
`Grid` tab is three
sections, `Grid settings` (the `Show grid` switch, cell size, subdivision count and fading distance),
`Line ticks` (the two line colours) and `Reset` (a `Reset to defaults` button, see
[`grid`](#grid)); the `Crosshair` tab is three sections - the crosshair an armed tool aims with, its
text and the plates of its coordinate fields (see [`cursor`](#cursor)); and the `Section view` tab is
seven sections - `Point`, `Line`, `Construction`, `Ring`, `Fill`, `Mesh` and `Handle` - holding the
appearance settings of the custom-section editor (see [`sections`](#sections)). Every section is drawn
on the **background top level** colour. Edits are previewed
live and, on `OK`, the dialog sends the canonical `colors set …`
lines, the canonical `font menu size …` and `font console size …` lines, the canonical `language …`
line, the canonical `view navigation …` line, the canonical `gizmo corner …` / `gizmo size …` lines,
the canonical `menu background …` / `menu text …` / `menu font size …` lines, the canonical
`cursor …` lines, the canonical `grid …` lines and the canonical `sections …` lines (so the log
records the accepted settings). `Cancel`, `Esc` and a backdrop click restore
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
| `blender` (default) | middle drag | `Shift` + middle drag | wheel |
| `autocad` | `Shift` + middle drag | middle drag | wheel |
| `maya` | `Alt` + left drag | `Alt` + middle drag | wheel |
| `viewer` | `Ctrl` + middle drag | middle drag | wheel |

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
      color <minor|major> <color> | reset]
```

| Form | Behaviour |
|---|---|
| `grid` | Prints the six canonical commands that reproduce the current grid. |
| `grid show` \| `hide` \| `toggle` | Draws or hides the ground grid on the `z = 0` plane. |
| `grid scale <units>` | Size of one minor cell in world units; clamped to `0.001 … 1000`. |
| `grid subdivision <cells>` | Minor cells between two major lines; clamped to `1 … 100`; `1` draws a single-level grid. |
| `grid fade <units>` | Fading distance in world units; clamped to `5 … 5000`. The grid starts to fade at half of it and is gone at the distance. |
| `grid color <target> <color>` | Repaints one grey level, alpha included (`#64646459` and `#5A5A5A99` by default: the lightest level at `0.35` alpha, the major one at `0.6`). `<target>` is `minor` or `major` (case-insensitive). |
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
- Each level's transparency is the alpha factor of its own grey (minor lines faintest, then the major
  ones; the axes keep their fixed `0.95` alpha); the stored greys carry it, so fading a level is just
  another `grid color`.
- Each level **replaces** the fainter one: a major line is drawn in the major colour instead of a blend
  with the minor line under it, and an axis line hides both greys. What you set is what you see.
- No menu item: the `Grid` tab of `ui settings` is the GUI control, and it sends these commands on `OK`.
  Its `Reset to defaults` button (and the dialog's own `Reset` while the tab is visible) only puts the
  draft back to these defaults - `OK` then records the six lines, so the console stays the truth.

Effect: `Grid(GridSettings)`.

### `snap`

```
snap [grid|node|middle|beam|tangent|ortho [on|off|toggle] | node radius <points>]
```

| Form | Behaviour |
|---|---|
| `snap` | Prints the seven canonical commands that reproduce the modes: `snap grid on`, `snap node off`, `snap node radius 12`, `snap middle off`, `snap beam off`, `snap tangent off`, `snap ortho off`. |
| `snap grid` \| `snap node` \| `snap middle` \| `snap beam` \| `snap tangent` \| `snap ortho` | Names the target without changing it - same output as `snap`. |
| `snap grid on` \| `off` \| `toggle` | Switches grid snapping on or off; `toggle` flips the mode in use. |
| `snap node on` \| `off` \| `toggle` | Switches node snapping - the beam tool's capture of a node under the pointer - on or off. |
| `snap node radius <points>` | How close the pointer has to be to a node's marker to capture it, in points; clamped to `1 … 60` and rounded to a tenth. It sets the radius only: the mode keeps its state. |
| `snap middle on` \| `off` \| `toggle` | Switches middle snapping - the creation tools' capture of the middle of the member under the pointer - on or off. It captures within the same `snap node radius`. |
| `snap beam on` \| `off` \| `toggle` | Switches beam snapping - the creation tools' capture of a point **along** the member under the pointer - on or off. It captures within the same `snap node radius`, and the crosshair then slides on the member. |
| `snap tangent on` \| `off` \| `toggle` | Switches tangent snapping - the section editor's line tool capture of the **tangent point** on a circle or an arc edge of the draft under the pointer - on or off. It captures within the same `snap node radius`. |
| `snap ortho on` \| `off` \| `toggle` | Switches the ortho lock of the beam tool on or off: with it on, the far end of a member being drawn stays on one of the three world axes through its first end. |

- `grid`: with it on, the editing tools land on the nodes of the ground grid. The [node tool](#model) is
  what reads it: a node it places lands on the nearest grid node instead of the exact point under the
  pointer, and the ghost marker shows where that is before the click. The cell size is
  [`grid scale`](#grid).
- `node`: with it on, the [beam tool](#model) captures the node under the pointer instead of the ground,
  so a member ends **exactly** on a node that is already there - which is what the model's
  "a beam always has one node at each end" needs. The capture zone is the marker's own on-screen radius
  **or** the radius above, whichever is larger, and the overlay marks the captured node with its ring
  from the moment the tool is armed: the **first** end shows where it will land before it is placed, not
  only once the member is being drawn. The capture also **moves the pointer**: the moment a node is
  captured the cursor is put on that node's own position, so the click that follows lands on the node
  instead of a few points off it, and it stays there while the pointer is inside the capture zone.
  Nothing moves while a mouse
  button is held - a press and its release have to land on one spot for the gesture to be a click - and
  a platform that cannot move the pointer (Wayland, unless the pointer is grabbed) simply keeps it where
  it is. With the mode off the tool always uses the ground point, so a click next to a node creates a
  node there.
- `middle`: with it on, **both creation tools** capture the **middle of the member** under the pointer -
  the midpoint of the member's two ends, projected on the screen and taken when it is within the same
  `snap node radius` as a marker - and a node is placed or a member ends there exactly. The 3D view marks
  the captured middle with a **mid handle** - a small **outlined** triangle - in the node hover colour
  (`nodes hover color`), drawn with a thin `1.5`-point line, sized by
  [`beams middle size`](#beams), and the
  pointer itself is carried onto that point, exactly like the node magnet, so the click lands on it.
  While a node is captured the node wins, and nothing is captured while the [crosshair](#cursor) has an
  axis locked. A node created on a member - by the node tool or by a beam end - **cuts that member in
  two**: the member is removed and two members take its place, its start to the new node and the new node
  to its end, in the same orientation (see [`model`](#model)). With the mode off the tools use the ground
  point, so a click near a member leaves it whole.
- `beam`: with it on, **both creation tools** capture the point of the member under the pointer - the
  point of the member nearest the pointer, clamped to its two ends, within that same `snap node radius`
  - so the crosshair is **locked along the member** and slides on it instead of the ground. The point is
  recovered from the projection itself (a perspective view compresses the far half of a member), so it
  sits under the pointer at any view angle. The 3D view marks it with a **snap handle** - an **outlined**
  hourglass, two triangles meeting at that point - in the same node hover colour and with the same thin
  line, sized by
  [`beams snap size`](#beams), and the [crosshair](#cursor) writes **one** field named `From start`
  instead of `X`/`Y`/`Z`: the distance from the member's start to that point, in the project length
  unit, live while the pointer moves along the member. A validated distance (a typed one, or the one the
  crosshair stands on) queues one [`model beam split <id> <distance>`](#model), which creates the node
  there and cuts the member in two - the middle snapping is the special case of the same cut, half the
  member's length from its start. A distance outside the member (negative, or past its end) places
  nothing: the field stays open and the console prints the warning. A distance that lands exactly on an
  end creates nothing either - the node that is already there is the point, and the line names it - so
  the next operation can start from that node. A **locked field** keeps the capture off its coordinate
  (what the user typed is what the point will use), and the midpoint of the middle snapping wins over
  this capture; the ortho lock does not - an object under the pointer wins over it.
- `tangent`: with it on, the **section editor's line tool** captures the **tangent point** on a
  circle or an arc edge of the draft the pointer is near - the point where the edge being drawn from
  the line's first point touches the curve tangentially, exactly on the circle and perpendicular to
  its radius there. It captures within the same `snap node radius`, measured to the circumference
  (or the arc), and between the two tangent points of a circle the one nearest the pointer is taken;
  an arc edge only offers the tangent points on its own sweep. The point is drawn on the canvas with
  the status bar's `Tangent` mark - a circle with a line touching it at 45 degrees - so the user
  sees where the edge will land. Nothing is captured before the edge's first point exists, a point
  **inside** the circle has no tangent line at all, and `snap node` / `snap middle` win over the
  tangent point while `snap beam` yields to it. The mode has no effect in the 3D view yet.
- `ortho`: with it on, the **far end** of a member being drawn is locked on the `X`, `Y` or `Z` axis
  through its first end, so a member is drawn along a world axis instead of towards an arbitrary point.
  Which axis is the **pointer's answer, read on the screen**: the three axes are projected from the first
  end and the one the pointer runs along is taken - toward the **top** of the first end is `+Z`, toward
  the **bottom** `-Z`, and along one of the drawn ground axes is `±X` / `±Y`. An axis aiming straight at
  the camera (the `Z` axis in a plan view) is drawn as a dot and cannot be picked, and a pointer standing
  on the first end keeps the axis it had. The first end itself is placed like a node (free on
  the ground, or on a captured node), so the lock starts with the second one. The [crosshair](#cursor)
  then writes **one** field instead of `X`/`Y`/`Z`, labelled `+X`, `-X`, `+Y`, `-Y`, `+Z` or `-Z`: the
  axis and the direction the member is taking. The number in it is the **distance from the first end**,
  in the project length unit - typing `2` under `+Y` places the second node two metres along `+Y` from
  the first one - and a plain click still places the point the crosshair stands on. A negative value
  walks the other way. The far end keeps the exact point of the axis nearest the pointer, so only a
  ground axis follows the grid; the height is never snapped. An **object snap wins over the lock**: a
  node, a member's middle or a point along a member under the pointer takes the far end, and the block
  then shows the three coordinates of that point instead of the one distance (the lock is not disarmed:
  the axis is back the moment the pointer leaves the object). A **locked field** is different - it owns
  its coordinate, so nothing is captured while one is in hand.
- Every mode is **project** state, not a user setting: it describes the model being edited, so it is
  **not** written to the live settings file. The project document does not store it yet either, so
  the modes start off on every launch - unlike the [grid](#grid)'s visibility, cell size and
  subdivision count and the [units](#units), which `file save` writes. The capture radius is
  session state for the same reason.
- The modes also have default keyboard shortcuts: `F9` grid snapping, `F3` node snapping, `F4` middle
  snapping, `F5` beam snapping, `F6` tangent snapping and `F8` the ortho lock (see [`shortcut`](#shortcut)).
  Each queues its own `snap … toggle` line, so the key and the icon are one action.
- The GUI controls are the six icons of the **status bar**, the strip along the bottom edge of the
  window (below the console when it is docked at the bottom, drawn on the **background frame color**
  like the application bar). Its right edge carries the display units of the project (see
  [`units`](#units)), and the icons run in from it towards the middle - so read from the **left** they
  are: `Node` (a vector ending on a ringed marker), `Middle` (a member with a triangle at its middle),
  `Beam` (a member with an hourglass on it), `Tangent` (a circle with a line touching it at 45
  degrees), `Ortho` (the perpendicular-lines symbol) and `Grid` (a
  lattice with the node it lands on ringed), the grid being the icon nearest the display units. Each is
  lit
  while its mode is on - the raised dialog surface, like an open
  tab - and a click queues `snap node toggle` / `snap middle toggle` / `snap beam toggle` /
  `snap tangent toggle` / `snap ortho toggle` / `snap grid toggle`, so clicking
  and typing the line are the same action. The icons are the same six the default keys toggle, in the
  same order from the left. A **right click** on the node-snap icon opens its radius
  popup (`Radius:` and one
  field in points); the field queues one `snap node radius <points>` when the drag or the typed edit
  ends, `Esc` or a click outside puts the popup away, and the camera never moves behind it. The controls
  are icon-only - the translated name is the hover text, no explanatory prose. The **left edge** of the
  same strip is the read-out of the tool in hand (see [`model`](#model)): `Select` while no editing tool
  is armed.

Effect: `Snap(SnapSettings)`.

### `input`

```
input [auto|polar|relative|absolute]
```

| Form | Behaviour |
|---|---|
| `input` | Prints the canonical line of the input mode in hand, e.g. `input auto`. |
| `input auto` | The move's vector fields follow the geometry that aimed the move: `Dist`/`θ` on the free plane, `ΔX`/`ΔY`/`ΔZ` on a capture, one signed axis field under `snap ortho` (the default). |
| `input polar` | `Dist` and `θ` relative to the move origin, in the horizontal plane (`!`). |
| `input relative` | `ΔX`, `ΔY`, `ΔZ` from the move origin - `ΔY`, `ΔZ` in the section editor (`@`). |
| `input absolute` | The new absolute coordinates of the move origin - `X`, `Y`, `Z` in the project length unit, `Y`, `Z` (millimetres) in the section editor (`#`). |

- The input mode decides how the **move block** of both views reads its vector: the 3D
  graphical move (a grabbed node or beam, a moved selection, or the move an origin pick
  starts) and the section editor's move, copy and arc-handle gestures. A manual mode
  (`polar`, `relative`, `absolute`) overrides the layout the aim geometry would have picked,
  whatever snapping mode is on; `auto` follows it.
- In the **section editor's creation tools** the mode reads every point after the first: the
  line tool's far end, the rectangle's second corner, the second end of a diameter circle,
  the later points of a three-point circle or arc, the centre and end picks of the
  start-centre arcs. The origin is the point just placed (the chain's previous end, the last
  corner, diameter end, circle or arc point, the start then the centre of an arc): `!` polar
  (`Dist` + `θ` from it, `θ` in degrees from `+Y` towards `+Z`), `@` relative (`ΔY` + `ΔZ`),
  `#` absolute (`Y` + `Z`), while `auto` follows the aim geometry (`Y`/`Z` free, the one
  ortho axis field under `snap ortho`, or `From start` on a captured curve). The first point,
  the point tool, the centre+radius `Radius` step and the start-centre-angle `Angle` step
  keep their own fields, and the pointer still aims through the snapping locks under a manual
  mode.
- It is **project** state, like the [snapping modes](#snap): session-only, **not** written to
  `current.toml` and not stored in the project document yet; it starts at `auto` on every
  launch.
- The choice is the **default** of every move and stays until the user changes it again,
  whatever tool is armed: ending a gesture, picking another tool or switching between the 3D
  view and the section editor keeps it. `!`, `@` and `#` while a move is in flight - or while
  a creation tool is armed in the section editor - queue `input polar` / `input relative` /
  `input absolute`; `auto` is picked from its icon or by typing `input auto`.
- The GUI controls are the four icon-only controls of the status bar's **input-mode group**,
  left of the snapping icons and set apart by a thin divider: `Auto` (a circular arrow around
  a dot), `Polar` (a ray ending in a dot with the arc that sweeps to it), `Relative` (an arrow
  from a start dot to an end dot with the two axis legs that decompose it) and `Absolute` (an
  axis corner with the ringed point it names), read from the left in that order. The mode in
  hand is lit - the raised dialog surface, like an open tab - and a click queues `input auto` /
  `input polar` / `input relative` / `input absolute`, so clicking, pressing the key and typing
  the line are the same action. The controls are icon-only: the translated name is the hover
  text, no explanatory prose.

Effect: `InputMode(InputMode)`.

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
  settings file and start at their defaults (`m`, `deg`, `kN`) on every launch until
  `io/` saves them with the project file - the same split as the [grid](#grid)'s
  visibility, cell size and subdivision count.
- The symbols are SI and identical in every language, so they are not translated; the
  argument is matched case-insensitively (`units force KN` = `units force kN`).
- There is no `reset` form: the defaults are what the model starts from, so selecting
  them is just another `units …` line.
- Units are edited in their own `Settings ▸ Units…` dialog rather than in a tab of
  [`ui settings`](#ui), because they describe the model, not the user.
- The **status bar's right edge** reads them back, e.g. `Unit: m | deg | kN`. The section is a
  control: a left click queues `units dialog`, so it opens the same dialog as `Settings ▸ Units…` and
  the console records the line like any other action. The symbols stay SI in every language; only the
  word in front of them is translated.

Effect: `Units(UnitSettings)` (`length`/`angle`/`force`), `OpenUnitsDialog` (`dialog`).

### `shortcut`

```
shortcut [set <action> <chord> | reset [<action>] | dialog]
```

| Form | Behaviour |
|---|---|
| `shortcut` | Prints one canonical line per action, e.g. `shortcut set toggle-ortho F8`. |
| `shortcut set <action> <chord>` | Binds `chord` to the action. The action is named by its English id (one of the ids below); a chord is a key with optional modifiers, e.g. `F8`, `Ctrl+S`, `Ctrl+Shift+P`. A chord another action already holds is refused, naming its owner. |
| `shortcut reset` | Puts every action back on the default chord of this build. |
| `shortcut reset <action>` | Puts one action back on its default chord. |
| `shortcut dialog` | Opens the **Keyboard Shortcuts** dialog (the `Help ▸ Keyboard Shortcuts…` item); its `OK` sends one `set`/`reset` line per row that changed. |

- An action is **code, not text**: each one owns the command line(s) it queues, so a
  shortcut runs a command - or a series of them - exactly as if it had been typed, and a
  file can only say *which key* an action has. `toggle-ortho` queues `snap ortho toggle`.
- The actions this build ships:

  | Action id | Default | Runs |
  |---|---|---|
  | `toggle-ortho` | `F8` | `snap ortho toggle` |
  | `toggle-grid-snap` | `F9` | `snap grid toggle` |
  | `toggle-node-snap` | `F3` | `snap node toggle` |
  | `toggle-middle-snap` | `F4` | `snap middle toggle` |
  | `toggle-beam-snap` | `F5` | `snap beam toggle` |
  | `toggle-tangent-snap` | `F6` | `snap tangent toggle` |
  | `node-tool` | `N` | `model node tool toggle` |
  | `beam-tool` | `B` | `model beam tool toggle` |
  | `delete-selection` | `Delete` | `delete` |

  `N` and `B` are plain keys: each creation tool is a mode, so the key that arms it puts
  it down again - the same `toggle` the tool icons send - and arming the beam tool puts the
  node tool down, exactly as the icons do. `Del` queues the [`delete`](#delete) verb, which
  expands the selection itself, so the key, the context menu's `Delete` and the typed line
  are one action.
- A shortcut is an ordinary command too: it queues the same line through the same bus, so
  the console records it, and it is a view action like the one it sends - never a model
  change, so `undo` never takes a shortcut back.
- Key names: `A` … `Z`, `0` … `9`, `F1` … `F24`, `Esc`, `Space`, `Enter`, `Tab`,
  `Backspace`, `Delete`, `Insert`, `Home`, `End`, `PageUp`, `PageDown`, `Left`, `Right`,
  `Up`, `Down`, `Comma`, `Period`, `Minus`, `Equal`, `Slash`, `Backslash`, `Semicolon`,
  `Quote`, `Backquote`, `BracketLeft`, `BracketRight`. The modifiers are `Ctrl`, `Shift`
  and `Alt`, in any order and any case, so `ctrl+shift+f8` and `Ctrl+Shift+F8` are one
  chord. A chord is printed in one fixed order (`Ctrl`, `Shift`, `Alt`, then the key).
- A shortcut is **inert while the UI owns the keyboard** - an open dialog, a context menu,
  the snap radius popup or a text field - so a bound key never types into a field or
  closes a dialog behind the user.
- The mapping is written the moment it changes, into `shortcuts.toml` next to
  `current.toml`; the defaults ship in `res/shortcuts/default.toml`, which the application
  never writes (see [Persistence](#persistence)). The files, the key names and the way to add
  an action are described in [Keyboard shortcuts](shortcuts.md).

Effect: `Shortcuts(ShortcutBindings)` (`set`, `reset`), `OpenShortcutsDialog` (`dialog`).

### `model`

```
model [node|beam|group] [list | … ]
model node  [add <x> <y> <z> | move [<id> <x> <y> <z> | by <dx> <dy> <dz>] | delete <id> | tool [on|off|toggle]]
model beam  [add <start> <end> | add <x1> <y1> <z1> <x2> <y2> <z2>
             | split <id> <distance>
             | orientation [<id> <angle>] | group <id> <group>
             | line <id> [on|off|toggle] | profile <id> [on|off|toggle]
             | delete <id> | tool [on|off|toggle]]
model group [list | add <name> [<color>] | rename <id> <name>
             | color <id> <color> | current [<id>] | section <id> <section|none>
             | material <id> <material|none> | delete <id>]
```

| Form | Behaviour |
|---|---|
| `model` | Prints the whole model: every group as `group 1 Default #FAFAFA, 3 beams`, then every node as `node 1 at (1, 2, 0)`, then every beam as `beam 1 node 2 -> node 3, orientation 0 deg, group 1 (Default)`. |
| `model node` \| `model node list` | Prints every node, in id order, or `no nodes in the model` while there is none. |
| `model node add <x> <y> <z>` | Creates a node at those coordinates. The model attributes the id (`1`, `2`, `3`, …) and **never reuses** it. A node created **on a beam**, strictly between its two ends, cuts that beam in two - see below. A node created **where a node already stands** is merged into it: nothing is added, and the line answers `node 3 is already at (1, 2, 0)`. |
| `model node move <id> <x> <y> <z>` | Moves an existing node - and, with it, every beam attached to it. A node moved **onto** another node is merged with it (see below), and one moved **onto** a member is inserted into it. |
| `model node move by <dx> <dy> <dz>` | Translates **everything the selection moves** by that vector, in the project length unit - the one line every mode of the graphical move of the 3D view ends with: the selected nodes **and both ends of every selected beam**, so a member picked on its own moves exactly as if its two nodes had been picked. A zero vector is refused, and so is a selection that moves nothing (`no nodes are selected - select the nodes to move first`). It is **one change**: one `undo` puts every node - and every merge and cut it made - back. |
| `model node move` | Arms the **graphical move** of the selection: the crosshair asks `Select Origin` with the live `X`/`Y`/`Z` fields (every enabled snap captures a point, a typed field owns its coordinate), and once that point is taken the move block asks for the displacement exactly as a move on one node or beam - ending as one `model node move by` line. It fails with `no nodes are selected - select the nodes to move first` while the selection holds no node. |
| `model node delete <id>` | Deletes an existing node **and the beams attached to it**, in one change: `node 4 deleted with 2 beams`. |
| `model node tool [on\|off\|toggle]` | Prints or arms the node tool; the bare form prints `model node tool off` or `… on`. |
| `model beam` \| `model beam list` | Prints every beam, in id order, or `no beams in the model` while there is none. |
| `model beam add <start> <end>` | Connects two existing nodes. Both ids must name nodes the model holds, and they must differ. The new member joins the **current group** - the one the status bar names - so `beam 1 added between node 1 and node 2 in group 2` names the pick it took; `model group current` changes it. |
| `model beam add <x1> <y1> <z1> <x2> <y2> <z2>` | Creates a beam between two points: an end that has **no node** gets one, and an end that lands on an existing node reuses it - so a beam always has one node at each end. An end whose node is created **on another beam** cuts that beam in two, in the same change. |
| `model beam orientation <id> <angle>` | Turns a beam: the angle is typed in the project's angle unit and stored in radians. |
| `model beam split <id> <distance>` | Cuts a beam `distance` from its **start**, in the project length unit: the node is created there and the member is replaced by its two halves - in the member's **group** - in one change: `node 5 added at (…)` then `beam 2 split into beams 6 and 7`, and one `undo` puts the member back. The distance must fall inside the member: a negative one, or one past its far end, fails with `invalid value "…" - expected a distance between 0 and the length of the beam` and changes nothing. A distance that lands on an end (within the model's on-beam tolerance) creates nothing either and answers `beam 2 starts on node 1` / `beam 2 ends on node 4`, naming the node the next operation can use. The [crosshair's](#cursor) `From start` field queues this line, and the middle snapping is the special case of it (half the length). |
| `model beam orientation` | Opens the **Beam orientation** dialog for the selection: `OK` sends one `model beam orientation <id> <angle>` per selected beam. It fails with `no beams are selected - select the beams to orient first` while the selection holds no beam. |
| `model beam group <id> <group>` | Moves a member into group `<group>` - the group is what paints it, so this recolours one member: `beam 3 moved to group 2 (Walls)`. A member already in that group changes nothing and answers `beam 3 is already in group 2 (Walls)`. |
| `model beam line <id> [on\|off\|toggle]` | Shows or hides the **line** of a member - the thin cylinder that stands for it - and prints the canonical line (`model beam line 3 off`); the bare form prints the state as it stands and changes nothing. It is **view** state: never a model change, never on the undo history and never in the project document. The `line` eye of the `Beams` sheet queues `… toggle`. |
| `model beam profile <id> [on\|off\|toggle]` | Shows or hides the **profile** of a member - the section of its group, extruded along the member ([`beams`](#beams)) - under the same rules; the `profile` eye of the `Beams` sheet queues `… toggle`. A member whose group names no section has nothing to draw: the flag is held all the same, so it takes effect the moment the group names a section. |
| `model beam delete <id>` | Deletes an existing beam. Its nodes stay: a member never owns them. |
| `model beam tool [on\|off\|toggle]` | Prints or arms the beam tool; arming it puts the node tool down and opens the `Beams` sheet. |
| `model group` \| `model group list` | Prints every group, in id order, as `group 1 Default #FAFAFA, 3 beams, no section, no material` - the id, the name, the colour, the number of members, the section its members are made of (`section 2 (Pipe 20)` when they are made of one) and the material they are made of (`material 1 (S235)` when a group names one). |
| `model group add <name> [<color>]` | Creates a group. The name is **user-defined and unique**: a name another group already holds is not refused, a number is appended instead (`Walls`, `Walls 2`, `Walls 3`, …) and the line prints the name that was used - `group 2 added: Walls 2 #FAFAFA`. The colour is optional, alpha included (`#rrggbb` or `#rrggbbaa`), and defaults to RGBA `250/250/250/255`. An empty name, a name holding a double quote and an unreadable colour are refused. |
| `model group rename <id> <name>` | Renames a group, under the same uniqueness rule (`group 1 renamed to Walls 2`). Renaming a group to the name it already holds changes nothing: `group 1 is already named Default`. |
| `model group color <id> <color>` | Paints **every member of the group** with that colour - alpha included, so a translucent group paints its members translucent (a blended material in the 3D view) - one change, one undo entry: `group 1 recoloured #102030`. The colour a group already holds answers `group 1 is already painted #102030` and queues nothing. |
| `model group current [<id>]` | Prints the group a newly created member joins as the line that reproduces it (`model group current 1`), or makes `<id>` that group: `model group current 2`. The pick is **project** state - it is saved with the document - but it is **not** a change to the geometry, so the history never records it and `undo` never moves it. A group the model does not hold is refused, and picking the group that already is current queues nothing. The status bar's `Current Group` section and the id cell of the group table queue this same line. |
| `model group section <id> <section\|none>` | Makes the members of group `<id>` be made of a section, or of none: `group 1 section 2` / `group 1 section none`. It is one `UpdateGroup` - one undo entry - and a section can be shared by several groups. The group table's section combo queues this line, with `- None -` as its `none`. |
| `model group material <id> <material\|none>` | Makes the members of group `<id>` be made of a material, or of none: `group 1 material 2` / `group 1 material none`. One `UpdateGroup` - one undo entry - and a material several groups name is shared; a material a group names cannot be deleted. The group table's material combo queues this line, with `- None -` as its `none`. |
| `model group delete <id>` | Deletes a group that holds no member. The **last** group cannot go - a beam needs one to take its colour from - and neither can one that still holds members: move them first (`model beam group <id> <group>`). A section the group names is **not** deleted with it (see [`section delete`](#section)). |
| `model clean` | Runs the **geometry cleaner** over the model and applies what it finds, as one change. It answers `geometry is clean` while there is nothing to fix. |

- Every form that changes the model is **one entry on the undo history**: the command prints the change it made (`beam 3 added between node 1 and node 4 in group 1`) and [`undo`](#undo) reverts exactly that change, printing `undid …`. A change that touches several records - the nodes a beam needed, the beams a deleted node carried - is **one batch**, so it is still one line and one undo entry, and `undo` takes all of it back at once.
- **The geometry is kept clean after every change.** Every command that changes the model is followed by the *cleaner* (`src/command/clean.rs`), which applies four rules and repeats them until none of them has anything left to do - a pass can feed the next one, because a merge re-hangs members and can turn them into a duplicate or into a crossing:
  1. **two nodes on one point are one node** - the lower id keeps the point;
  2. **two members on the same pair of nodes are one member** - the ends are compared as a set, so `a -> b` and `b -> a` are the same member, and the lower beam id stays (`beam 3 deleted: it duplicates beam 1`);
  3. **a node that lies on a member is inserted into it** - the member is cut in two at the node, which is the rule [`model node add`](#model) and the middle snapping already use;
  4. **two members that cross get a node where they meet**, and both are cut there: `beams 1 and 2 cross: node 5 added at (2, 0, 0)`, then the two `beam … split into beams …` lines. A crossing is matched within the on-beam tolerance, never at an end (an end is a node that is already there), and never between parallel or collinear members - a collinear overlap is cut at the nodes it touches (3) and the shared piece then duplicates one of them (2).
  The fixes travel **in the same change** as the one that made them necessary, so one `undo` takes the action and its repairs back together. `model clean` runs the same cleaner by hand - after loading a project, say - and answers `geometry is clean` when there is nothing to do. A node no member uses, and a member's orientation, are never touched: they are not garbage.
- Coordinates are typed and printed in the **project length unit** (see [`units`](#units)); angles in the **project angle unit**. The model stores SI metres and radians, so in a project measured in `mm` the line `model node add 1000 0 0` creates the node one metre from the origin.
- `<id>` is the number `model node list` / `model beam list` / `model group list` prints. An id the model does not hold fails with `invalid value "9" - expected the id of an existing node` (or `… of an existing beam`, `… of an existing group`).
- **A beam always has one node at each end**, and the model enforces it: a beam never names a node that is not there, its two ends must differ, and deleting a node takes its beams with it. That is why a beam created from two points creates the nodes it needs.
- **A beam also always belongs to a group**, and the model enforces that too: every member names a group the model holds, and the group is what paints it. A fresh model holds one group, `Default`, painted RGB `250/250/250`, and one of the groups is the **current** one - the group `model beam add` puts a new member in. Removing the group that is current falls back to the default one, the last group can never be removed, and deleting a group that still holds members is refused, so no member is ever left without a colour.
- **A node created on a beam cuts it in two**: when a node lands strictly **inside** a member - on the line between its two ends, within a micrometre of it - the member is removed and two members take its place, its start to the new node and the new node to its end, in the same orientation. The change is one batch with the node itself, so it is one log line group and one undo entry: `node 5 added at (1, 0, 0)` followed by `beam 2 split into beams 6 and 7`, and `undo` puts the single member back. The middle snapping ([`snap middle`](#snap)) aims exactly at a member's middle for this reason: aiming at the middle and clicking gives two members of equal length, and it is the special case of [`model beam split`](#model) - half the member's length from its start. [`snap beam`](#snap) aims anywhere along the member and validates a distance instead. A node off the line, or at an end, leaves every member whole.
- **A node that lands on another node is merged with it**: one point always holds one node, and the **lower id** is the one that stays - the other node is deleted, its members are re-hung on the node that stays (a member that would join that node to itself is deleted with it), and the point is unchanged. The whole change is one batch, so `undo` puts the node and its members back exactly as they were. `model node add` at an occupied point is the same rule from the other side: it adds nothing and names the node that is already there.
- The **graphical move** of the 3D view (a click on a node of the selection, or on a selected beam - which grabs the member by its **middle**, marked on the ghost by the node snapping's ring while the gesture runs - or the context menu's `Move`, which picks the origin point first through the `Select Origin` crosshair) translates everything the selection moves by one vector and ends with the very line a user could type - [`model node move by <dx> <dy> <dz>`](#model) - so aiming with the pointer and typing the vector are one action and one history entry. Pressing `!`, `@` or `#` during the move chooses how the vector is displayed and read - `Dist`/`θ` polar, `ΔX`/`ΔY`/`ΔZ` relative, `X`/`Y`/`Z` absolute of the origin point - for the rest of the gesture, whatever snapping mode aims the pointer; a new move starts automatic. **A selected member is its two nodes**: its ends travel with the gesture exactly as if they had been picked, and a member grabbed by its middle moves as a whole. The move aims in one of three geometries, from the grabbed point: the free plane through it (`Dist`, `θ`), an existing node or a member's middle the object snapping captured (`ΔX`, `ΔY`, `ΔZ`), or one world axis under `snap ortho` (one field named `+ΔX`/`-ΔY`/…, the signed distance along that axis); a node or a member that travels with the gesture is never captured. Landing **on** another node merges the two, and landing **on** a member's middle inserts the node into that member, in the same change.
- A beam also carries an **orientation**: the angle between the horizontal and its local reference axis - a rotation about the member's own axis, measured positive from its start towards its end. Nothing consumes it yet; the sections will.
- **What the 3D view shows of a beam is view state**: `model beam line` and `model beam profile` hide or show its two drawings ([`beams`](#beams)) and return a view effect, never a model change - `undo` cannot touch them, the project document never carries them, and a member deleted and created again comes back drawn. Everything the model itself holds - the ends, the orientation and the group - stays project state and is on the undo history.
- A node carries its **position and nothing else**; a beam its ends, its orientation and its **group**. No per-node or per-beam colour: one display paints every marker (see [`nodes`](#nodes)), and a member takes the colour of its group (see [`model`](#model) and the group table of the [properties panel](#properties)).
- The **node tool** and the **beam tool** arm the *aiming*: while one is armed, the creation crosshair ([`cursor`](#cursor)) stands on the point the next click would use - the ground point (`z = 0`) under the pointer, a node under it while `snap node` is on, the middle of a member while `snap middle` is on, or a point along a member while `snap beam` is on - and the point is placed by `Enter` or a left click. The node tool places one node; the beam tool takes an end and then its pair, so a member is two placements, and each finished member **hands its far end to the next one** - members chain, so a run of members is a run of placements until `Esc` puts the tool down. A view exactly edge-on to the ground has no point to aim at, and the overlay previews the member being drawn.
- With [`snap grid on`](#snap) both tools land on the nearest node of the ground grid (its cell size is [`grid scale`](#grid)); with it off they use the exact point under the pointer. With [`snap node on`](#snap) the **beam tool** goes further and captures a node of the model - the one whose marker is within the snap radius of the pointer - so the end of the member is exactly where that node is and no duplicate node is created; the overlay marks that node with its ring from the moment the tool is armed, so an end shows where it will land before it is placed, and the pointer itself is carried onto the node while it is captured, so the click lands on it. The capture and the magnet are **off while the [crosshair](#cursor) has an axis locked**: the lock owns that coordinate, and a highlight must never promise an end the member cannot land on. With [`snap middle on`](#snap) **both tools** capture the **middle of the member** under the pointer within that same radius: the overlay marks it with a small triangle in the node hover colour, the pointer is carried onto it, and a node placed there cuts the member in two. With [`snap ortho on`](#snap) the member's far end is locked on the `X`, `Y` or `Z` axis through its first end, and the crosshair writes that direction in one field instead of the three coordinates.
- What the crosshair has locked also decides where the pointer can still aim: nothing locked is the ground plane, a locked `X` is the vertical plane `x = value` (so `y` and `z` follow the pointer and a node may leave the ground), a locked `Y` as well is the vertical line `(c, d, ·)` where only `z` moves, and three locks leave the pointer nothing. The locked values themselves are never re-snapped.
- **`Esc` puts the tool down**: the shortcut queues `model node tool off` or `model beam tool off`, so the console records it like any other action - it is not a hidden path into the state. With the beam tool it also **cancels the member the chain is drawing**: the first end handed on by the last member goes with the tool. It is inert while the UI owns the keyboard (a dialog, a popup or the console prompt), where `Esc` already means "close" or "release".
- Only **one tool is ever in hand**: arming one puts the other down, which the dispatcher applies. The
  `Nodes` and `Beams` frame icons queue the same two `… toggle` lines the default keys `N` and `B`
  queue (see [`shortcut`](#shortcut)), so a tool can be picked with either hand.
- Nodes, beams and groups are **project** state: they are not written to the live settings file. `file save` writes them in the project document ([`file`](#file)), and a fresh session starts with its one `Default` group and no geometry until a document is opened.
- GUI controls: the `Nodes` and `Beams` frames of the tool sidedock carry the two tools, the [properties panel](#properties) is where the nodes, the beams and the groups are listed, created, edited and deleted, the status bar names the **current group** and opens the list of the groups, and the context menu moves or deletes the selection (see the bindings table above). A value reaches the model when the gesture ends, so dragging one is one command and not one per frame. A colour is not a `Beams` frame control any more: a member's colour is its group's, so it is the swatch of the group table (`model group color`), while the marker colour stays the `Nodes` frame's swatch (`nodes color`).
- Right-clicking the 3D view while something is selected opens the **context menu**, whose items follow the selection: nodes → `Move` and `Delete`; beams → `Move`, `Delete` and `Orientation…`; both → `Move` and `Delete`. `Delete` queues the [`delete`](#delete) verb, which removes every selected object - **beams first**, one change each, so the cascade of a node deletion never names a beam that is already gone. The menu never opens over a panel, a dialog or the orientation gizmo, which answer their own right-clicks.
- While a tool is armed the **status bar** names it on its **left edge**: `Creating Node` or `Creating Beam` instead of `Select`. Beside it, the strip counts the selection (`3 nodes`, `2 beams`, or `5 multiple items` when both kinds are picked).

Effects: `Model { edit, label }` (one per change), `Tool(NodeTool)` / `BeamTool(BeamTool)` (`model node tool` / `model beam tool`), `BeamShown { beam, part, shown }` (`model beam line|profile`: which drawing of the member the 3D view shows), `Properties(PropertiesLayout)` (arming the beam tool opens the `Beams` sheet), `ArmMoveOrigin` (`model node move` with no node: the graphical move's origin pick), `OpenBeamOrientationDialog` (`model beam orientation` with no beam).

### `section`

```
section [list | properties <id> | dialog | variable | library | user
        | custom [<name>] | line <y1> <z1> <y2> <z2> | point <y> <z>
        | rectangle <y1> <z1> <y2> <z2>
        | circle center <y> <z> <radius> | circle diameter <y1> <z1> <y2> <z2>
        | circle 3points <y1> <z1> <y2> <z2> <y3> <z3>
        | arc 3points <y1> <z1> <y2> <z2> <y3> <z3>
        | arc start center end <y1> <z1> <y2> <z2> <y3> <z3>
        | arc start center angle <y1> <z1> <y2> <z2> <angle>
        | fillet <line1> <line2> <radius>
        | chamfer <line1> <line2> <distance>
        | close | discard | unsaved save|discard|cancel
        | tool <point|line|rectangle|circle|arc|fillet|select> [<method> | on|off|toggle]
        | axes [on|off|toggle]
        | select [point <id>…] [line <id>…] [circle <id>…] [add|remove|toggle] | select clear
        | move [by <dy> <dz>] | copy [by <dy> <dz>]
        | rotate [<cy> <cz> <angle>] | scale [<by> <bz> <factor>]
        | symmetry [<y1> <z1> <y2> <z2>] | offset [<distance>]
        | erase [point <id>…] [line <id>…] [circle <id>…]
        | move|rotate|scale|symmetry|copy|offset|erase off
        | center cog | zoom all
        | arc line <id> middle <y> <z> | arc line <id> center <y> <z>
        | add parametric <shape> <name> [<dimension>=<value> (mm) …] [group <id>]
        | rename <id> <name> | delete <id>]
```

| Form | Behaviour |
|---|---|
| `section` \| `section list` | Prints every section, in id order, as `section 1 Pipe 20 (pipe d=20 t=2) A 1.131 cm2, J 0.927 cm4, Iy 0.464 cm4, Iz 0.464 cm4, ky 0.5, kz 0.5 (exact)` - the id, the name, the profile that built it (its dimensions in millimetres) and the values measured from its outline - or `no sections in the model` while there is none. |
| `section properties <id>` | The same line for one section. |
| `section add parametric <shape> <name> [<dimension>=<value>…] [group <id>]` | Builds a profile, measures it, and - when the line names a group - makes that group's members of it, all in one change. The name is **user-defined and unique**: a name another section already holds gets a number appended (`IPE 200`, `IPE 200 2`, …) and the line prints the name that was used. The dimensions are the ones the family takes, typed in **millimetres** whatever the project length unit is. The profile families are `round` (`d`), `pipe` (`d`, `t`) and `rect` (`h`, `b`); the other families of the catalogue arrive as new tokens. The line answers `section 2 added: Bar (A 3.142 cm2, …)`. |
| `section rename <id> <name>` | Renames a section, under the same uniqueness rule: `section 1 renamed to IPE 220`. Renaming to the name it already holds changes nothing. |
| `section delete <id>` | Deletes a section **no group uses**; one a group is made of is refused (pick another section for that group first, `model group section <group> <section\|none>`). |
| `section dialog` | Opens the **Section** dialog: pick a shape, type its dimensions, read the live preview and the computed values, and `OK` queues the `section add parametric …` line above. The `+` row of the `Sections` sheet lists it in the section-method menu. |
| `section variable` \| `section library` | The two ways a section can be described whose tool has not landed yet - one profile interpolated between the two ends of a member and the commercial profile catalogue. The lines are **valid** and answer what they will open (`a variable section is not available yet - …`, with the reference); their tools arrive in later phases, so the menu never queues a command the console cannot explain. |
| `section user` | Opens the **User library** dialog: the profiles saved in the user's `sections/` folder, one row each - the name, its profile (`custom`, `round d=20`, …) and two buttons, `Add` (queues `section user add "<name>"`) and `Delete` (queues `section user delete "<name>"`) - above `Save draft` (`section user save`, enabled while a custom-section draft is open) and `Close`. It is the `User library` item of the method menu; opening it re-reads the folder and reports a file that no longer reads. `Esc`, a click on the backdrop and every row act close it. |
| `section user list` | Prints the library, one `user section: <name> (<profile>)` line per entry (`user section: IPE 200 (custom)`, `user section: Bar (round d=20)`), or `no user section in the library` while it is empty. |
| `section user save [<name>]` | Saves the open custom-section draft into the **user section library**: outline, tessellation and construction curves together - the same record `section save` stores, written to `user_settings/sections/<slug>.toml` instead of the model. An entry of the same name is **replaced** (`user section "Bar" replaced: <path>`; a new one prints `saved`). Takes the draft's name unless the line names one. Never a model change: no undo entry, the project stays clean. Refused without a draft (`no custom section is open …`) and for a blank or quoted name. |
| `section user add <name> [group <id>]` | Adds a library entry to the project: a section under a fresh id and the name made unique in the model (`Bar` becomes `Bar 2` while the project holds one), its outline, mesh and construction curves restored through the project document's own reader - the mesh is checked against the outline. When the line names a group (`group <id>`), that group's members are made of it in the same change: one `Batch`, one undo entry, the project marked dirty. A name the library does not hold is refused (`invalid value … - expected the name of a section in the user library`). |
| `section user delete <name>` | Removes an entry from the user library (`user section "<name>" deleted`). Refused for a name the library does not hold. |
| `section user export <id>` | Stores a section of the **model** in the user library under the name it carries - a parametric profile as well as a drawn one - replacing an entry of that name. |
| `section custom` | Opens the **Custom section** dialog: one name field, `OK` and `Cancel`, and `Enter` in the field is `OK`. `OK` queues the named form below, so the console records the creation like any other line. A name the line cannot carry - blank, or holding a double quote - changes nothing: the dialog stays open and the status bar warns (`The section needs a name`, `A section name cannot contain a double quote`). This is the `Custom` item of the section-method menu, and the `New Custom` button of the tool sidedock's `Sections` tab queues it too. |
| `section custom <name>` | Starts the **custom-section editor**: a fresh draft named `<name>` opens as a tab of the 3D view, titled with it, and is focused. The name is made unique in the model exactly like a parametric profile's (`Bar` becomes `Bar 2` while it is taken) and the line prints the name that was used. A draft already open is **replaced**; the log names the draft it discarded. The draft is not a model record until `section save`, but **every edit of it is on the undo history** (`undo`/`redo` step through the lines, points, circles, corners, moves, deletions, `Center on CoG` and the mesh edits of the draft itself); opening another draft forgets the edits of the one it discarded. |
| `section line <y1> <z1> <y2> <z2>` | Appends one straight **line** to the open custom-section draft: the two points of the beam's local **Y–Z plane** in **millimetres**. Its two ends resolve to **points of the draft** - the line starts and ends at a point, and a point the draft already holds within a nanometre is reused, so two lines that meet share one point rather than a pair of values a hair apart. The draft's **intersections are resolved** in the same edit, for straight lines and the arcs of fillets alike: a line that **crosses** another line or an arc gets a **point** at the crossing and both edges are split in two there (`lines cross at (50, 0): point added, both lines split`); a line whose end lands on another line or an arc splits it (a T-junction), and a line drawn over a point the draft already holds - or over the end of another line - is cut at that point (`line split at (25, 0)`). A line or arc that crosses a **circle** is cut at its circumference (`circle crossed at (30, 50): point added, line split`), and the circle itself is **cut into arc edges** between the points on its circumference (`circle cut into 2 arcs`): a line crossing a circle twice leaves two arcs a click, a box or a lasso picks - its centre point goes when nothing else uses it; two circles that cross cut each other into arcs the same way (`circles cross at (…) and (…): points added, both circles cut into arcs`). A circle a single crossing or a touch meets stays whole. A tangent touch, two arcs on one circle and parallel or collinear lines cross nothing. It is the line the editor's line tool queues, so a click, a typed coordinate and a hand-typed line are one action: `section line (0, 0) -> (100, 0) added`. A line of no length and a coordinate that is not a number are refused. Without a draft open it answers how to start one (`section custom`). |
| `section close` | Adds the line that **closes the drawn contour**: it joins the two **open ends** of the chain the last drawn line belongs to - the points that meet **one** line. The walk follows the chain itself, not the drawing order: from each end of the last line it goes on along the one other line meeting each point, while every point on the way meets two lines. So a line deleted from a closed contour is put back between the two points it left open, whichever line of the chain it was. The closing line runs from the open end the last line's end leads to back to the one its start leads to - the direction a chain drawn in order closes in. A contour that is closed already answers `the contour is already closed` and adds nothing; nothing drawn, a single line or a junction answers `nothing to close`. The line prints the line it added and resolves the draft's intersections exactly like `section line`. It is the `Close contour` item of the canvas' right-click menu (offered while nothing is picked). |
| `section point <y> <z>` | Places one **point** of the open custom-section draft at `y` and `z` **millimetres**. A point is a first-class citizen of the draft - every line starts and ends at one - so the node tool places one point per click and this line places the same point when it is typed; the console prints the canonical command (`section point 10 5`). A place the draft already holds is **reused** (the line is idempotent), and a point no line uses yet is ringed by the canvas as open. A point placed **on a line or a fillet arc** - within a micrometre of it and away from both ends - **splits that edge in two** with the new point in the middle (`line split at (50, 0)`): the point is a corner of the outline, not a value lying beside it, and an arc cut in two stays two arcs on its own circle. A point that is a circle's centre and no edge's vertex splits nothing; a **second** point on a circle's circumference cuts the circle into arc edges between the two (`circle cut into 2 arcs`), while one point alone leaves it whole. It is one entry on the undo history, like every draft edit (`section select`, `section tool`, `section axes` and `section mesh show` are view state and are not). Without a draft open it answers how to start one (`section custom`). |
| `section select [point <id>…] [line <id>…] [circle <id>…] [add\|remove\|toggle]` | Prints or changes what is picked **in the custom-section draft** - the 2D twin of [`select`](#select). The ids are **1-based** and come in groups: `point 1 2` names points, `line 3` lines, `circle 2` a circle (a whole circle, picked on its circumference - its centre point is a point of its own), and the groups may be mixed in one line. A form with no mode **replaces** the pick, `add` adds to it, `remove` takes from it and `toggle` flips each id; the line prints its result in canonical form, the points first, then the lines, then the circles (`section select point 1 3 line 2 circle 1`). A bare `section select` prints what is picked. It is the line every click, box and lasso of the canvas queues, so the pointer and the console mean the same thing. |
| `section select clear` | Empties the pick of the custom-section draft and prints `section select clear`. An empty box on the canvas queues it too, and so does `Esc` in the editor's selection mode with a pick - the twin of the 3D view's `select clear`. |
| `section construction [on\|off\|toggle\|cancel]` | Marks the **picked lines** (straight or arc edges) **and circles** of the open custom-section draft as **construction** objects - guides that guide the tessellation without being part of the contour - or turns them back into contour objects. The pick is the one `section select` names; the picked points are ignored. With no action the line **toggles the pick as a group**: when every picked line and circle is a construction object they all become contour objects, otherwise they all become construction objects; `on` and `off` set the state outright. The line prints the state that came of it (`section construction on` / `section construction off`), like `section axes`; a pick already holding that state reports it and records nothing. It is one draft undo entry, and the tessellation already shown is rebuilt with the new constraint set. It is the line the construction toggle that closes the `Geometry` frame's tool row queues (`section construction toggle`). With **no line or circle picked** the action parks in its *select items* step, like a modifier: an empty draft is refused (`! the section draft is empty - draw a point or a line first`), and a draft holding geometry prints `select the lines or circles to toggle` (or `… to make construction` / `… to make contour`) while the canvas asks `Select items` until `Enter` confirms the pick - the line then runs again on the pick. `cancel` puts that step down - the line `Esc` queues. Without a draft open the line answers how to start one. |
| `section move by <dy> <dz>` | Translates the **picked** points of the draft by one offset in **millimetres**: the picked points, **both ends of every picked line** and the **centre of every picked circle**, so a line picked on its own moves as if its two points had been picked and a picked circle moves with its centre (its radius kept) - the 2D twin of `model node move by`. An **arc edge** follows its own ends: both ends carried by the same move take the arc's centre along, and an arc whose **one** end moved is **refitted through its old midpoint** - the circle through the moved end, the end that stayed and the point half way along the old arc - so the edge stays an arc, the moved end lands exactly where the move aimed it and a circle cut into arcs refits each piece about its own midpoint (three points in line straighten the edge into its chord). The move stays in the section plane by construction: there is no `X`. It prints `1 point moved by (10, 0)` or `3 points moved by (10, 0)`; a zero offset and an empty pick are refused. A move resolves the draft's intersections afterwards like `section line`: dragging a line across another gets a point at the crossing and splits both, and a point dragged onto a line splits it - the console prints `line split at (…)`, `lines cross at (…): point added, both lines split`, `circle crossed at (…): point added, line split` or `circle cut into 2 arcs` (a moved edge crossing a circle is cut at its circumference, and a circle two points of the outline now sit on is cut into arcs), and the pick is dropped when a split renumbers the lines. It is the line the canvas' drag queues when a point or a line is dragged. Pressing `!`, `@` or `#` during the move chooses how the vector is shown and read - `Dist`/`θ` polar, `ΔY`/`ΔZ` relative, `Y`/`Z` absolute of the origin point - for the rest of the gesture, whatever snapping mode aims the pointer; a new move starts automatic. |
| `section move` | Arms the **graphical move** of the draft's selection: the crosshair asks `Select Origin` with the live `Y`/`Z` fields and every enabled snap captures a point; once that point is taken the move block asks for the displacement exactly as a move on one point or line - ending as one `section move by` line. An **empty draft** is refused (`the section draft is empty - draw a point or a line first`); with one object drawn and nothing picked the bare line prints `select the items to move` and the canvas asks `Select items` until `Enter` confirms the pick - one object per click, `Shift` to take one out, or several with the box or the lasso. |
| `section rotate [<cy> <cz> <angle> \| off]` | Turns the **picked** geometry of the open custom-section draft about the centre `(cy, cz)` - in **millimetres** - by `angle` **degrees**, positive counter-clockwise, or arms the **rotate gesture**. What turns is the move's own set - the picked points, **both ends of every picked line** and the **centre of every picked circle** - and an **arc edge** turns rigidly when both its ends turn (its centre, radius and turn with it) while one end alone is refitted through its old midpoint; a **circle** centred on a picked point (or picked on its circumference) turns about the centre with its radius kept. The draft's intersections are resolved afterwards, like every outline edit, and the edit is one undo entry. Without arguments the line arms the gesture: with nothing picked it prints `select the items to rotate` and the canvas asks `Select items` until `Enter` confirms the pick; then the crosshair asks `Select Center` (`Y`/`Z` fields, every snap) and the `Angle` field follows - the signed sweep in degrees from the ray *centre to the first picked point* to the ray through the crosshair, wrapped to (−180°, 180°] - with a ghost of the turned geometry, ending as the canonical `section rotate …` line (`section rotate 10 -5 90`). `off` puts the gesture in hand down, the line `Esc` queues. An angle of zero or of a whole turn, an unreadable angle and an **empty draft** are refused (`the section draft is empty - draw a point or a line first`); the valued form needs a pick (`nothing is selected in the section draft - click a point, a line or a circle first`); without a draft the line answers how to start one. It is the `Rotate` icon of the `Geometry` frame's second row. |
| `section scale [<by> <bz> <factor> \| off]` | **Scales** the picked geometry of the open draft about the base point `(by, bz)` - in **millimetres** - by `factor`, a dimensionless number greater than zero and other than one, or arms the **scale gesture**. A uniform scaling of the picked points, both ends of every picked line and the centre of every picked circle: an arc edge and a circle centred on a scaled point (or picked on its circumference) take the factor on the radius they carry (a circle keeps its centre where the scaling puts it), and an arc edge on another circle that shared a scaled end is refitted through its old midpoint. Splits, undo and the canonical outcome line (`section scale 0 0 0.5`) are the rotate's. Without arguments the canvas asks `Select items` while nothing is picked (`select the items to scale`) and `Enter` confirms the pick; then it asks `Select Base` (`Y`/`Z` fields, every snap) and reads the `Factor` field off the crosshair - the distance from the base relative to the furthest picked point, so the selection reads `1.0` where it stood - with a ghost of the scaled geometry. `off` puts the gesture down. A factor of zero or less, a factor of one and an **empty draft** are refused; the valued form needs a pick. It is the `Scale` icon of the `Geometry` frame's second row. |
| `section symmetry [<y1> <z1> <y2> <z2> \| off]` | Adds a **mirrored copy** of the picked geometry across the axis through the two points - in **millimetres** - or arms the **symmetry gesture**. The picked points, the picked lines (both ends of each) and the picked circles (with their centres) are copied with their reflection across the axis: an arc edge keeps its radius with its turn **reversed**, a circle centred on a copied point (or picked on its circumference) keeps its radius, and the originals stay where they are. Two coinciding points name no axis and are refused, as is an empty pick; the copy is one undo entry and resolves intersections like every outline edit. Without arguments the canvas asks `Select items` while nothing is picked (`select the items to mirror`, `Enter` confirming the pick); then it asks `Select 1st axis point` and `Select 2nd axis point` (`Y`/`Z` fields, every snap), drawing a **dashed ghost axis** from the first point to the crosshair and the ghost of the mirrored copy across it, ending as `section symmetry <y1> <z1> <y2> <z2>`. `off` puts the gesture down. An **empty draft** is refused; the valued form needs a pick. It is the `Symmetry` icon of the `Geometry` frame's second row. |
| `section copy [by <dy> <dz> \| off]` | Adds a **translated copy** of the picked geometry at the offset - in **millimetres** - or arms the **copy gesture**. It mirrors `section move by`: the picked points, the picked lines (both ends of each) and the picked circles (with their centres) are copied with the offset, an arc edge keeping its circle translated and a circle centred on a copied point (or picked on its circumference) keeping its radius, and the originals stay where they are; a picked point no picked line names is copied as a point of its own. A zero offset and an empty pick are refused; the copy is one undo entry and resolves intersections like every outline edit. Without arguments the line arms the gesture of `section move` - `Select items` first while nothing is picked (`select the items to copy`, `Enter` confirming the pick), then `Select Origin`, then `Dist`/`θ`, `ΔY`/`ΔZ` or the ortho axis - with a **ghost of the copy** instead of the moved geometry, landing as the canonical `section copy by <dy> <dz>` line. `off` puts the gesture down. An **empty draft** is refused; the valued form needs a pick. It is the `Copy` icon of the `Geometry` frame's second row. |
| `section offset [<distance> \| off]` | Adds an **offset copy** of the picked geometry at the signed distance - in **millimetres** - or arms the **offset gesture**. The distance is the perpendicular distance between each new edge and the edge it was made from, and its sign names the side: **positive is the outer side**, **negative the inner one** - the inside of the closed angle two picked lines form (the inside of a closed contour), or the inside of a circle. The picked lines are read as **chains** (an open chain closed by the chord from its last point to its first, or a closed contour): every line moves perpendicular to itself and a corner of two lines moves to where their two offset curves cross, so an L offsets to a smaller (or larger) L of the same corner shape; an **arc edge** offsets to the concentric arc of its own sweep (its radius grows by the distance on the outer side, shrinks by it on the inner one, so a fillet stays tangent to the lines it rounds); a **circle** centred on a picked point (or picked on its circumference) is copied at `radius + distance`, concentric, its outside positive. A chain that encloses no area at all (a single line, a straight run) has no inner side: its positive side is the **left** of the line's start→end direction. A picked point that is neither on a picked line nor a circle's centre is ignored; the originals stay where they are and the copy is one undo entry that resolves intersections like every outline edit. Without arguments the line **arms the offset gesture**: with nothing picked it prints `select the items to offset` and the canvas asks `Select items` until `Enter` confirms the pick (`select the offset distance` with one); then the `Dist` field follows the crosshair - the signed distance from the **nearest** picked line, arc edge or circle, negative on the inner side - with a ghost of the copy, ending as the canonical `section offset <distance>` line. `off` puts the gesture down, the line `Esc` queues. A zero distance, an unreadable distance, a form with two values and an empty pick are refused (`nothing is selected in the section draft - click a point, a line or a circle first`), an **empty draft** too (`the section draft is empty - draw a point or a line first`); the geometry itself is checked as the copy is made, and the console prints the refusal (`nothing to offset - pick a line, an arc or a circle`, `the picked lines branch - pick a chain or a closed contour`, `the offset is too large for the picked geometry - it would collapse an edge`, `the offset curves no longer meet at a corner - the distance is too large for it`), touching nothing. Without a draft the line answers how to start one. It is the `Offset` icon of the `Geometry` frame's second row. |
| `section erase [point <id>…] [line <id>…] [circle <id>…] \| off` | Removes items of the open custom-section draft (`Effect::SectionRemove`, the effect `delete` produces with the editor in front), or arms the **erase gesture**. With something picked the bare line removes the pick at once and prints the removal `delete` prints (`1 point removed`, `2 points and 1 line removed`). With nothing picked it asks for the items first: it prints `select the items to erase`, the canvas keeps its pick mode with the prompt `Select items` (click / `Shift`-click / box / lasso, a click on a picked object taking it out again), and `Enter` confirms the pick - which the canvas then removes with `delete`; `Esc` queues `section erase off`. The explicit form removes the named items, the ids **1-based** like every other id of a `section` line. A removed point takes the lines through it and the circles centred on it. An id the draft does not hold, an id with no `point`/`line`/`circle` in front of it, an **empty draft** and a form without a draft open are refused. It is the `Delete` icon of the `Geometry` frame's second row. |
| `section arc line <id> middle <y> <z>` | Moves the **middle handle** of an arc edge - the diamond drawn at the point half way along the arc - to `(y, z)` in **millimetres**: the edge becomes the arc through its two **ends** and that point (the circle of the three points, turned so the point lies on the arc), and the ends stay exactly where they are. When the three points lie on one line (or `(y, z)` is one of the ends) no circle passes through them and the edge becomes its straight chord. `<id>` is the **1-based** id of the arc edge (a straight line is refused: `! the number of an arc edge in the draft - a straight line has no middle or centre`); an id the draft does not hold and a coordinate that is not a number are refused, and without a draft the line answers how to start one. The outcome is the canonical line (`section arc line 3 middle 50 90`) and one undo entry, splits included: the refitted arc resolves the draft's intersections like every outline edit. The canvas' handle drag queues exactly this line, and the handle is then redrawn at the new arc's true middle. |
| `section arc line <id> center <y> <z>` | Moves the **centre handle** of an arc edge - the cross at the centre of the circle it runs on - to `(y, z)` in **millimetres**: the **whole circle translates** by the offset, every arc edge on it (`same_circle`) keeping its radius and turn, every point on its circumference moving with it - the cut points and the ends of the lines that meet them, so a cut circle moves as one circle and a fillet with its two tangent points - and an arc on **another** circle that shared a moved point is refitted through its old midpoint. The same refusals, canonical line (`section arc line 3 center 60 50`) and one undo entry apply; moving the centre onto itself changes nothing. The handles of an arc edge are **derived** from the arc (`DraftArc`), not points of the draft: nothing of them is stored, and a `snap node` capture takes either handle like a draft point. |
| `section arc 3points <y1> <z1> <y2> <z2> <y3> <z3>` | Appends an **arc edge** to the open custom-section draft: the arc from `(y1, z1)` to `(y3, z3)` **through** `(y2, z2)`, in **millimetres** - the circle of the three points, turned the way that puts the middle point on the arc (`section arc (100, 0) -> (-100, 0) R 100 added`). The middle point is a point *on* the arc and **not** a point of the draft: the edge has only its two ends, which become points of the draft (reused when they are already there); the circle's centre is not a point either - it is the arc's centre handle. Three points on one line (or two coinciding) are refused. Like every outline edit the new arc resolves the draft's intersections afterwards, so a point already on it cuts it into arcs and an edge it crosses is split at the crossing; the outcome is one undo entry. It is the line the `3 points` method of the arc tool queues. |
| `section arc start center end <sy> <sz> <cy> <cz> <ey> <ez>` | Appends an arc edge by its **start**, the **centre** of its circle and an **end** pick, in **millimetres**: the radius is `\|start - centre\|`, the end point is the end pick **projected onto the circle along its ray** from the centre, and the arc sweeps **counter-clockwise** from the start ray to that end ray (`section arc (100, 0) -> (0, 100) R 100 added`). A start or an end on the centre, or an end pick on the start's ray (a zero sweep), is refused. The line carries the pick as it was clicked or typed; the command projects it. It is the line the `Start, center, end` method of the arc tool queues. |
| `section arc start center angle <sy> <sz> <cy> <cz> <angle>` | Appends an arc edge by its **start**, the **centre** and the swept **angle** in **degrees**: the radius is `\|start - centre\|`, the end point is the start turned about the centre by `angle` - positive counter-clockwise, negative clockwise - and a sweep of `0` or of a whole turn or more either way is refused (`section arc (100, 0) -> (0, -100) R 100 added` for `-90`). It is the line the `Start, center, angle` method of the arc tool queues, with the angle the `Angle` field shows (the live counter-clockwise sweep from the start ray to the crosshair) or the user typed. |
| `section center cog` | Translates the **whole** custom-section draft so the centroid (CoG) of its closed contour - the point `Section Properties` prints as `CoG y`/`CoG z` - lands on the origin of the section plane, **without turning anything**: every point, every arc edge's centre and every circle's centre travel by the same offset, so the shape, its area, its moments and the direction of its principal axes are unchanged and the centroid reads `0.00 mm` afterwards. The tessellation's density sites and forced vertices travel with the material, so a mesh already shown stays registered on the outline. The line echoes `section center cog` and the dispatcher prints the offset (`centred on its centroid - moved by (33.333, 33.333)`, in millimetres), or `the section is already centred on its centroid`; a draft that encloses no area is refused (`! the section draft encloses no area - close a contour first`), and without a draft open the line answers how to start one. It is the `Center on CoG` icon of the `Geometry` frame's second row and the `Center on CoG` item of the canvas' right-click menu. |
| `section zoom all` | Fits the custom-section editor's **view** to everything the open draft draws: the canvas is centred on the bounding box of the draft's points, edges - an arc edge's sweep checked against the cardinal points of its circle - and circles (construction objects too, they are drawn as well) and zoomed so the box fills the pane with a margin on every side; the plane keeps the roll it has. The line echoes `section zoom all` and the dispatcher prints what came of it (`fitted the section view - zoom 12.34 pt/mm, centred on (50, 25)`, in the section's millimetres), or why it could not fit (`! the section view is not shown - bring its tab to the front` while the editor is behind the 3D view; the command itself refuses an empty draft with `! the section draft is empty - draw a point or a line first` and a missing draft by how to start one). It is a **view** action: nothing of the draft changes and nothing is recorded on the undo history. It is the `Zoom All` item of the canvas' right-click menu and the canvas' double click of the middle mouse button. |
| `section tool <point\|line\|rectangle\|circle\|arc\|fillet\|mesh\|select> [on\|off\|toggle]` | The **drawing tool in hand** of the custom-section editor: `point` places a point per click on the snap targets (`snap node`, `snap middle`, `snap beam`, `snap grid` - a point of the draft, a line's middle, a point along a line or circle), `line` draws a line between two points, `rectangle` draws a **rectangle** from two opposite corners (one `section rectangle …` line), `circle` draws a **circle** (in one of the three methods below), `arc` draws an **arc edge** (in one of the three methods below), `fillet` rounds a corner off - an arc (a fillet) or a straight cut (a chamfer), in the three steps below - and `mesh` refines or adds a node of the tessellation (the two methods below). The first tool is **`point`**, never `node`: a node belongs to the 3D view, the draft's points to the section editor. `select` is the editor's **selection mode**: `section tool select` puts the creation tool down (`on` is accepted and means the same) - it is the line the cursor icon of the `Geometry` frame queues. Naming a tool without an action prints its state, `on` arms it, `off` puts it down and `toggle` flips it (`section tool point on`). One creation tool is ever in the hand, so arming one puts the other down; **every tool down is the editor's selection mode**, where the pointer picks, boxes and moves. Arming a creation tool **clears the pick** - a tool draws new geometry without a selection, and the fillet has already taken two picked lines that share a point as its own corner - while putting the tools down (`section tool select`) leaves the pick where it is. `Esc` queues the `… off` form of the tool in hand, so the console records the escape like any other action. The icon-only buttons of the tool sidedock's `Sections` tab ▸ `Geometry` frame queue these lines - the **construction** toggle that closes the row is the separate action `section construction` - and the mesh tool stays a console verb (`section tool mesh refine|node`) - the `Tessellation` frame holds no mesh-tool button. |
| `section tool circle [center\|diameter\|3points]` | The circle tool and its **construction method**: `center` is centre then radius, `diameter` takes two opposite points and `3points` takes three points the circle runs through. A method word arms the tool with it and never toggles it off - the `Circle` icon's menu queues these three lines; `on` and `toggle` keep the method the tool holds, `off` puts the tool down, and the bare form prints `section tool circle <method>` (or `section tool circle off` while it is down). Changing the method drops the circle in hand. |
| `section tool arc [3points\|start-center-end\|start-center-angle]` | The arc tool and its **construction method**: `3points` takes three points the arc runs through (its start, a point on the arc, its end) and is the default; `start-center-end` takes the start, the centre of the circle and an end pick, projected onto the circle along its ray, the arc sweeping counter-clockwise from the start to it; `start-center-angle` takes the start, the centre and the included angle in degrees (positive counter-clockwise, negative clockwise), read live in the `Angle` field from the crosshair's sweep about the centre or typed. A method word arms the tool with it and never toggles it off - the `Arc` icon's menu queues these three lines; `on` and `toggle` keep the method the tool holds, `off` puts the tool down, and the bare form prints `section tool arc <method>` (or `section tool arc off` while it is down). Changing the method drops the arc in hand. |
| `section tool fillet [fillet\|chamfer]` | The fillet tool and the **corner** it rounds off: `fillet` is an arc tangent to both lines, `chamfer` a straight cut. A corner word arms the tool with it and never toggles it off - the `Fillet` icon's menu queues these two lines; `on` and `toggle` keep the corner the tool holds, `off` puts the tool down, and the bare form prints `section tool fillet <corner>` (or `section tool fillet off` while it is down). Changing the corner drops the corner in hand; arming the tool on two selected lines that share a point takes them as the corner and starts at the size. |
| `section tool mesh [refine\|node]` | The **mesh tool** of the custom-section editor and what it does: `refine` increases the density at the mesh node nearest the click (`section mesh refine node <y> <z>`), `node` adds a node and its density site inside the material (`section mesh add node <y> <z>`). A method word arms the tool with it and never toggles it off - the two lines are typed in the console, the `Tessellation` frame holding no mesh-tool button; `on` and `toggle` keep the method the tool holds, `off` puts it down, and the bare form prints `section tool mesh <method>` (or `section tool mesh off` while it is down). `Esc` queues `section tool mesh off`. The tool stands in the section plane with `snap grid`; `refine` snaps its crosshair to the nearest mesh node. |
| `section fillet <line1> <line2> <radius>` | Rounds the **corner** two straight lines of the open custom-section draft make off with an **arc** of `radius` **millimetres**, tangent to both. The lines are **1-based** line ids (like `section select line <id>`) and have to share a **point** of the draft - the corner; a pair without a common point, a line that is not straight, a collinear pair and a radius that does not fit between the corner and the far ends of both lines are refused by the draft (`! the two lines do not meet at a common point - there is no corner to round`, `! only straight lines can be filleted or chamfered`, `! the radius or distance is too large for these two lines`) and leave the draft untouched. When the arc fits, the two lines end at their **tangent points** (20 mm from the corner for a 20 mm radius of a right angle), the **old corner point is deleted** (when no other line or circle uses it) and the arc joins the tangent points as a new edge with its own centre, radius and turn - the contour, its highlight and `Section Properties` follow it exactly. The shortened lines and the new arc resolve the draft's intersections afterwards, like every outline edit: a fillet arc splits like a straight line - a point placed on it cuts it, a crossing splits it into two arcs on its circle, and a circle it crosses cuts it at the circumference. Prints `section fillet 1 2 10 added`. It is the line the canvas' fillet gesture queues when its `Radius` field validates. |
| `section chamfer <line1> <line2> <distance>` | The same corner cut **straight**: the two lines end `distance` **millimetres** from the corner along each line and a straight edge joins the two points (`section chamfer 1 2 10 added`). The checks, the deleted corner point, the intersection resolution and the gesture are the fillet's; only the edge that replaces the corner differs. |
| `section rectangle <y1> <z1> <y2> <z2>` | Appends one **rectangle** to the open custom-section draft from two **opposite corners**, in **millimetres**: **four straight edges** joining its four corners, and each corner becomes a **point of the draft** (reused when the draft already holds it, like any line's ends). The two corners are normalised into the low corner `(min y, min z)` and the high one `(max y, max z)` whichever order they are typed in, and the line prints the rectangle that way (`section rectangle (0, 0) -> (100, 50) added`); two corners on one `Y` or one `Z` (a zero width or height) are refused (`! two opposite corners with a different y and a different z`). The rectangle is **one undo entry** and one outline edit: the editor resolves the draft's intersections afterwards, so a side crossing another edge is split there and the crossing becomes a point of the draft (the other edge splits too), and an existing point on a side cuts that side. It is the line the canvas' rectangle tool queues; without a draft open the line answers how to start one. |
| `section circle center <y> <z> <radius>` | Appends one **circle** to the open custom-section draft: centre at `y`/`z`, radius `radius`, all in **millimetres**. The centre becomes a **point of the draft** (reused when one is already there), so it snaps under `snap node` and moves the circle with it; the circle is a closed loop of its own - two half-turn arcs - so it highlights, measures and finishes like any closed contour. A circle also **cuts the outline it is drawn across**: every line or arc crossing its circumference is split there (`circle crossed at (…): point added, line split`), and a circle that holds two points or more - the crossings of the edges through it, or points placed on it - is **cut into arc edges** between them (`circle cut into 2 arcs`: a circle crossed twice is two selectable arcs, and its centre point goes when nothing else uses it); a circle that crosses another cuts both into arcs (`circles cross at (…) and (…): points added, both circles cut into arcs`). Prints `section circle (10, 20) R 5 added`, followed by whatever splits it made. A radius that is not greater than zero is refused; without a draft open the line answers how to start one. It is the line the circle tool queues when the centre and the radius click or `Radius` field validate. |
| `section circle diameter <y1> <z1> <y2> <z2>` | Appends the circle whose **diameter** runs from `(y1, z1)` to `(y2, z2)` in millimetres: the centre is the midpoint and the radius half the distance (`section circle (50, 0) R 50 added`). Two identical points are refused. |
| `section circle 3points <y1> <z1> <y2> <z2> <y3> <z3>` | Appends the circle **through three points** in millimetres - their circumcircle (`section circle (50, 50) R 70.710678 added`). Three points on one line (or two that coincide) are refused. |
| `section radius circle <id> [<radius>]` | Changes the **radius of a circle** of the open custom-section draft, or arms the radius edit of it. `<id>` is **1-based** in the circles' creation order and `<radius>` is in **millimetres**: `section radius circle 1 30` gives the first circle a 30 mm radius, its centre staying where it is. Without `<radius>` the line **arms the radius edit**: the canvas puts a `Radius` field beside the crosshair, live as the distance from the circle's centre to the pointer, with a ghost circle at that radius - a typed number owns the field (`Enter`, or `,`/`Tab` after a typed number, sets it) and a click sets the radius at the crosshair; the edit ends as the `section radius circle <id> <radius>` line the user could have typed. It is the line the `Radius` item of the canvas' right-click menu queues when the click landed on the circle or on its centre. The radius edit puts the creation tool in hand down and leaves the selection mode; `Esc` puts it down through `section radius off`, and any outline edit drops it. A circle the draft does not hold, a radius of zero or less and a radius that is not a number are refused (`! the number of an object the draft holds, from 1`, `! a radius greater than zero`). The outcome line is the canonical form (`section radius circle 1 30`) and one undo entry takes the old radius back, splits included. The edit resolves the draft's intersections afterwards: the new circumference cuts every line, arc or circle it now crosses (`circle crossed at (…): point added, line split`, `circle cut into 2 arcs`, `circles cross at (…) and (…): points added, both circles cut into arcs`). |
| `section radius line <id> [<radius>]` | Changes the **radius of an arc edge** of the open custom-section draft: the edge `line <id>` (1-based, like every line id) has to be an arc - a **fillet** or a **circle segment** cut out of a circle. A straight line and an id the draft does not hold are refused by the command (`! the number of an arc edge in the draft - a straight line has no radius`); a line that is no arc edge is refused by the draft (`! the line is not an arc - only a circle or an arc edge has a radius`). Two shapes, two constructions, **both keeping the start and end angles of the arc**: a fillet between two straight lines (one straight line ends at each of its ends, meeting at the corner the arc rounds off) is **re-cut at its corner** - both ends move along their lines to the new **tangent points** and the arc takes the new centre, radius and turn, so the lines stay on their lines and the fillet stays tangent to both (`section radius line 5 10` gives the fifth line's fillet a 10 mm radius), and a radius too large for the two lines is refused by the draft (`! the radius is too large for the two lines of the fillet`) and leaves the draft untouched; **any other arc edge** runs on a circle of its own: the **circle** takes the new radius - every arc edge on it (the other pieces of a cut circle) takes it too, and every point on it moves along its ray from the centre by the same factor, so every arc keeps its start and end angles and no arc is left with an end off its circle (a line that ended there follows the point; an arc on **another** circle that shared a moved point is **refitted through its old midpoint**, the rule a single moved end of an arc follows). Without `<radius>` the line arms the radius edit, whose `Radius` field reads the distance from the fillet's corner (the circle's centre for a segment) to the crosshair and ends as `section radius line <id> <radius>`; the `Radius` item of the canvas' right-click menu queues it when the click landed on the arc. The edit resolves the draft's intersections afterwards like every outline edit, and is one undo entry (splits included). |
| `section radius off` | Puts the **radius edit** down: the `Radius` field and its ghost leave the canvas and the editor is back in its selection mode. It prints `section radius off`; nothing is armed when none was. It is the line `Esc` queues while a radius edit is in hand (the status bar reads `Editing Radius`). |
| `section axes [on\|off\|toggle]` | The **section axes gizmo** of the custom-section editor: a local gizmo at the centroid of the closed contour, its two arrows along the principal axes of the section (`u`, the axis of `Iu >= Iv`, in the gizmo's red; `v` in its green), each lettered `u`/`v` just past its arrow tip in its own colour. Naming it without an action prints its state (`section axes on`/`section axes off`), `on` shows it, `off` hides it and `toggle` flips it. It is a read-out of the properties the `Section Properties` frame lists, so **any edit of the draft puts it away** (`section line`, `section point`, `section close`, `section move by`); this line arms it again. The axes button of the `Section Properties` frame queues the `toggle` form. Without a draft open the line answers how to start one. |
| `section mesh size <mm>` | Sets the **global target edge length** of the tessellation of the open custom-section draft, in **millimetres**, at least `0.1`. The tessellation of the closed contour is rebuilt with it and its summary printed (`mesh: 412 nodes, 780 triangles, min angle 24.6 deg`); while no contour is closed only the setting changes. It is the `Size:` field of the `Tessellation` frame. Without a draft open it answers how to start one. |
| `section mesh generate` | Rebuilds the **tessellation** of the closed contour of the open draft and prints its summary; the mesh is painted again from that moment on (`section mesh show on`). The tessellation is **derived from the draft**: the editor builds it the moment a contour closes and rebuilds it for every later edit, so this verb is the console's read-out of the mesh and the way to show it again - it changes no draft, so it is no undo entry. The mesh is a constrained Delaunay triangulation of the material - the outline minus its holes - refined until the worst interior angle is about 25° wherever the boundary allows, with a sparse jittered seed and area-driven circumcentre insertions so the mesh is unstructured (RDM7-like) rather than a regular lattice. Holes are excluded (only the filled area is meshed) and the line reports the mesh (`mesh: 412 nodes, 780 triangles, min angle 24.6 deg`), or why the contour cannot be meshed (`! the contour encloses no area`, `! the contour crosses itself`, `! the mesh would exceed 20000 nodes - increase the size`). |
| `section mesh density [<factor> [<distance>] \| on\|off\|toggle]` | The **local-density gesture** of the custom-section draft: raises the density of the mesh along the objects the user picks - the **points**, **lines** (straight or arc edges) and **circles** of the draft - by the increase `factor`. The target edge length on a picked object becomes `size / factor` and grows linearly back to the global `size` over the **distance** `distance`, in **multiples of the global target edge length** (**six** when not given - 30 mm at the default 5 mm target, at any factor), so the mesh is that many times finer against the object and grades back to normal over that zone. The outline is sampled along each edge at the local length where it stands: a picked **line** (or circle) is fine along its **whole length** (a band of `size / factor` mesh reaches about the zone into the material beside it), while the lines meeting a picked **point** are fine only in the **vicinity** of that point and grade back to the global length as they run into the zone - beyond it they carry the plain mesh, and nothing outside the material is meshed (the zone is a disk clipped to the section). Each edit is **attached to the object it was placed on** and follows it while the outline is edited: moving, rotating, scaling or mirroring the object, re-radiusing an arc edge or a circle, a fillet beside it, a line cut at a crossing (both halves keep it) or a circle cut into arcs (every arc keeps it) carries the density along, an attached edit is never dropped because the material moved away from it, and it goes only when its object is deleted. `section save` stores the density as geometry alone - a draft reopened with `section edit` keeps the mesh but not the attachment. With nothing picked the line parks in its *select items* step (`select the points, lines or circles to densify`): the canvas keeps its pick mode, shows `Select items`, and `Enter` confirms the pick, which opens the `Factor` field beside the crosshair (the default `2`, twice as dense, until something is typed); `Enter`, `,`/`Tab` or a click takes the factor and opens the `Distance` field - how many global target edge lengths the density reaches from the picked objects, the default `6` until something is typed - and the same strokes there queue `section mesh density <factor> <distance>`. With a pick in hand the line arms the `Factor` field at once. `<factor>` applies to the pick on the spot, over the default distance, and prints the summary of the rebuilt mesh; it is **one draft undo entry** (the curve or site is added, the mesh rebuilt from it), and it is refused with a `! ` line for a factor of one or less (`expected a density factor greater than 1`), a factor that would ask for a target edge length below `0.1 mm` (`a density factor that keeps the target edge length at 0.1 mm or more`), a distance of zero or less (`a density distance greater than 0`), an empty pick (`nothing is picked - pick the points, lines or circles to densify first`) and a draft with no mesh (`the section draft has no mesh - close its contour first`). `on` arms the gesture, `off` (the line `Esc` queues) puts it down and `toggle` flips it - the `Tessellation` frame's local-density icon queues the `toggle` form. Without a draft open the line answers how to start one. |
| `section mesh show [on\|off\|toggle]` | Shows or hides the tessellation on the canvas: naming it without an action prints its state (`section mesh show on`/`section mesh show off`), `on` shows it, `off` hides it and `toggle` flips it. It is the mesh eye icon of the `Tessellation` frame (the first of its two icons), lit while the mesh is painted; the mesh itself follows the draft, so no verb drops it. |
| `section mesh refine node <y> <z> [size <mm>]` | Increases the **local density** at the mesh node nearest `(y, z)` (millimetres): a size site is anchored at the node with the target edge length `size` - or half of the length the density field already gives there - and the node stays in the mesh; the mesh is rebuilt and its summary printed afterwards. A point with no mesh node within one local target edge length is refused (`! no mesh node at that point`), and `refine` needs a mesh (`the section draft has no mesh - close its contour first`). It is the line the `refine` mesh tool queues. |
| `section mesh add node <y> <z> [size <mm>]` | Adds a **mesh node** at `(y, z)` (millimetres): the point has to lie in the material of the closed contour - one outside it is refused (`! the point is outside the section`) - and becomes a forced vertex with its own density site (`size`, or half of the local target edge length there). The mesh is rebuilt around it; this is how a region is densified. It is the line the `node` mesh tool queues. |
| `section mesh remove node <y> <z>` | Drops the size site, the density curve passing within tolerance of `(y, z)` and the forced vertex nearest `(y, z)` (within half a local target edge length), undoing a `refine`, an `add` or a `density`; the mesh is rebuilt and its summary printed. Needs a mesh; no edit near the point is refused (`! no mesh node at that point`). |
| `section save [<name>] [group <id>]` | Saves the open custom-section draft as a **section of the model**, outline, tessellation and construction curves together: one edit with `shape = "custom"` - one undo entry. A draft opened from a section (`section edit`) **updates that section in place** (`UpdateSection`, the same id, `section <id> updated: <name>`), so every group made of it follows the edit; a fresh draft adds one (`section <id> added: <name>`). The section takes the draft's name, made unique in the model like every section name - but not against the section being updated - unless the line names one; the console prints `section save "<name>"` and the dispatcher prints the record line. When the line names a group (`group <id>`), that group's members are made of the section in the same change: one `Batch`, one undo entry, like `section add parametric … group <id>`. Saving a draft whose geometry did not change prints `section <id> is unchanged: <name>` and records nothing. The draft's chain rule applies: every chain has to be closed, a loose point or a junction is refused, and a mesh that does not cover the outline is refused. The saved section's torsion constant and shear factors read `(pending)` until the torsion finite element computation on the mesh lands. |
| `section discard` | Closes the custom-section editor and drops its draft - the line the **cross** of the editor tab queues. A draft the project does not have is never thrown away on the spot: the **Unsaved section** dialog opens instead (`section unsaved save\|discard\|cancel`). A draft that holds nothing - an empty one, or one unchanged since `section edit` or the last `section save` - closes at once (`the custom section "<name>" was discarded` on the console while it held anything, the editor tab and the tool sidedock pane going with it). Refused without a draft (`no custom section is open …`). |
| `section unsaved save\|discard\|cancel` | The three answers of the **Unsaved section** dialog: `save` stores the draft into the project (`section save`, the editor closing once the save went in - a draft that cannot be saved answers why and stays open), `discard` closes the editor without saving, and `cancel` leaves the editor exactly as it was (`cancelled - the section was left as it was`). `Esc` and a click on the backdrop are `cancel`. |
| `section edit <id>` | Opens an existing section of the model in the custom-section editor: its stored outline becomes the draft (a closed loop of straight and arc edges, a full circle as a circle) and its tessellation, when it has one, the draft's mesh and density settings. The editor then opens in its selection mode and is brought to the front - or switched to when its tab is already open. It is the line of the `Sections` sheet's row menu (`Edit Section`) and of a double click on a row of that sheet. |
| `section name [<name>]` | The name of the open custom-section draft - what the editor tab shows and what `section save` stores the section under. Without a word it prints the name the draft carries (`section name "Bar"`). With one it renames the draft under the same uniqueness rule as every section name: a name the project already holds gets a number appended (`Bar` becomes `Bar 2`, and `Bar 4` while `Bar 2` and `Bar 3` are taken too), and that candidate is checked again, so a draft can never be saved under a name the project has; the line prints the name it took and the tab shows it. A blank name, one holding a double quote and a word too many are refused; without a draft open the line answers how to start one. Renaming is no draft edit - it changes no geometry - so it is not an undo entry. It is the line the `Rename` item of the editor tab's context menu (right-click on the tab) queues: the tab title becomes a text field, `Enter` or a click elsewhere commits the name and `Esc` puts the rename down. |

- **A section is the profile of a beam**, and it belongs to a **group** (`model group section`): every member of the group is made of it, so one line describes a whole run of members. A section is a **model record** like a group - it has an id the model attributes and never reuses, a unique name and its own undo entries - and several groups may share one.
- A section carries its **geometry** and the values computed from it: the enclosed area (`cm²`), the second moments `Iy` and `Iz` about the centroidal axes (`cm⁴`, `Iy` about the horizontal axis and `Iz` about the vertical one), the Saint-Venant torsion constant `J` (`cm⁴`) and the shear correction factors `ky` / `kz`. The model stores them in SI; the console and the sheets print the `cm²`/`cm⁴` the user asked for. The outline is exact - a `round` profile answers `pi d²/4`, never a polygon - and the values are recomputed from it on every load, so the file can never carry a stale number.
- The **outline is authoritative**: a section stores closed loops of straight and circular segments (`[[sections.contours]]` in the project document), and the `shape` + dimension table beside it is the recipe the dialog reopens. The project file is the reference ([`project-file.md`](project-file.md)).
- Dimensions are positive lengths in **millimetres**, always - a profile is described in mm and never in the project's length unit - and the model stores the metres they convert to. A wall that leaves no opening is refused before anything is built (`"t" leaves no opening - it has to stay below 10`).
- The **maximum of one rule per change**: the profile and the group binding of `section add … group <id>` are one batch, so one `undo` takes both back.
- The `Sections` sheet of the [properties panel](#properties) lists every section with the same values; its `+` row opens the **section-method menu** - `Parametric`, `Variable`, `Library`, `User library`, `Custom` - and each item queues its `section …` line, so a method picked with the pointer is the line the user could have typed (`User library` opens the library dialog, `section user`). Its name field queues `section rename` and its `×` queues `section delete`; a right click on a row opens its menu (`Edit Section`, queueing `section edit <id>`) and a double click on a row does the same, opening the section in the custom-section editor. The section combo of the `Groups` sheet queues `model group section`, with `- None -` for a group that has none.
- The **custom-section editor** is a 2D Y–Z canvas in its own tab of the 3D view's group (`Custom` in the method menu, `New Custom` in the tool sidedock's `Sections` tab, `section custom` in the console). Its view can be panned, zoomed and turned in the plane with the 3D camera's own chords (`NavigationStyle`); the canvas draws the background theme, a 10 mm / 100 mm grid in the user's grid colours and the two axes (`Y` green, `Z` blue). Its **orientation gizmo** sits at the `gizmo corner` the 3D one uses, with the same balls and spokes, and a click turns the plane until `Z`, `-Z`, `Y` or `-Y` points up (a drag turns it in its own plane). The line tool is the 3D one's twin: a crosshair on the snapped point, the `Y`/`Z` fields in millimetres, `,`/`Tab` to lock a field, `Enter` to place, a click to place, and the 3D snapping locks - `snap ortho` confines the edge to one axis and turns the block into one distance field (`+Y`/`-Z`…), `snap middle` and `snap beam` capture an edge's middle or a point along it and turn it into the `From start` distance field, `snap tangent` captures the **tangent point** on a circle or an arc edge the pointer is near (the edge being drawn from the line's first point touches the curve there, marked on the canvas with the status bar's `Tangent` icon), and `snap node` / `snap grid` capture a point of the draft or the 10 mm lattice. An **object snap wins over `snap ortho`**: a point, a middle, a tangent point or an edge under the pointer takes the crosshair - and the block - even while the lock is on, which is exactly what reaching for that object means; a **locked field** still owns its coordinate, so nothing is captured while one is typed in. **Every line starts and ends at a point of the draft**: a point the draft already holds within a nanometre is reused, so two lines that meet share one point, and each line is one [`section line`](#section) command. The **point tool** (`section tool point`) is the same block with one point per click (`section point`): it reads `snap node`, `snap middle`, `snap beam` and `snap grid` (the 3D point tool's own locks; `snap ortho` runs its axis through the line's first point, so it applies to the edge tools), and every point starts a fresh block. The **fillet tool** (`section tool fillet fillet|chamfer`) rounds a corner off in three steps: the crosshair turns on and the block - a single prompt row - asks `Select 1st line`; a click on a line under the crosshair takes it and the block asks `Select 2nd line`; a second line that shares no point with the first raises a warning on the status bar (`The two lines have no common point`) and leaves the gesture where it is, while one that does meet it turns the block into the one `Radius` (fillet) or `Distance` (chamfer) field. That field reads the **distance from the corner to the crosshair** live, and the corner the gesture would make is drawn as a **ghost** - the two lines cut back to their tangent points and the arc or the straight cut joining them. `Enter`, a click, or `,`/`Tab` after a typed size validates it: the corner leaves as one `section fillet <line1> <line2> <radius>` or `section chamfer <line1> <line2> <distance>` line, the old corner point goes and the gesture starts over for the next corner. A corner the geometry cannot make - a size too large, a collinear pair, an arc edge - raises its warning on the status bar and keeps the gesture in hand. Arming the tool on two selected lines that share a point takes them as the corner and opens at the size step. **With every tool down the canvas is in its selection mode**, the pointer picking a point (or the line under it, when no point wins) in the 3D view's hover and selection colours: a click is `section select point|line <id>` (`Shift` toggles), a click on the empty canvas arms the **rectangle** the next click commits - leftwards a crossing selection, rightwards an enclosing one, in the colours and fill of [`select window`](#select) - and a drag draws the **lasso** the release commits. A click on a **picked** point or line starts a **move** (as in the 3D view: the press grabs it, the pointer carries the ghost with the button up, and the next click - or `Enter` - lands it as one [`section move by`](#section); a drag starts it on the same press): the block reads `Dist`/`θ` on the free plane, `ΔY`/`ΔZ` on a `snap node` / `snap middle` capture and one `Dist` along the `snap ortho` axis, `,`/`Tab`/`Enter` work as on the crosshair, and `Esc` cancels it without a command. `Esc` otherwise queues the tool in hand's own `section tool … off`, which leaves the line or point in hand undrawn and the drawn ones untouched. A point that fewer than two lines meet is drawn with a thin **ring** - the mark of an open point, gone on the next frame once the geometry joins it. The pane of the tool sidedock's `Sections` tab carries the editor's two frames - **`Geometry`**, whose five icon-only buttons queue `section tool <name> toggle` (the icon of the tool in hand reads as lit, and a second click puts it down) and whose appearance settings live in the `Section view` tab of [`ui settings`](#ui) (see [`sections`](#sections)) - and **`Tessellation`**, the room its mesh controls will fill - and both are **disabled while the 3D view is the one in front**, because their tools act on the section view. Saving the outline into a section is a later phase ([`sections.md`](sections.md)).

- **The `Section Properties` frame** of the `Sections` pane reads the closed contour of the draft: the numbers appear as soon as a loop closes and follow every edit - `Perimeter`, `Area`, `CoG y`/`CoG z` (mm), the second-moment matrix `Iy`/`Iyz`/`Iz`, the principal moments `Iu`/`Iv` (`Iu >= Iv`), the radii of gyration `rGu`/`rGv`, the angle `α` (deg) of the `u` axis from `+Y` towards `+Z` and the elastic moduli `Wel.u`/`Wel.v`. The numbers are **tabulated in two columns**: each pair (`Perimeter`/`Area`, `CoG y`/`CoG z`, `Iy`/`Iz`, `Iyz`/`α`, `Iu`/`Iv`, `rGu`/`rGv`, `Wel.u`/`Wel.v`) is one line, every label is flush left on its column's edge and every number flush right on its column's edge, so both columns line up vertically whatever the numbers are. A pane too narrow for two columns stacks the pairs into one column (label left, number right), and a pane narrower than one cell puts the number under its label. They are **read-only** numbers rounded to **two decimals** with a `,` thousand separator, and the unit family - `mm`/`mm2`/`mm3`/`mm4` or `cm`/`cm2`/`cm3`/`cm4` - follows the size of the section (a 50 mm extent switches to cm). An **unclosed contour** is left out of the numbers and raises a warning line in the frame, so a chain still being drawn never makes the numbers lie. Its **axes button** queues `section axes toggle`: the canvas then draws the local gizmo at the centroid along the principal axes (lettered `u`/`v` in the axes' own colours), and any edit of the draft puts it away, because the axes it draws no longer describe the section.

- **The `Tessellation` frame** holds the **quality mesh** of the draft, which the editor builds as soon as a contour closes (`section mesh generate` rebuilds it and prints its summary): a constrained Delaunay triangulation of the material inside the closed contour - the outline minus its holes, an island inside a hole meshed again - refined until the smallest interior angle is about 25° wherever the boundary allows (acute corners of the contour stay as drawn). Only the **filled area** is meshed: faces outside the outline and inside the holes are excluded, and the mesh is checked to cover exactly the section's area before it is kept. A **construction** line, arc or circle is a **constraint** of the mesh (`section construction`): it is sampled at the local target length and inserted as constraint edges **before** the refinement, so no triangle crosses a curve and the faces along it are refined like the rest of the material - a construction curve leaves no flat triangle along itself. The `Size:` field is the **global target edge length** in millimetres (`section mesh size`), the frame's two controls are the **eye icon** that shows or hides the mesh (`section mesh show toggle`) and the **local-density icon** (`section mesh density toggle`), and the read-out prints `Nodes`, `Triangles` and `Min angle`. **Local density** is a size field: `section mesh refine node` (a click of the `refine` mesh tool, a console verb), or a typed line, anchors a site at the nearest mesh node - half the local target length, or the `size` given - and keeps that node; `section mesh add node` puts a **new node** (a forced vertex with its own site) inside the material, so a region is densified by placing nodes in it; `section mesh remove node` drops the edit nearest a point. **Local density along objects** is the local-density gesture (`section mesh density`): it asks for the objects to densify - the picked points, lines (straight or arc edges) and circles - and then for the increase `factor`, and the size field measures the **distance to those objects themselves** (a density curve stored along each line, arc or circle, a size site at each point), so the target length is exactly `size / factor` against them and grades linearly back to `size` over six global target lengths away from them (30 mm at the default 5 mm target). The mesh follows the outline: it appears the moment a contour closes, goes when the contour opens again, and every edit that changes the closed contour rebuilds it with the edits that left the material dropped; it is painted under the outline in the user's mesh colour (`sections mesh color`), with a small square on each node the user added or refined. `section save` stores the draft as a section of the model - outline and mesh together, `shape = "custom"` - and `section edit <id>` opens a saved section (with its mesh) back in the editor. A saved section's torsion constant and shear factors read `(pending)` until the torsion finite element computation on the mesh lands.

Effects: `Model { edit, label }` (one per change), `OpenSectionDialog` (`section dialog`, and the `+` row of the `Sections` sheet), `OpenCustomSectionDialog` (`section custom`), `SectionEditor(OpenSectionEditor)` (`section custom <name>`), `SectionLine { start, end }` (`section line`, in SI metres), `SectionClose { start, end }` (`section close`: the closing line, which also ends the chain the line tool was drawing), `SectionPoint { at }` (`section point`, SI metres), `SectionRectangle { first, second }` (`section rectangle <y1> <z1> <y2> <z2>`: the low corner `(min y, min z)` and the high corner `(max y, max z)`, in SI metres), `SectionCircle { center, radius }` (`section circle …`, SI metres: the circle and its centre point), `SectionSelect { points, lines, circles }` (`section select`, indices into the draft), `SectionConstruction { lines, circles, construction }` (`section construction … on|off|toggle`: the picked lines and circles and the state they take - the draft flags them, rebuilds a tessellation already shown, and the edit is one undo entry), `SectionConstructionSelect(ConstructionAction)` (`section construction on|off|toggle` with nothing picked: the action the toggle parks in its *select items* step, which `Enter` queues again as `section construction on|off|toggle` once the pick is confirmed), `SectionConstructionCancel` (`section construction cancel`: puts the select items step down, the line `Esc` queues), `SectionArm(SectionModifier)` (`section move` / `rotate` / `scale` / `symmetry` / `copy` with no value, or `section erase` with nothing picked: the modifier gesture in hand - the origin, centre, base or axis point the crosshair asks for, or the pick-to-erase mode), `SectionModifierOff(SectionModifier)` (`section rotate|scale|symmetry|copy|erase off`), `SectionMove { points, by }` (`section move by`: what travels, and the offset in SI metres), `SectionRotate { points, about, angle }` (`section rotate`: the turned points, the centre in SI metres and the angle in radians, positive counter-clockwise), `SectionScale { points, about, factor }` (`section scale`: the scaled points, the base point and the dimensionless factor), `SectionSymmetry { points, lines, axis }` (`section symmetry`: the mirrored copy of the picked points and lines across the axis through the two SI points), `SectionCopy { points, lines, by }` (`section copy by`: the translated copy of the picked points and lines), `SectionArcHandle { line, handle, at }` (`section arc line <id> middle|center <y> <z>`: the arc edge, which handle of it and the landing point in SI metres), `SectionArcAdd { start, end, arc }` (`section arc 3points|start center end|start center angle`: the new arc edge - its two ends, in SI metres, and the circle it runs on), `SectionCenter` (`section center cog`: the view translates the whole draft onto the centroid of its closed contour, and the dispatcher prints the offset or that it is centred already), `SectionTool(Option<SectionTool>)` (`section tool … on|off|toggle`, and `section tool select`; `None` is the editor's selection mode), `SectionCircleMethod(CircleMethod)` (`section tool circle <method>`: the circle tool's construction method), `SectionArcMethod(ArcMethod)` (`section tool arc <method>`: the arc tool's construction method), `SectionFilletMethod(FilletMethod)` (`section tool fillet <corner>`: the fillet tool's corner), `SectionFillet { method, first, second, size }` (`section fillet` / `section chamfer`: the two lines and the size in SI metres, refused with a `! ` line when the draft cannot make that corner), `SectionAxes(bool)` (`section axes … on|off|toggle`; any edit of the draft puts the gizmo away), `SectionMeshSize(f64)` (`section mesh size`: the global target edge length in metres; the tessellation of the closed contour is rebuilt with it), `SectionMeshGenerate` (`section mesh generate`: rebuild, show, print the summary - no draft change, so no undo entry), `SectionMeshShow(bool)` (`section mesh show …`), `SectionMeshDensitySelect` / `SectionMeshDensityFactor` / `SectionMeshDensityOff` / `SectionMeshDensity { factor, distance }` (`section mesh density`: the local-density gesture - its *select items* step, its `Factor` and `Distance` fields on the pick, putting it down, and the density edit that densifies the mesh along the picked objects over `distance` global target edge lengths; one draft undo entry), `SectionMeshRefineNode { at, size }` / `SectionMeshAddNode { at, size }` / `SectionMeshRemoveNode { at }` (`section mesh refine|add|remove node`: the local density edits, refused with a `! ` line when no node or no material is there), `SectionMeshMethod(MeshMethod)` (`section tool mesh <method>`: the mesh tool's method), `SaveSection { name, group, close }` (`section save`: the draft becomes a `Model::AddSection` - or, for a draft opened from a section, an in-place `Model::UpdateSection` keeping the id - with its tessellation and its construction curves, and the group named on the line is made of it in the same batch, one undo entry; `close` is the `section unsaved save` answer and closes the editor once the save went in), `DiscardSection` (`section discard`, and `section unsaved discard`: closes the editor and drops its draft, the console naming the draft it held), `SectionUnsavedPrompt` (`section discard` on a draft with work the project does not have: opens the "Unsaved section" dialog), `SaveUserSection { name }` (`section user save`: the same payload written into the user section library - a file of `user_settings/sections/`, replacing an entry of that name; not a model edit and never an undo entry), `AddUserSection { name, group }` (`section user add`: a library entry becomes a `Model::AddSection` under a fresh id and a name unique in the model, its mesh checked against its outline, with the group named on the line bound in the same batch, one undo entry), `DeleteUserSection { name }` (`section user delete`: the entry's file is removed), `ExportUserSection(SectionId)` (`section user export <id>`: a section of the model is written into the user library under the name it carries), `OpenUserSectionDialog` (`section user`: the library dialog, after re-reading the `sections/` folder), `EditSection(SectionId)` (`section edit`: the section's outline, mesh and construction objects become the editor's draft).

### `sections`

```
sections [point [size <millimetres> | color <color>]
        | line [width <points> | color <color>]
        | ring [diameter <points> | color <color>]
        | fill [color <color>]
        | mesh [color <color>]
        | handle [size <millimetres> | color <color>]]
```

| Form | Behaviour |
|---|---|
| `sections` | Prints the thirteen values the section editor draws with, as the commands that set them again: `sections point size 2`, `sections point color #E15555`, `sections line width 1.6`, `sections line color #FAFAFA`, `sections ring diameter 8`, `sections ring color #E15555`, `sections fill color #4BF05066`, `sections mesh color #4CF050`, `sections handle size 2.5`, `sections handle color #F0B040`, `sections construction width 1`, `sections construction color #9AA0A6`, `sections construction style dashed`. |
| `sections point` | The point marker's pair - its diameter, then its colour. |
| `sections point size <millimetres>` | Diameter the marker of every draft point is drawn with, in **millimetres** - a world size, so it scales with the zoom like the lines do - `0 … 20`. `0` hides the markers; an open point is still marked by its ring. |
| `sections point color <color>` | Colour every draft point's marker is painted with, alpha included. The default is the brand red `#E15555`, the colour of the 3D node markers. |
| `sections line` | The drawn line's pair - its thickness, then its colour. |
| `sections line width <points>` | Thickness a drawn line is painted with, in points of screen, `0 … 8`. |
| `sections line color <color>` | Colour every drawn line is painted with, alpha included; the default `#FAFAFA` is the near-white the editor has always drawn with. |
| `sections construction color <color>` | Colour every construction object is painted with, alpha included; the default `#9AA0A6` is a muted light grey, lighter than the near-white outline. |
| `sections construction width <points>` | Thickness a construction object is painted with, in points of screen, `0 … 8`; the default `1` is lighter than the `1.6` pt outline. |
| `sections construction style <solid\|dashed\|dotted>` | The line type every construction object is painted with; the default `dashed` draws short dashes with gaps, `solid` an unbroken line and `dotted` dots with gaps. |
| `sections ring` | The open-point ring's pair - how far it is drawn beyond the marker, then its colour. |
| `sections ring diameter <points>` | How far **beyond** a point's own marker the ring is drawn, in points of screen, `0 … 40`: the ring's diameter is the marker's on-screen diameter plus this much. The default `8` is 8 pt outside the point. |
| `sections ring color <color>` | Colour of the ring around an open point, alpha included; the default red `#E15555` matches the marker it surrounds. |
| `sections fill` | The closed-contour highlight's colour - the one command that draws it, its alpha factor being the transparency of the fill. |
| `sections fill color <color>` | Colour the material a **closed** contour encloses is filled with, under the outline, alpha included. The default `#4BF05066` is the bright green RGB 76 240 80 at a `0.40` alpha - `#4BF050` paints it fully, a zero alpha hides it. |
| `sections mesh` | The tessellation's colour - the one command that draws it. |
| `sections mesh color <color>` | Colour the tessellation is painted with, alpha included: every triangle edge, and a small square marker on each node the user added or refined (every other vertex is plain edge crossing). The default `#4CF050` is the same bright green as the fill highlight. |
| `sections handle` | The arc handles' pair - their size, then their colour. |
| `sections handle size <millimetres>` | Size an arc edge's **handles** are drawn with, in **millimetres** - a world size, so it scales with the zoom like the point markers - `0 … 20`, rounded to a tenth. The default `2.5` is the diamond at the middle of the arc and the cross at the centre of its circle; `0` draws none, and the handles still pick and snap. |
| `sections handle color <color>` | Colour every arc handle is painted with, alpha included; the default `#F0B040` is an amber, distinct from the red point markers and the green fill highlight. |

- The draft is **points and the lines between them**: every line starts and ends at a point of the draft, a point the draft already holds is reused (two lines drawn onto the same place share one point), and a point no line uses is still a point of the draft. The degree of a point - how many lines meet it - is what the editor reads.
- A point that fewer than two lines meet is **not part of the outline yet**, so it is ringed: one line or none draws the thin ring around it, and the ring disappears as the geometry progresses (the second line that joins the point drops it on the next frame). `section finish` refuses a contour that still has one - `! a point is connected to no line - connect it or leave it out of the outline` or `! the contour is not closed - close every chain first` - so no ring is left when the material is meshed.
- A **closed contour is highlighted**: the moment a loop closes, the material its loops enclose (holes cut out) is filled under the outline with the fill colour, whose alpha factor is the transparency of the fill, and the highlight follows every later edit - an open chain adds nothing to it.
- The **tessellation** is painted under the outline in the mesh colour: every triangle edge, and a small square marker on each node the user added or refined - the mesh's own vertices carry no marker.
- The thirteen values are **display preferences**, not project state: they belong to the user, are written to the `[section-editor]` table of `current.toml`, and never to the model or the undo history. The `Section view` tab of [`ui settings`](#ui) edits the very lines above and sends them on `OK` - the `Point` section its size and colour, the `Line` section its thickness and colour, the `Construction` section its width, colour and line type, the `Ring` section its extra diameter and colour, the `Fill` section its colour (alpha included, the transparency of the fill), the `Mesh` section the tessellation's colour and the `Handle` section its size and colour.

Effects: `SectionDisplay(display)` - the whole display, clamped, exactly as the `Nodes` and `Beams` effects carry theirs.

### `material`

```
material [list | properties <id> | edit <id> | add <default|user> "<name>"
        | rename <id> <name> | delete <id>
        | custom | load <default|user> "<name>" | library [default|user]
        | default [list]
        | user [list | save ["<name>"] | delete "<name>" | export <id>]
        | save ["<name>"] | name "<name>" | standard "<text>"
        | set <field> <value> | unsaved save|discard|cancel]
```

| Form | Behaviour |
|---|---|
| `material` \| `material list` | Prints every material of the model, in id order, as `material 1 S235 (EN 10025-2), E 210 GPa, nu 0.3, G 81 GPa, rho 7850 kg/m3, alpha 12 1e-6/K, fy 235 MPa, fu 360 MPa, lambda 50 W/(m.K), cp 450 J/(kg.K)` - the id, the name, the standard it refers to (left out while it names none) and the nine characteristics in the engineering units the `Materials` tab shows them in - or `no materials in the model` while there is none. |
| `material properties <id>` | The same line for one material. |
| `material edit <id>` | Opens a material of the model in the **`Materials` tab** of the tool sidedock (which it brings to the front, the `Material Characteristics` frame opened for it): the record becomes the draft `material set\|name\|standard` edit and `material save` stores. A row of the `Materials` sheet of the properties panel queues this same line on a click. An id the model does not hold fails with `invalid value "9" - expected the id of an existing material`. |
| `material add <default\|user> "<name>"` | Adds a library entry to the **project** as a material of its own: one `AddMaterial` under the next id, the name made unique in the model (`S235` becomes `S235 2` while it is taken) - one undo entry, the project dirty, and the groups can name it at once (`model group material`), without a `material save` in between. The added record becomes what the `Materials` tab shows (a clean draft bound to it) and the tab is brought to the front, its `Material Characteristics` frame opened. Held back by the **Unsaved material** prompt while the tab edits an unsaved material. A row click of the material library dialog queues this line. A name the library does not hold is refused. |
| `material rename <id> <name>` | Renames a material, under the model's uniqueness rule (`S235` becomes `S235 2` while it is taken); renaming to the name it already holds changes nothing. One `UpdateMaterial`, one undo entry. |
| `material delete <id>` | Deletes a material **no group uses** (`model group material <group> <material\|none>` - pick another material for that group first) that the `Materials` tab is not editing. One undo entry. |
| `material custom` | Starts a blank custom material in the `Materials` tab (brought to the front): a draft named `New Material` with every characteristic at zero, not unsaved until a field is edited. |
| `material load <default\|user> "<name>"` | Loads an entry of the **default** library (shipped in `res/materials/default.toml`, read-only) or of the **user** library (`user_settings/materials.toml`) into the `Materials` tab, which it brings to the front, its `Material Characteristics` frame opened with the entry's values: its values become the draft and the entry is the baseline - an untouched entry is not unsaved work. `material save` then stores a record of the project from it; `material add` is the one-step form that adds the entry to the project as it stands. A name the library does not hold is refused. |
| `material library [default\|user]` | Opens the **Material library** dialog on that library (`default` without an argument): a table with one column per characteristic (name, standard, then yield strength and tensile strength first and the remaining seven characteristics, each with its engineering unit), a **filter field under every header** (typing narrows the rows to those whose cell contains the text, ignoring case, live) and **sortable headers** (a click sorts the column ascending, a second reverses it, the header carrying `▲`/`▼`; numbers sort by value). The row under the pointer is highlighted, and a click on a row queues `material add default\|user "<name>"` - the entry is a material of the project at once and the material the `Materials` tab shows. On the user library the last column carries a `×` (`material user delete "<name>"`); the default library is read-only and has none. The dialog re-reads the file, so an entry edited by hand shows up and a file that no longer reads is reported. The two library icons of the `Material Loading` frame queue `material library default` and `material library user`. |
| `material default` \| `material default list` | Prints the read-only default library, one `default material: S235 (EN 10025-2)` line per entry (or `no material in the default library`). The default library has **no save or delete verb**: the application never writes it. |
| `material user` | Opens the Material library dialog on the user library (the bare form of `material library user`). |

| `material user list` | Prints the user library, one `user material: <name> (<standard>)` line per entry (or `no material in the user library`). |
| `material user save ["<name>"]` | Writes the material being edited into the **user library** - `user_settings/materials.toml`, replaced in place under the same name or added to the file. Takes the draft's name unless the line names one. Never a model change: no undo entry, the project stays clean. Refused without an edited material and for a draft whose characteristics fail their rule. |
| `material user delete "<name>"` | Removes an entry from the user library file. Refused for a name the library does not hold. |
| `material user export <id>` | Stores a material of the **model** in the user library under the name it carries, replacing an entry of that name. |
| `material save ["<name>"]` | Stores the material being edited as a **record of the project**: `AddMaterial` under the next id, or `UpdateMaterial` when the draft was opened from a project material (`material edit`) - the name is made unique in the model and the record the model now holds becomes the draft's baseline. One undo entry, the project is dirty. Refused while a characteristic fails its rule (`the young of the material must be greater than zero`, …) and without an edited material (`no material is being edited - type "material custom" or "material load" first`). |
| `material name "<name>"` | Renames the material being edited (the draft, not the project record). A blank name and a double quote are refused. |
| `material standard "<text>"` | Gives the material being edited its standard; a blank text clears it. |
| `material set <field> <value>` | Sets one characteristic of the material being edited. The nine fields are `yield` and `tensile` in **MPa**, `young` and `shear` in **GPa**, `poisson` dimensionless, `density` in **kg/m³**, `expansion` in **1e-6/K**, `conductivity` in **W/(m·K)** and `specific-heat` in **J/(kg·K)** - the units of the `Materials` tab and of the library files. It is a view effect: no undo entry, and the value reaches the model only through `material save`. Refused without an edited material, for an unknown field name and for a value that is not a number. |
| `material unsaved save\|discard\|cancel` | The three answers to the **Unsaved material** prompt (the twin of `file unsaved …` and `section unsaved …`): `save` stores the draft with `material save` and then performs the action that was held back, `discard` drops the draft and performs it, `cancel` leaves the material as it was. |

- **Each group has a material**: `Group::material` names one the model holds - `model group material <id> <material|none>` binds it, one `UpdateGroup` and one undo entry, and a material several groups use is shared. `model group list` prints it (`group 1 Default #FAFAFA, 3 beams, section 2 (Pipe 20), material 1 (S235)`). The `Groups` sheet carries the same combo.
- **A material is nine characteristics and a standard**: yield strength, tensile (ultimate) strength, Young's modulus, Poisson's ratio, shear modulus, density, thermal expansion coefficient, thermal conductivity and specific heat capacity. The model stores them in **SI** (`Pa`, `kg/m³`, `1/K`, `W/(m·K)`, `J/(kg·K)`); the engineering units above are what the user types and reads. Every value must be finite, Young's modulus, the shear modulus, the density and the specific heat greater than zero, the yield strength, the tensile strength and the conductivity not negative, and Poisson's ratio strictly between `-1` and `0.5`. The `Materials` tab and the library table list the yield strength first and the tensile strength second.
- **The two libraries** share one file format (TOML, `version = 1`, one `[[materials]]` table per entry - `name`, optional `standard`, then `young`, `poisson`, `shear`, `density`, `expansion`, `yield`, `tensile`, `conductivity`, `specific-heat`): the **default library** ships in `res/materials/default.toml` (European structural steels S235, S275, S355, S420, S460 and ASTM A572/A572M Gr 42, 50, 55, 60, 65, each with its nominal yield and tensile strength) and is never written; the **user library** is the user's own editable file `user_settings/materials.toml`, created on the first save. Both are read at startup and re-read by the dispatcher after every write; listing them is a command over memory. `docs/materials.md` is the reference.
- **Editing and leaving**: `material custom`, `material load`, `material edit` and `material add` give the tab a material - each of them brings the tool sidedock's `Materials` tab to the front, and the pane **opens the `Material Characteristics` frame** for it (`MaterialView::opened` counts the materials the tab was given: a newer count opens the frame once, and the user may collapse it again until the next one); `material set|name|standard` change the draft. The moment the draft differs from the record it was taken from it is **unsaved**, and the commands that would leave it - another tab of the tool sidedock (`sidebar tab …`, `sidebar hide`) or another material (`material edit|load|custom|add`) - are **held back**: the dispatcher stores the request and opens the **Unsaved material** dialog instead, whose answers are `material unsaved save|discard|cancel`. `material user save` never clears the dirty state (the project still does not have it); `material save` does.
- The **`Materials` tab** of the tool sidedock holds two frames: `Material Loading` (five icons: load from the default library, load from the user library, create a custom material, save for the project, save in the user library) and `Material Characteristics` (the name, the standard and the nine editable fields - yield strength first, then the tensile strength, then the elastic, mass and thermal constants - each committing one `material set|name|standard` line when the edit ends). The `Material Characteristics` frame opens by itself whenever the tab is given a material.
- The **`Materials` sheet** of the properties panel lists the materials of the project in six columns - name, standard, `fy` (MPa), `fu` (MPa), `ρ` (kg/m3) and `E` (GPa), in that order - lights the row under the pointer and opens the material in the `Materials` tab on a click (`material edit <id>`), bringing the tool sidedock to that tab with the `Material Characteristics` frame opened for the clicked material.

Effects: `MaterialCustom`, `MaterialLoad { library, name }`, `AddLibraryMaterial { library, name }` (one `AddMaterial` through the history, the project marked dirty), `MaterialEdit(id)` (the tab switch of the tool sidedock and the tile focus included), `MaterialName(name)`, `MaterialStandard(standard)`, `MaterialSet { field, value }` (SI), `SaveMaterial { name }` (one `AddMaterial` or `UpdateMaterial` through the history, the draft marked saved), `SaveUserMaterial { name }`, `DeleteUserMaterial { name }`, `ExportUserMaterial(id)`, `OpenMaterialLibraryDialog(library)`, `MaterialUnsavedSave`, `MaterialUnsavedDiscard`, `MaterialUnsavedCancel` (the three answers, which put the held-back effect back once answered).

### `settings`

```
settings [path | save | save as [<file>] | load [<file>]]
```

| Form | Behaviour |
|---|---|
| `settings path` | Prints the three paths in effect: the settings folder, the live file (`current.toml`, `RFEA_CONFIG` included) and the read-only defaults file. |
| `settings save` | Writes the **live** file now; the log reports the path it was written to. |
| `settings save as <file>` | Writes a **snapshot** of the live settings to `<file>`. The live file stays `current.toml`, so later changes never touch the snapshot. |
| `settings save as` | Opens the **OS save dialog** (starting in `user_settings/`, filtered on `*.toml`, from `settings.toml`); the name it returns is sent as the same command. |
| `settings load <file>` | Applies every setting of `<file>` and rewrites `current.toml` with them, so the next start restores them and later changes keep going to `current.toml`. Loading `defaults.toml` is the reset path. |
| `settings load` | Opens the **OS open dialog** (starting in `user_settings/`, `*.toml`); the file it returns is sent as the same command. |

- `<file>` is used as typed when it is an absolute path; a bare name (or a relative path) is resolved
  inside the `user_settings/` folder, and `.toml` is appended when the name has no extension:
  `settings save as ada` writes `user_settings/ada.toml`.
- A path with spaces is quoted, like any other argument: `settings save as "C:\my profiles\ada.toml"`.
- `<file>` may not be the read-only defaults file: `settings save as defaults` fails with
  `invalid value "defaults" - expected a name other than the read-only defaults file`; saving to
  `defaults.toml` from the save dialog sends that same path, so the same refusal is printed. Loading
  it is allowed and is the "back to the defaults" path.
- Everything the application remembers lives in `current.toml` (see [Persistence](#persistence)); it is
  written on exit anyway, so `save` is for writing it while rFEA is still running - before taking a
  snapshot or editing it by hand, for example.
- The two dialogs are the GUI controls (`File ▸ Load user settings…` / `File ▸ Save user settings…`):
  the operating system's open/save dialog (`rfd`), starting in the settings folder and filtered on
  `*.toml`; the save dialog starts from `settings.toml`. `settings save` has no dialog and is typed
  into the console. (It used to be the `Settings ▸ Save Settings Now` menu item, which was removed.)
- Without a configuration folder (no `%APPDATA%`/`$HOME`, and no `RFEA_CONFIG`) every form fails with
  `settings are not available: this platform has no configuration folder`; the `File` menu items are
  disabled in that case.
- A file written by a newer rFEA is never overwritten, and `save` / `save as` say so instead of
  pretending; `load` refuses it too.

Effects: `SaveSettings` (`save`), `SaveSettingsAs(Option<PathBuf>)` (`save as`; `None` opens the OS
dialog), `LoadSettings(Option<PathBuf>)` (`load`; `None` opens the OS dialog).

### `quit`

```
quit
```

Closes the application (`AppExit::Success`). No confirmation, no save.

Effect: `Exit`.

## Planned (not implemented yet)

Reserved names, added to the list above only when the owning subsystem lands:

- `model member|material|section|support|load …` (the rest of `model/`; the nodes and beams land above)
- `solver run|results …` (needs `solver/`)
- `history` (reads the undo stack; the stacks themselves are in `src/command/history.rs`)
- `script run <file>` (needs the plugin/script host)
