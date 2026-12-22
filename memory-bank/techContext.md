# Tech Context

## Stack (as locked in `Cargo.lock`)

| Item | Value |
|---|---|
| Language | Rust, edition 2024 |
| Toolchain | rustc/cargo 1.100.1, pinned by `rust-toolchain.toml` (float-free) |
| Engine | bevy 0.20.1, `default-features = false` |
| GUI | bevy_egui 0.43.1 (features `render`, `default_fonts` only) -> egui 0.36.2 |
| Spreadsheet | egui_extras 0.36.2 (`TableBuilder` of the node table; no default features, no loaders) |
| Tiles | egui_tiles 0.17.1 (no default features - the 0.17 line is the one on egui 0.36) |
| Renderer | wgpu 30.0.2 |
| Math | glam 0.33.12 |
| CAD exchange | acadrust 0.6.9 (`parallel`), **MPL-2.0** - GPL-3.0 compatible; DXF ASCII/binary and native binary DWG, R12-R2018+ |
| File dialogs | rfd 0.18, **MIT**, `default-features = false, features = ["xdg-portal"]` - native IFileDialog / NSOpenPanel / XDG Desktop Portal |
| Triangulation | spade 2.15.1, **MIT OR Apache-2.0** - constrained Delaunay + Ruppert-style refinement behind `src/model/section/tessellation.rs`; its only new transitive crate is `robust` 1.2 (exact predicates), `std` feature only (no `serde`/`mint`) |
| License | GPL-3.0 |

Direct dependencies: `bevy`, `bevy_egui`, `egui_tiles` 0.17 (the tiled workspace), `winit` 0.30
(`default-features = false`, used for the
`Icon` type and `Window::is_maximized()`), `thiserror` 2.0.21 (`CommandError`), `anyhow` (app
boundary), `serde` 1 (feature `derive`) + `toml` 1.2 (`settings.toml` in `src/app/persist.rs`, the
**project document** `*.rfea` in `src/io/project.rs`, and
build-time parsing of `res/i18n/*.toml`), `acadrust` 0.6.9 (the DWG/DXF engine of
`file import` / `file export`; `render`, `import` and the other optional features stay off),
`rfd` 0.18 (the OS file dialogs of the same two commands and of `file open|save`;
`gtk3` and `common-controls-v6` stay off), and `spade` 2.15.1 (the constrained Delaunay
triangulation and its refinement of the section tessellation - see the `spade` gotcha below).
Build dependencies: `toml` 1.2 (i18n codegen, all targets)
and `winresource` 0.1 (Windows only, embeds the exe icon + version metadata). Everything else in the
lock file is transitive.

The project document is plain TOML in a `.rfea` file - no new crate: `serde` derives the schema,
`toml` parses and writes it, and `app::persist::write_text` is the shared atomic write (`.tmp` +
rename). A file from a newer `version` is refused, so the format can evolve without a converter
guessing.

## Bevy features enabled (and why)

Windowing + rendering only: `bevy_winit`, `bevy_window`, `bevy_render`,
`bevy_core_pipeline`, `bevy_pbr`, `bevy_mesh`, `bevy_image`, `bevy_asset`,
`bevy_camera`, `bevy_light`, `bevy_color`, `bevy_input_focus`, `bevy_picking`,
`mesh_picking`, `tonemapping_luts`, `ktx2`, `png` (runtime PNG decode for the window
icon), `zstd_rust`, `multi_threaded`, `x11`, `wayland`.

Input/logging are opt-in in Bevy 0.20, so `mouse`, `keyboard` and `bevy_log` are enabled
explicitly: without `mouse`/`keyboard` the `bevy_input::mouse`/`keyboard` modules (and
`MouseButton`, `KeyCode`, `AccumulatedMouseMotion`) do not exist at all.

Deliberately OFF: audio (no `vorbis`/`wav`/`mp3`), physics, gamepad (`gilrs`) and other
game-oriented plugins. Do not re-enable unless explicitly requested.

## Commands

```powershell
cargo check --all-targets                          # fast borrow/type feedback (primary loop)
cargo run                                          # playable dev binary (dynamic linking is default)
cargo run  --bin gen_app_icons                     # regenerate res/icons/app/rfea.{ico,icns}
cargo fmt --check                                  # formatting gate (must pass)
cargo clippy --all-targets -- -D warnings          # lint gate (must be clean)
cargo test                                         # unit + integration tests
cargo build --release --no-default-features        # release: opt out of dev-dynamic-linking
cargo add <crate>                                  # add deps; never hand-edit versions
```

## Build profiles

- `dev`: `opt-level = 1`, dependencies `opt-level = 3` + `debug = "line-tables-only"`
  -> smooth viewport while debugging, and Bevy's PDBs stay small so relinking
  `bevy_dylib.dll` is cheap. Only `rFEA` keeps full debug info (locals).
- `release`: `lto = "thin"`, `codegen-units = 1`, `strip = true`; build with
  `--no-default-features` (see the `dev-dynamic-linking` gotcha below).

## Platforms & constraints

- Targets: Windows (primary dev), Linux (x11 + wayland), macOS. No OS-specific code
  without a `cfg` gate.
- Open source only, GPL-3.0 compatible; no proprietary SDKs or fonts.
- Asset paths resolved relative to executable/workspace root - never hardcoded absolute.
- One resource root: `res/` (`ASSET_ROOT` + `AssetPlugin.file_path` in `src/app/mod.rs`); runtime
  asset paths are relative to it and packaged builds ship `res/` next to the executable.
- Error handling: `thiserror` in subsystems (`CommandError` in `src/command`), `anyhow` at the app
  boundary. Command failures are user-facing data, printed as console lines - not panics.
- Command-first is a hard rule (`.clinerules/40-command-first.md`): implement the command, then bind
  the GUI control to it. `docs/commands.md` is the authoritative command list and must be updated in
  the same change; a unit test compares it with `CommandRegistry`.
- `memory-bank/roadmap.md` is off limits (`.clinerules/00-ignore-folder.md`).
- `target/` and `Cargo.lock` are **excluded from every read and scan** (`.clinerules/00-ignore-folder.md`):
  build output and generated resolution data, not source. Dependency facts come from `Cargo.toml`;
  a resolved version from `cargo tree` / `cargo metadata`. Scan roots are `src/`, `res/`, `docs/`,
  `memory-bank/`.
- `memory-bank/activeContext.md` and `memory-bank/progress.md` are git-ignored (local notes).

## Gotchas

- **Screen-space picking is a projection, not a raycast**: `OrbitCamera::project(world, size, mode)` and
  `project_radius(...)` (`src/viewport/orbit.rs`) turn a world point into egui points measured from the
  *top-left of the viewport* (the camera renders the whole window, so that is the pointer's space), with
  screen `y` growing **down**. They build the matrix from the pose (`view_from_world` + the private
  `write_projection`) instead of the camera's `GlobalTransform`, which `PostUpdate` propagates a frame
  later - that is why the node rings sit on their markers during an orbit while the node tool's
  `GlobalTransform` read is documented as one frame late. `Projection::update` **panics on a 0 x 0
  viewport** (a minimized window), so `project` floors the size at one point; `get_clip_from_view` needs
  the `CameraProjection` trait, which `bevy::prelude` already brings (no explicit import).
- **A brand-new `egui::Area` is painted from the *second* pass on**: the first pass only lays it out, so
  its reported rect is still the area's default position *and* `output.shapes` holds none of its drawing -
  a headless paint test of an area-based overlay (`selection_menu::draw_menu`, the gizmo, the status bar's
  radius popup) needs a warm-up frame before it can read the text, the rect or click an item; and
  `egui::Context::run_ui` runs the multi-pass loop for you. A hand-rolled popup is
  `egui::Area::new(id).order(Order::Foreground).fixed_pos(..)` +
  `egui::Frame::menu(ui.style())` (or `Frame::popup`), with `gizmo::context_menu_style` swapped into the
  *global* style for the pass (and restored right after) so the user's contextual-menu colours, opacity and
  font size apply.
- **`bevy_picking`/`mesh_picking` are enabled but unused**: the node markers are picked in screen space
  (a 10 cm sphere at 9 m is a couple of points wide, which a mesh ray has no tolerance for), so a new
  picking feature should not reach for them without measuring that first.
- **`CommandContext` is `Clone`, not `Copy`**: it carries the whole `Selection` by value (two `BTreeSet`s,
  so the `toggle` form can compute its answer); the model stays borrowed (`&'a Model`). Struct
  update (`CommandContext { selection, ..context_of(..) }`) still works because the base is an owned
  rvalue; every handler takes `&CommandContext`.
- **The selection overlay paints through a `LayerId`, not a widget**: `ctx.layer_painter(LayerId::new(
  Order::Background, ..)).with_clip_rect(area)` plus `Painter::{circle_stroke, line_segment,
  layout_no_wrap, galley(pos, galley, fallback_color)}`. `bevy_text`/`bevy_ui` are **not** in the Bevy
  feature list, so there is no 3D text: an egui overlay is the only way to print an id over the viewport,
  and the id is painted with **no background** (no `rect_filled` - the viewport shows through). The rings
  read their extra diameter and colour from `NodeDisplay` (`nodes hover|selection diameter|color`); the
  radius is the marker's on-screen radius plus half that extra diameter. A beam's highlight is a
  `line_segment` (`Shape::LineSegment`, *not* `Shape::Path`) whose width is the member's on-screen width
  plus the `beams hover|selection width`, and a selected beam also gets its id at the midpoint and its
  **local gizmo**: three arrows from its start node (`x` along the member, `y` the reference axis the
  orientation angle turns, `z = x × y`), each `beams gizmo size` points of screen, in the same fixed
  x/y/z palette as the corner gizmo (`gizmo::frame_color`). **Project the tip, do not dot the
  direction against `camera.basis()`**: the dot is the perspective tangent at the screen centre only,
  so a gizmo built from it leaves the member as soon as the view is turned and the member is
  off-centre (`the_x_axis_lies_on_the_member_it_describes` pins it). The world length is the one
  `project_radius` draws the setting long at the origin, so the gizmo keeps its screen size at any
  zoom and collapses when an axis points at the viewer. The **mid handle** of the middle snapping
  is a `Shape::closed_line` outline (a small triangle, `TRANSPARENT` fill) in the node hover colour,
  stroked with the thin `HANDLE_STROKE` (`1.5` pt) line - thinner than a highlight (`nodes hover
  diameter`) -
  `beams middle size` points across (`16` by default, `0` draws nothing) - an outline, not a ring,
  because it marks a point on a member and not a marker. The **snap handle** of the beam snapping is
  the same idea twice: two closed-line triangles meeting at the captured point, an hourglass `beams
  snap size` tall (`16` by default, `0` draws nothing), so a paint test reads two closed paths of
  three points each, both with an empty fill.
  Headless paint tests read `ctx.run_ui(..).shapes` (`Shape::Circle`,
  `Shape::Rect`, `Shape::Text`, `Shape::LineSegment`) exactly like the gizmo's - and `PathStroke` is not
  `Copy`, so a test that inspects a stroke must borrow it.
- **The status bar's idle read-out is `Select`** (`status_select`), not `Ready`: the pointer is in the
  select mode whenever no tool is armed, so the strip names that mode instead of a neutral word.

- **Stale artifacts after restoring a file with `Copy-Item`**: `Copy-Item` stamps the destination with
  the *source's* timestamp, so a restored file can be older than the last build and Cargo then reuses
  the artifact it already has - the binary silently lacks the change. Telltale sign: the code is
  present but the build reports it as `unused` / `dead_code`. Touch the file
  (`(Get-Item $p).LastWriteTime = Get-Date`) or run `cargo clean -p rFEA` and rebuild. Never judge a
  change by `cargo run` alone; `cargo check --all-targets` after touching is the reliable gate.
- Bevy 0.20 / egui 0.36 signatures differ from older training data: when unsure, read the
  crate source in `~/.cargo/registry/src/` instead of guessing.
- `dev-dynamic-linking` (`Cargo.toml`, **default**) turns on `bevy/dynamic_linking`, so the dev
  binary needs `bevy_dylib.dll` next to it (`cargo run` handles that). Never pass
  `--features bevy/dynamic_linking` by hand and never mix flagged/unflagged builds: the feature
  changes `bevy`/`bevy_internal`/`bevy_diagnostic` unit hashes, so each switch recompiles those
  crates and relinks the 83 MB dylib (+ its PDB). Release: `cargo build --release
  --no-default-features`; `src/main.rs` has a `compile_error!` guard if this is forgotten.
- `WindowResolution` is **not** in `bevy_window::prelude`; import it from `bevy::window`.
  `new(u32, u32)` / `From<(u32, u32)>` take **physical** pixels (no f32 tuples);
  `set_physical_resolution(w, h)` changes the size of a live window, `set(w, h)` takes points.
- Persistence (`src/app/persist.rs`): save on exit + max once per second, atomically (`.tmp` +
  rename). Bevy keeps `Window::position` (`WindowPosition::At`) and `Window::resolution` in sync with
  the real window, but `Window::maximized` is only a *request* - the truth is
  `WINIT_WINDOWS … get_window(entity).is_maximized()` (`bool`, not `Result`, in winit 0.30.13),
  which needs a `NonSendMarker` system. `Window::set_maximized(..)` is applied by
  `changed_windows` on the next frame, never at creation. `Monitor` components
  (`physical_position`, `physical_width/height`) are spawned in `about_to_wait` *before* the first
  `app.update()`, so `Startup` systems can clamp a restored position against them.
- `egui::Color32` implements `Default` but not serde (its `serde` feature is off): the settings file
  stores colors as `#RRGGBB`, or `#RRGGBBAA` while translucent, through `app::settings::hex_color`;
  `settings::parse_hex` is the single implementation of the syntax and accepts both forms.
- **`Color32` stores *premultiplied* bytes**: `r()`/`g()`/`b()` are scaled by the alpha. Use
  `to_srgba_unmultiplied()` whenever the unmultiplied channel matters (`format_hex`, the colour
  dialog's `R`/`G`/`B` fields, `model group color`'s bytes, a Bevy `Color::srgba_u8`) and
  `Color32::from_rgba_unmultiplied` to build one. The conversion rounds, so a translucent colour can
  read back ±1 in a channel after a hex round trip (that is egui's own behaviour); opaque colours are
  exact. Bevy materials take the unmultiplied colour and need `AlphaMode::Blend` when it is
  translucent.
- `Panel::default_size` is laid out ~11 points larger than the rect `show()` reports, so mirroring
  the measured panel size every frame shrinks it by that margin per frame: the console write-back
  only runs while the pointer is down (a drag).
- **`Frame::show` returns the rect of its *content*, not the panel's**: a docked panel whose content
  is narrower than the panel reports a smaller rect than it occupies, and a size mirrored back from it
  collapses the panel to its `size_range` minimum (that is exactly how the tool bar "moved instead of
  resizing"). Fill the panel first - `ui.set_min_size(ui.available_size())` at the top of the panel
  closure - so the reported rect is the panel's own; the tool bar's drag test
  (`dragging_the_inner_edge_resizes_the_panel`) pins it headlessly.
- **Content wider than the panel pins the reported width too**, which is the same bug from the other
  side: a body wider than the panel (the old `Grid` was ~302 points wide whatever the panel did) keeps
  the rect at 302 while the panel shrinks to 240 - the edge stops moving and the released width is the
  content's, not the panel's. Rules: **no inner margin on the *panel* frame** (put the padding in an
  inner `Frame`, or the reported rect is short by the margin), and **keep the body's width bounded**:
  a `ScrollArea` shield (`both`/`horizontal`) reports its own rect, but its content ui is *infinitely*
  wide, so hand the inner body the width it really has (`ui.set_max_width(w)`) instead of letting it
  read `available_width`; and an `egui_extras` `TableBuilder` keeps its rect only when **every column is
  `clip(true)`** - a `remainder` column otherwise remembers the widest cell it ever held
  (`TableState::load` uses `max_used` unless the column clips) and the sheet can never shrink again.
  `node_table::width_update` decides keep / resize / collapse,
  `the_edge_follows_the_pointer_and_keeps_the_released_width` pins the drag headlessly, and
  `the_body_is_drawn_inside_the_panel_it_belongs_to` reads the painted well's *visible* width (the
  painted rect against its clip rect) - that is what catches a body handed an infinite width.
- **A `DragValue` cannot be committed on its release frame from a freshly seeded value**: egui writes
  into the value it is given only on the frames it is *dragged* (the precise in-progress value lives in
  `ui.data`), so `drag_stopped()` sees a local that still holds what the field was seeded with - the
  `Nodes` frame's size field therefore queued `nodes size 10` after every drag. Keep the value across the
  gesture in widget state (`SidebarPanel::node_size`, like the node table's `NodeDraft`), commit it on
  `drag_stopped() || lost_focus()`, and drop the draft so the field follows its resource again.
  `dragging_the_size_field_queues_the_dragged_value_once` pins it.
- **A `ScrollArea` keeps its content at least `min_scrolled_size` (64 pt) wide**: a horizontal scroll
  area used as the shield of a docked panel therefore stops that panel at 64 + its margins before it can
  reach a collapse threshold - `min_scrolled_width(0.0)` is what lets the edge travel to the window edge.
- **A `horizontal_wrapped` row cannot measure a group built from a nested `ui.horizontal`**: the child
  layout is handed the rest of the line and simply overflows, so the widget that does not fit is clipped
  behind the frame edge instead of moving to the next line. Decide the row explicitly: measure what it
  needs - `Painter::layout_no_wrap` for the labels (it takes `&self`; `Fonts::layout_no_wrap` needs
  `&mut`) and `spacing().interact_size` for the controls - and lay the one-row or two-row layout out
  yourself. `nodes_frame`'s `style_row_width` does it for the `Style` group; the two layout tests
  (`the_style_title_heads_one_row_that_holds_both_controls`,
  `a_narrow_bar_drops_the_colour_under_the_size_instead_of_clipping_it`) pin both branches headlessly.
- **A row must never treat its own edit as a change of the model (STRICT)**: `NodeDraft::source` is the
  model state the row was *taken from*. `node_row` refreshes the draft in two cases only - the row
  equals the model (then it adopts it as the source) or the row is clean and the model moved on (undo,
  another command) - so a value being typed or dragged, and a fill whose command is still on its way to
  the dispatcher, survive the next frame. Writing `source = draft.position` after a commit is what made
  a cell impossible to edit: the next frame saw `source != model`, refreshed the row and dropped the
  typed value one frame after every keystroke. A commit is a command only when the value really
  changed, so the fill asks the **model** (does it still need this value?) rather than the draft, and a
  click that merely moves the focus logs nothing.
  `a_value_typed_into_a_picked_cell_fills_the_picked_cells` drives the sheet with real pointer and key
  events (`Sheet` harness: `click`, `type_value`) and pins the whole gesture - pick two cells with
  `Ctrl`, click one of them again, type `7`, press `Enter` - including the two `model node move` lines.
- **A committed value fills the picked cells *and* the 3D selection** (`filled_column`): a picked cell
  takes the value in its own column, and when the edited row is one of the nodes selected in the 3D view,
  **every** selected node takes the value of the edited column (keeping its own other coordinates) - one
  `model node move` per node, with a node named by both rules still written **once**. Where a target
  starts is `start_of`: the row's draft only while it holds an edit the model has not taken, else the
  model's own position - a row scrolled out of view holds a draft of any age, and a stale position would
  undo whatever moved the node meanwhile. Nodes the model already holds the value of get no line.
  Pinned by `every_selected_node_takes_the_value_typed_into_a_selected_row`,
  `a_row_outside_the_selection_edits_only_itself` and the end-to-end
  `a_value_typed_into_a_selected_row_moves_every_selected_node`.
- **A picked cell lights its own field, never the cell rectangle (STRICT)**: the picked look is the
  `Nodes` frame's `Size` field look - a rounded plate, a ring and readable lettering. `picked_cell_style`
  dresses the *cell ui's* widget visuals (`widgets.inactive` **and** `widgets.hovered`, so the highlight
  survives a pointer elsewhere) with `colors.background_highlighted` as the fill,
  `chrome::foregrounds(background_highlighted).hovered` as the ring and
  `chrome::foregrounds(background_highlighted).strong` as `override_text_color` - derived, so a light
  highlighted colour letters itself dark. The field must **hug its value** (`ui.add(number(..))`, *not*
  `add_sized(ui.available_size(), ..)`), or the plate spans the whole column; a click in the padding still
  edits the cell through the cell's own response.
- **`TableRow::set_selected` paints a *row*, never a cell (and its text colour is `selection.stroke`)**:
  `egui_extras`' `StripLayout` fills a `CornerRadius::ZERO` rect over every cell of a selected row with
  `visuals.selection.bg_fill` and sets `override_text_color = selection.stroke.color`. That is exactly what
  the sheet wants for the row of a node selected in the 3D view (`node_row`), so the table sets
  `selection.bg_fill = colors.background_highlighted` **and** `selection.stroke = Stroke::new(1.0,
  chrome::foregrounds(background_highlighted).strong)` - with `Stroke::NONE` a chosen value vanished, which
  is the bug the picked-*cell* look exists to avoid. A picked **cell** still uses `picked_cell_style` on its
  own field: the flat row rectangle would hide the field and the number it holds.
  `a_picked_cell_lights_up_its_field_and_keeps_its_value` pins the plate (rounded, narrower than the
  column, inside the row), the derived lettering on a light plate, and that a click in the cell padding
  still starts the edit; `a_node_selected_in_the_3d_view_is_chosen_in_the_sheet` pins the row band (one per
  column, two rows apart when the node between them is not selected).
- **`egui_extras`' built-in row hover never fires in a table whose cells hold widgets**: `TableBody::row`
  stores the hovered row index from `row.response().hovered()`, but a `DragValue`, a clickable `Label` or a
  `Button` is the widget *under* the pointer, so the cell response is not `hovered` - and `TableRow` has no
  public response accessor either. The node table therefore tracks it itself: `NodeTablePanel::hovered_row`
  (through `TableData::hovered_row` / `RowContext::{hovered, next_hovered}`), read from the **cells' own
  widgets** (`ui.add(..).hovered()` plus the cell response for the padding) - the section sheet also
  ORs the whole `row.response().hovered()` (the union of the cell responses), so a hover-only
  `.selectable(false)` label leaves the cell as the hovered widget - and fed back with
  `row.set_hovered(..)` on the next pass - a row has to know it is hovered *before* its cells exist, because
  the flag only dresses the cells added after it. One pass of lag, which is what egui's own hit test has.
  The band itself is `visuals.widgets.hovered.bg_fill` (the highlighted surface at `HOVER_ALPHA` 0.55, not
  the theme's grey, which disappears into the well), and a **chosen** row keeps its chosen colour
  (`egui_extras` paints hovered only when the row is not selected).
- **A control inside a panel with a draggable edge does not letter itself with the edge colour**: the panel
  installs `colors.drag_edge` as `widgets.hovered/active.fg_stroke` (that is the stroke `egui::Panel` paints
  its resizable edge with), and a hovered `Label`/`Button`/`DragValue` then *texts* itself in that colour -
  the node table's id cell did. The table body puts the resting stroke back (`widgets.hovered/active.fg_stroke
  = widgets.inactive.fg_stroke`), so hovering lights a background and never repaints lettering. Pinned by
  `hovering_a_row_lights_its_band_and_leaves_the_id_lettering_alone`.
- **A table cell used as a control needs `.selectable(false)`**: `egui::Label::new(text).selectable(false)
  .sense(egui::Sense::click())` is a plain click target; with the default `selectable` the label behaves like
  selectable text (an I-beam and a text cursor) instead of a control. The node table's **id cell** is one:
  it queues `select node <id>` (`Shift` → `select node <id> toggle`), which is the same line the 3D view
  queues, so the two views share one selection. `RowContext::shift` is read apart from the cells' `additive`
  (`Ctrl` *or* `Shift`) because the node selection is the view's and uses `Shift` alone.
- **A picked cell fills through the draft, like a drag**: the value a `DragValue` commits on
  `drag_stopped() || lost_focus()` is written into the target rows' drafts and becomes one
  `model node move` line per node (`filled_column`), so a fill is undoable per node and the rows show the
  new values before the dispatcher runs. The typed cell needs its own line too: it already carries the
  value in its draft while its model still holds the old one.
- **A click anywhere in a cell edits it**: a `DragValue` only covers its own text, so `node_row` keeps
  the cell's response too and calls `request_focus` on the drag value when the *cell* was clicked -
  without it, only the few points on the number itself started an edit.
- **Text inside a draggable panel is never `.strong()`**: `RichText::strong()` resolves to
  `Visuals::strong_text_color()` = `widgets.active.fg_stroke.color`, and the panels that paint a drag
  edge install that stroke as the *drag edge colour* on their root `Ui`. So a `.strong()` label inside
  the node table (its `# x y z` header was one) comes out in the edge colour, and a hovered control's
  glyph would too. Labels take the surface's `override_text_color` (`chrome::intermediate` /
  `chrome::section` set it); `chrome::collapsible` paints its title with explicit `foregrounds`.
  Pinned by `no_text_in_the_table_is_painted_in_the_drag_edge_colour`.
- UI font size: `Style::text_styles` is a public `BTreeMap<TextStyle, FontId>`; rebuild it from
  `egui::style::default_text_styles()` (Body/Monospace 13, Small 9, Heading 18) scaled by
  `FontSettings::menu_scale()` (the menu size; the console has its own `console` size). `TextStyle`
  and `FontId` are `Clone` but **not** `Copy`. Apply through `Context::all_styles_mut` (mutates the
  dark *and* light styles) and only when the size actually changes - `ui::fonts::apply_font_size`
  guards that with a `Local<Option<f32>>`. The app bar height is `bar_height(fonts)` (13 pt text ->
  24 pt bar) so it grows with the chosen menu size.
- `DirectionalLight` uses `shadow_maps_enabled` (default `false`), not `shadows_enabled`.
- **A dev binary needs the toolchain's `std` beside it**: `bevy/dynamic_linking` links a `dylib`, and a
  `dylib` crate shares the toolchain's dynamic `std`, so `rFEA.exe` *and* `bevy_dylib.dll` import
  `std-<hash>.dll` (it lives in `<sysroot>/lib/rustlib/<target>/lib`, never in `target/`). `cargo run`
  works only because cargo puts that folder on the child's `PATH`, so a directly launched exe died with
  `std-<hash>.dll not found` before `main`. `build.rs::copy_runtime_dlls` copies it into the profile
  folder (`PROFILE` names the ancestor of `OUT_DIR`); the file name carries the toolchain hash, so a new
  toolchain rebuilds the script and the copy follows.
- **A `ResMut` borrow marks a resource changed, not a value change (STRICT)**: Bevy sets the
  change tick on the *mutable deref*, so a setter like `selection.set_hovered_node(..)` marks
  `Selection` changed even when the value is the same. `select_tool` called the two hover setters
  every frame, which made `Selection::is_changed()` true on every frame - and the move ghost, whose
  rebuild hangs on that signal, was despawned and re-spawned every frame, after Bevy's transform and
  visibility propagation, so it never survived to be drawn. Guard the **call**
  (`next != current && selection.set_hovered_node(next)`), never rely on "nothing changed" inside
  the setter. The same trap applies to every resource a derived scene watches (`Model` is the safe
  one: only the command bus writes it, and only on a real change).
- **A scene spawned from `PostUpdate` is invisible on the frame it appears**: Bevy propagates
  `Transform` and computes `ViewVisibility` in `PostUpdate`, before the commands a `PostUpdate`
  system queues are applied, so an entity spawned there renders at the identity transform (or not at
  all) - and with the reactive shell asleep, nothing may draw the next frame either. Spawn and hide
  scene entities from `Update` (the move ghost's `rebuild_ghost` / `hide_moved_geometry` do), and
  write `RequestRedraw` whenever they change.
- **`AssetPlugin::file_path` must be absolute**: Bevy's `get_base_path()` prefers `BEVY_ASSET_ROOT`,
  then `CARGO_MANIFEST_DIR` (only `cargo run` sets it), then the executable's folder - so a relative
  `res` lost every shader when the binary was launched on its own. `app::asset_root()` picks `res/` beside
  the executable when it exists, else the workspace copy in debug builds.
- Legacy event APIs are gone: use `MessageWriter<RequestRedraw>` (`write`), `MessageReader`.
  `RequestRedraw` is registered by `WindowPlugin`; winit consumes it after `Update`. **A frame is only
  presented when one is written**: egui's `request_repaint()` reaches the loop as
  `WinitUserEvent::WakeUp` (`bevy_egui-0.43.1/src/input.rs`), which wakes the app without putting a
  frame on screen - so `ctx.request_repaint()` is not a repaint.
- Swapchain latency: `Window::default()` is `PresentMode::Fifo` (a ~3-frame queue) with
  `desired_maximum_frame_latency: None`, and `bevy_render` substitutes `2`
  (`DEFAULT_DESIRED_MAXIMUM_FRAME_LATENCY`) - that is 2-3 vsyncs of lag on every frame. `AppShellPlugin`
  sets `present_mode: PresentMode::AutoVsync` (FifoRelaxed -> Fifo, paced, no tearing) and
  `desired_maximum_frame_latency: Some(NonZero::<u32>::MIN)` (= 1, no `.unwrap()`); `persist`'s window
  systems only touch position/resolution/maximized, so those two fields survive a load.
- `UpdateMode` (bevy_winit): `reactive_low_power(wait)` is `Reactive { react_to_device_events: false, .. }`
  and `UpdateMode` derives `PartialEq`, so a system may compare and swap it. The runner only updates
  once the previous redraw was processed (`ran_update_since_last_redraw`), which is the coalescing a
  drag feels; the shell switches `focused_mode` to `Continuous` while a pointer button is held
  (`ButtonInput::any_pressed([Left, Right, Middle])` - it takes an explicit list in 0.20) or
  `EguiWantsInput::is_using_pointer()` is true, and restores the low-power mode on release.
- **`ButtonInput::clear()` only drops the *just* states** (`just_pressed` / `just_released`); it keeps
  `pressed`. A headless test that presses the same key twice therefore has to call `reset_all()` (or
  release it first) - otherwise the second `press` inserts nothing, the key never reaches
  `just_pressed`, and `ShortcutChord::pressed` sees no key at all. `src/shortcut/mod.rs`'s `press_with`
  does it; the bug looks like "the rebound chord does not fire".
- A bevy system parameter struct needs `use bevy::ecs::system::SystemParam;` for the **derive**: the
  prelude does not re-export it, and the error ("cannot find derive macro") points at a similarly named
  attribute instead.
- `EguiWantsInput`: `wants_pointer_input()` is `is_using_pointer() || (pointer over egui && !any_down)`,
  so it is **false** while a button is down away from an egui area - use `is_using_pointer()` (a widget
  is being dragged) for gesture detection, `wants_pointer_input()` for "the camera must ignore the
  pointer". It is written in `PostUpdate`, so `Update` reads the previous frame's value; the
  `enable_absorb_bevy_input_system` (which clears Bevy's `ButtonInput` under egui) is **off** by default
  and stays off, so `ButtonInput<MouseButton>` is still valid inside a dialog.
- `egui::Modal` defaults: `backdrop_color` is `black_alpha(100)` over the whole viewport and the frame is
  `Frame::popup` (`popup_shadow` = offset `[6, 10]`, blur 8, alpha 96). `Modal::frame(..)` replaces it, so
  every dialog is drawn with `ui::modal_drag::modal_frame(ctx)` (shallow shadow, everything else kept).
- `Msaa`/`Cascades` are auto-inserted required components - do not spawn them by hand.
- Primitives convert into meshes directly (`impl From<Cuboid> for Mesh`) or via
  `.mesh()` builders; both `Cuboid` and `Sphere` live in `bevy_shape`.
- Bevy 0.20 has **no** `Window::icon` and **no** `WinitWindows` non-send resource: winit
  windows live in the `bevy::winit::WINIT_WINDOWS` thread-local. To touch them, take a
  `bevy::ecs::system::NonSendMarker` param (pins the system to the main thread) and call
  `WINIT_WINDOWS.with_borrow(|w| w.get_window(entity))`. `NonSend<WinitWindows>` panics.
- **Moving the OS cursor is the same route** (`viewport::beam_tool::magnetize_cursor`):
  `window.set_cursor_position(winit::dpi::LogicalPosition::new(x, y))` takes **logical points in the
  client area** - exactly the space `OrbitCamera::project` returns and `Window::cursor_position()`
  reports, so no conversion is needed - and lands on `ClientToScreen` + `SetCursorPos` on Windows.
  winit 0.30.13 returns `Result` (Wayland refuses a warp unless the cursor is grabbed, so drop the
  error with `let _ =`), the `winit` in `Cargo.toml` is the same 0.30.13 instance `bevy_winit` uses
  (one entry in `cargo tree -i winit`: no type mismatch on `Position`), and `maybe_wait_on_main` is a
  plain call on Windows. **Round-trip guard:** the warp is rounded to whole pixels, so the pointer
  lands a fraction of a point off its target and a plain "is it on the node?" test would warp again on
  every frame, keeping the reactive shell from ever sleeping - compare with a margin (`MAGNET_REST`
  1 pt) instead. A `SetCursorPos` post its own `WM_MOUSEMOVE`, which wakes the app for exactly one
  more frame; that frame lands inside the margin, so there is no loop.
- **Hiding the OS pointer** (the creation crosshair, `ui::tool_cursor`) goes through
  `bevy::window::CursorOptions.visible` on the primary window entity - **`egui::CursorIcon::None` is
  not an option**: `bevy_egui`'s `egui_to_winit_cursor_icon` has no arm for it and falls back to
  `SystemCursorIcon::Default`, so the pointer stays on screen. `bevy_winit::system::changed_cursor_options`
  reacts to `Changed<CursorOptions>` and calls `set_cursor_visible`, so the flag must be written **only
  when it really flips** (a write every frame keeps the reactive shell from sleeping). A size- and
  colour-configurable crosshair therefore has to be *painted* by the app, with the system pointer hidden
  underneath it.
- Runtime icon path: `Icon::from_rgba` needs RGBA8, so decode the embedded PNG with
  `Image::from_buffer(.., CompressedImageFormats::NONE, ..)` then
  `Image::convert(TextureFormat::Rgba8UnormSrgb)`. It only sets `ICON_SMALL` (title bar /
  taskbar); Explorer and Alt+Tab read the `.ico` embedded in the exe by `build.rs`.
- `build.rs` skips icon embedding with a `cargo:warning` when `res/icons/app/rfea.ico` is
  missing, so a fresh checkout can bootstrap (generate, then rebuild).
- i18n codegen (`build.rs`, `build-dependency toml`): every `res/i18n/*.toml` becomes a `static
  Translations` table in `$OUT_DIR/translations.rs` (+ `EN`/`FR`, `all()`), which `src/i18n/mod.rs`
  `include!`s. `en.toml` is the canonical key set; another language with a missing/extra key fails the
  build. `cargo:rerun-if-changed=res/i18n`; **nothing is read or parsed at runtime** - selecting a
  language is a `match` to `&'static Translations`, reading a string is a field load.
- `bevy_egui` 0.43 is built with `default-features = false, features = ["render", "default_fonts"]`;
  clipboard, `open_url` and the bevy_ui/picking integration stay off.
- **`egui_tiles` is pinned by egui**: 0.17 depends on egui 0.36 (bevy_egui 0.43's version), 0.18 needs
  0.37 and 0.19 needs 0.38 - a later line would resolve a second egui. Keep `default-features = false`:
  the crate's serde format keys maps by `TileId`, which TOML cannot hold, so the app persists its own
  flat `[tiles]` schema (`TilesFile`).
- **The tiled workspace** (`src/ui/tiles.rs`): `Tree::ui` fills the `Ui` it is given and records every
  visible pane in `Tiles::rect` (only after the call - read the rects afterwards). Panes are wrapped in
  tabs by `SimplificationOptions::all_panes_must_have_tabs`, so a pane always has a tab to drag. The
  behavior's `pane_ui` is a no-op: `tiles_panel` publishes each pane's rect as `PaneSlot::At` and the
  panel systems draw their own bodies; `PaneSlot::Unmanaged` is the fallback the headless tests use.
  `Behavior::on_edit` fires for tab clicks, drags and separator resizes - convert the tree with
  `file_from_tree` and persist only when the file really changed. A pane whose tab is inactive has no
  rect; hiding is `console hide`/`sidebar hide`/`properties hide` (no close button, which would delete
  the tile). A pane stacked in a column - the properties panel under the tool sidedock - is sized
  *across* the workspace by `LayoutRequest::Width` (the nearest horizontal split above it), not by its
  own vertical split.
- **The 3D camera renders a sub-viewport**: `apply_viewport_to_camera` writes `Camera.viewport` in
  physical pixels from `TilesView` and sets `is_active = false` while the 3D pane has no rect (a
  zero-size viewport panics `Projection::update`). On a viewport change it also re-derives the
  `Projection` for the pane's logical size and writes `Camera.computed.clip_from_view`: `camera_system`
  may already have run for the previous viewport in this `PostUpdate`, so without that the first frame
  after a resize would render with the old aspect. The **grid** reads the same
  `camera.computed.clip_from_view` (`grid::grid_matrix`); a grid matrix rebuilt from the window makes a
  parallel view's ground lines diverge from the members. `sync_grid` therefore runs in `PostUpdate`
  after `CameraUpdateSystems` and `EguiPostUpdateSet::EndPass`, never in `Update`. Every `Query<&mut Camera>`/`(&Camera, ...)` in the
  app filters `With<Camera3d>`: `WindowClear` is a second, `Camera2d` camera ordered `-1` that clears the
  whole window with `GuiColors::background_frame`, since the 3D pass only writes its own viewport and
  the gaps between panes would keep older frames otherwise. A third, `EguiHost` `Camera2d` ordered `+1`
  owns the egui context (`PrimaryEguiContext`, no clear): `EguiGlobalSettings::auto_create_primary_context`
  is turned off, because the first camera found would otherwise host the UI - the clearing camera draws
  it *before* the 3D scene (hiding the overlays) and the 3D camera would clip it to its pane. Screen-space
  helpers take the pane rect:
  `OrbitCamera::project` measures from the pane's top-left, `Camera::viewport_to_world` already subtracts
  the camera viewport min from window points.
- **The UI pass must run before the light cascades (Bevy 0.20 renderer panic)**: `prepare_lights` does
  `light.cascades.get(&view).unwrap()` (`bevy_pbr-0.20.1/src/render/light.rs:1922`) for every extracted
  `Camera3d` view, while `build_directional_light_cascades` (`bevy_light/src/cascade.rs`) records a
  cascade only for a camera whose `Camera::is_active` is `true`. A camera switched on *after* that
  system ran (and before extraction) therefore panics, followed by
  `main_opaque_pass_3d_node: InvalidViewQuery`. `UiPlugin` (`src/ui/mod.rs`) orders
  `EguiPostUpdateSet::EndPass` **before** `bevy::light::SimulationLightSystems::UpdateDirectionalLightCascades`,
  because `apply_viewport_to_camera` lives in that pass and `is_active`/`Camera.viewport` must be final
  for the frame before the light systems read them. This is exactly the startup path: the 3D pane gets
  its rectangle one frame after the window opens, and frame 1 leaves the camera inactive. Never remove
  that constraint; a new light with `shadow_maps_enabled` keeps needing it.
- **A tile separator is drawn in `drag_edge` only while it is dragged** (`TilesBehavior::resize_stroke`
  in `src/ui/tiles.rs`): `ResizeState::Idle` *and* `Hovering` take `background_frame`. A hover highlight
  is one `vline`/`hline` spanning the whole parent container - a bar the height (or width) of the
  workspace exactly at the edge the pointer rests on, which reads as an artifact: the profile's
  `drag-edge` colour can be anything (an orange line beside the console at launch came from `#EE2525`).
  egui_tiles still sets `ResizeHorizontal`/`ResizeVertical` on hover, so the edge stays discoverable.
- **`Context::is_pointer_over_egui` does not see the background-layer tile tree**: for a background
  layer it returns `!root_ui_available_rect.contains(pointer)`, and bevy_egui's root ui covers the
  window, so `EguiWantsInput::wants_pointer_input()` is only true while egui is actually dragging. The
  tiles publish `UiPointerCapture` themselves (everything in the tiled area except the 3D pane body, so
  tab bars and separators capture too).
- egui 0.36 has **no** `TopBottomPanel`/`SidePanel`: build a root `Ui`
  (`Ui::new(ctx, id, UiBuilder::new().layer_id(LayerId::background()).max_rect(rect))`) and show
  `egui::Panel::{top,bottom,left,right}(id)` inside it. `ui.close()` replaced `close_menu`, and the
  color pickers live in `egui::widgets::color_picker` (`color_edit_button_srgba`, `Alpha`).
- `Panel` resizing: `.resizable(true)` is **off by default** for top/bottom panels; `.show()`
  returns `InnerResponse` whose `.response.rect` is the outer rect (size read-back). egui persists
  the panel rect in `PanelState` keyed by panel id, so salt ids per dock side. The resize handle
  width is `Style::interaction.resize_grab_radius_side` (3 by default), read from the **parent**
  ui and registered after the contents; set it on our own root `Ui` with `root.style_mut()`.
- `TextEdit` caret control (`prompt` history recall) needs
  `egui::TextEdit::load_state/store_state` + `egui::text::CCursorRange::one(egui::text::CCursor::new(n))`;
  `CCursorRange` is not re-exported at the egui crate root. `Context::is_pointer_over_egui()` does
  not see background-layer panels - use the app's `UiPointerCapture` instead.
- Bevy 0.20 shaders ship as WESL (`.wesl`). Plain `.wgsl` still loads through the asset server, but
  the `#{MATERIAL_BIND_GROUP}` substitution only happens for WESL, so custom materials must bind
  `@group(3)` (`bevy::pbr::MATERIAL_BIND_GROUP_INDEX`) explicitly.
- `AlphaMode` lives in `bevy_material`: `bevy::material::AlphaMode` is the public path, while
  `bevy::pbr::AlphaMode` is a *private* re-export (an `use` of it fails with "enum is private").
- `Projection` implements neither `PartialEq` nor `CameraProjection`: to obtain its matrix, `match` on
  `Projection::{Perspective, Orthographic, Custom}` and call
  `CameraProjection::{update, get_clip_from_view}` on a clone. `Projection::update` **panics** on a
  0×0 viewport (a minimized window), so guard the size first.
- A material fragment shader may write `@builtin(frag_depth)` (the grid does, to sit at the plane's real
  depth); with `AlphaMode::Blend` Bevy disables depth *writes* and keeps the depth *test*, which is what
  a transparent full-screen effect wants. Remember `NoFrustumCulling` for clip-space geometry.
- `ClearColor` does not implement `PartialEq`; compare its `.0` (`Color`) in tests.
- Running the built exe directly does **not** find `res/` (the asset root is the exe directory);
  set `BEVY_ASSET_ROOT` (or start it through `cargo run`, which sets `CARGO_MANIFEST_DIR`).
- **`acadrust` 0.6.9** (crates.io, docs.rs, MPL-2.0): `DxfReader::from_file(path)?.read()` /
  `DwgReader::from_file(path)?.read()` answer a `CadDocument`; `doc.entities()` iterates
  `&EntityType` (block/`BlockEnd` filtered out) and `doc.add_entity(EntityType) -> Result<Handle>`;
  layers are `doc.layers: Table<Layer>` (`get`, `contains`, `names`, `add`, `add_or_replace`,
  `add_or_replace` is what the exporter wants so a group named like the built-in `0` layer works);
  the drawing unit is `doc.header.insertion_units` (the `$INSUNITS` code); writing is
  `DxfWriter::new(&doc).with_version(DxfVersion).write_to_file(path)` or
  `DwgWriter::write_to_file(path, &doc)` (the DWG release is `document.version`; the
  DXF writer takes the same value through `with_version`). `io::DrawingVersion` maps the
  seven export releases (`2018`…`R14`) to `DxfVersion::AC1032`…`AC1014`, and every one of
  the 14 format/release combinations round-trips through the crate. Entity fields read directly:
  `Line::{start,end}.common.layer`, `LwVertex.location` + `LwPolyline::elevation`,
  `Vertex3D.location`, `Vertex3DPolyline.position`, `Point.location`. MPL-2.0 is file-level
  copyleft: linking it needs nothing of us, but **a patched acadrust source file must be published**
  - so the crate is consumed from crates.io, never copied into the tree.
- **`spade` 2.15.1** (`ConstrainedDelaunayTriangulation<Point2<f64>>`): `bulk_load_cdt` **panics** when
  two constraint edges conflict, so the tessellation calls `try_bulk_load_cdt(vertices, edges, |_| …)`
  and refuses on the callback (`TessellationError::Crossing`). `RefinementParameters`:
  `exclude_outer_faces(true)` peels from the hull across constraint edges and returns the excluded
  faces in `RefinementResult::excluded_faces` (the outside **and** the holes must be filtered from
  `inner_faces()`); `keep_constraint_edges()` stops constraint edges being split - **not** wanted, the
  defaults split them so long boundary segments refine (the two halves stay constraint edges);
  `with_angle_limit(AngleLimit::from_deg(25.0))` (>30° may not terminate; 28° already cascades),
  `with_max_allowed_area` from
  the global target length, `with_min_required_area` from the smallest site, and
  `with_max_additional_vertices` relative to the triangulation's own vertex count;
  `refinement_complete == false` means the cap ran out (`TooDense`). `FaceHandle<InnerTag>` has
  `vertices()` (`VertexHandle::fix()`/`position()`) and `positions()`; the `FixedVertexHandle` keys
  the output vertex map, numbered by first use for a deterministic mesh.
  **Exclusion is crossing parity**: `calculate_outer_faces` peels layer by layer across constraint
  edges, so an internal constraint (a slit across the material, a closed construction loop) flips
  the parity and marks material faces as outer -> `refine` skips them. Only usable when the
  constraints are the material boundary alone. `get_refinement_hint` returns `Ignore` for any face
  below `min_required_area`; a skinny face is refined by inserting its circumcentre unless that
  point encroaches a fixed edge (then the edge is split) - an obtuse sliver's circumcentre lies
  across its base, so refinement never removes a sliver on a constraint; preventing it (constraints
  in before refining, vertices kept off the curve) is the only cure. `insert` on a constraint edge
  (`OnEdge`) splits it and `handle_legal_edge_split` keeps both halves constrained;
  `add_constraint_and_split` returns the new directed edges (their vertex handles are the crossing
  vertices) and computes an intersection a few ULPs off an existing vertex when the new segment
  passes right by it - hence the `VERTEX_WELD` snapping of `insert_chains`.
- **`rfd` 0.18** (MIT, `default-features = false, features = ["xdg-portal"]`): the OS file dialogs of
  `File ▸ Import…`/`Export…` and of `settings load`/`settings save as`. Windows needs no new crates
  (`windows-sys` 0.61, `raw-window-handle`
  0.6 and `log` are already in the tree); Linux talks to the XDG Desktop Portal and falls back to
  zenity - **no GTK headers / build dependency**, but the desktop needs a portal backend or zenity at
  runtime; macOS uses `objc2`/`objc2-app-kit` (`objc2` already in the tree). MSRV 1.92 <= 1.100.1.
  `FileDialog::new()` is a builder (`.set_title`, `.add_filter`, `.set_file_name`, `.set_directory`,
  `.pick_file()`, `.save_file() -> Option<PathBuf>`); the sync call must run on **the main thread**
  and blocks the frame while the modal is up (macOS requires the main thread; a nested message loop
  is why the parent window is *not* passed - `WINIT_WINDOWS`' borrow must not be held across it).
  `add_filter` names show in the Windows/Linux dropdown and, with 2+ filters, in the macOS save
  accessory view; rfd does **not** report the selected filter, so the file extension is the format
  and the export defaults to `.dxf` when no extension is typed (`ui::native_file_dialog`).
  `common-controls-v6` is only needed for custom `MessageDialog` buttons - leave it off.

