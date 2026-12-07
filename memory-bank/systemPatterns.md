# System Patterns

## Architecture: one folder per subsystem

Rule: each subsystem lives in its own folder under `src/` so it can be developed
and reasoned about in isolation.

Planned layout (folders marked `*` exist, the rest is planned):

```
src/
  main.rs      thin entrypoint: build App, register plugins, run
  app/    *    app shell: window, states, schedules, settings, pointer capture
  ui/     *    egui layer: app bar, console panel, dialogs
  command/ *   command registry + parser + dispatcher (single source of truth)
  viewport/ *  3D background material, camera controller, grid, picking, redraw signalling
  i18n/   *    compile-time UI translations (res/i18n TOML -> static tables via build.rs)
  model/       domain: nodes, members, materials, sections, loads, supports
  solver/      assembly, linear solve, post-processing
  plugin/      script/module host + documented public plugin API
  io/          project (de)serialization, import/export
docs/     *    user-facing reference: commands.md is the authoritative command list
```

## Core patterns

- **Plugin composition (Bevy)**: every subsystem exposes `fn plugin(app: &mut App)`.
  `main.rs` only composes plugins. Subsystems never reach into each other's internals;
  they communicate through resources and events.
- **Command bus is the spine**: every user action is a command line. Widgets and the console
  prompt both send a `CommandRequest` (`Message`) into `src/command`; `dispatch_commands` runs it
  and is the *only* place that writes resources, through `Effect` values
  (`Colors`, `Fonts`, `Language`, `Navigation`, `Gizmo`, `Projection`, `ViewAxis`, `Console`,
  `OpenUiSettingsDialog`, `OpenHelpDialog`, `FocusConsole`, `ClearLog`, `ResetCamera`,
  `SaveSettings`, `Exit`). The resources it writes are grouped in the `CommandTargets`
  `SystemParam`, so the write sites stay in one auditable place.
  Consequences to preserve:
  - command handlers are plain functions over
    `CommandContext { colors, console, fonts, language, navigation, gizmo, projection, config_path,
    registry }` and return
    `CommandOutcome { lines, effects }` - no `Res`/`ResMut`, no I/O, fully unit-testable;
  - errors are data (`CommandError`: unknown/usage/invalid value/parse/unavailable) and are printed
    as log lines, never as panics;
  - GUI widgets emit the same strings the user can type, and `color_commands()`/`font_commands()`/
    `language_command()`/`navigation_command()`/`gizmo_commands()`/`projection_command()` produce the
    canonical lines that both the log and the UI settings dialog use;
  - the visible `CommandLog` is therefore an honest record; keep it that way when adding verbs.
- **Command-first workflow (STRICT, `.clinerules/40-command-first.md`)**: implement the action as a
  command *first*, bind the GUI *second*. Order for every new action:
  1. `CommandSpec` + handler in `src/command/builtin.rs` (+ tests: happy path, bad arguments,
     unknown sub-command, effect payload);
  2. new `Effect` variants handled in `dispatch_commands`; the owning subsystem consumes the
     request through its own resource/`Message` (never let `src/command` poke another module);
  3. **update `docs/commands.md`** (usage, arguments, examples, GUI binding) - a unit test in
     `src/command/registry.rs` compares the doc's per-verb headings with `CommandRegistry` and
     fails on drift; the same file is embedded as `COMMAND_REFERENCE`, so update it *and* the
     `help` dialog (its only display) change together;
  4. only then bind the GUI control: it writes `CommandRequest::new("…")` and nothing else.
  Allowed direct writes are limited to widget-owned transients (dialog draft/preview, prompt
  buffer/history/focus, scroll offsets) and continuous gestures (console resize drag writes
  `ConsoleLayout.size`, the same field `console size` writes).
- **UI pointer capture**: `Context::is_pointer_over_egui()` cannot see background-layer panels, so
  the egui panels publish their own hit test into `app::input::UiPointerCapture` each frame
  (`reset` first, panels OR-in their hover) and the camera ignores captured pointers plus
  `bevy_egui::input::EguiWantsInput::wants_pointer_input()` (covers the resize band, which
  straddles the panel edge). New panels must publish their rect the same way.
- **Domain model is the single source of truth**: the model lives in one resource; the
  render scene is *derived* from it. Never treat ECS transforms as authoritative
  geometry - rebuild the derived scene on model-change events.
- **World is Z-up**: `+X`/`+Y` span the ground plane, `+Z` points up - the structural-engineering
  convention the model will use. `OrbitCamera` therefore measures `yaw` around `+Z` from `+X`, pans
  against `OrbitCamera::up()`, and `up()` falls back to the analytic pole limit `-flat(yaw)` so an
  exact top/bottom view stays well defined where `look_at(focus, +Z)` would be degenerate. New
  scene geometry, lights and any domain-to-screen helper must assume Z-up, never Y-up.
- **Orientation gizmo = egui overlay, not 3D geometry** (`src/ui/gizmo.rs`): six axis balls plus the
  three positive spokes are painted with `Painter` primitives inside an `egui::Area` on the
  background layer, projected with `OrbitCamera::basis()` (the same basis `look_at` derives, pinned by
  a test). It needs no second camera, render pass or picking, and hit-testing is plain screen-space
  maths. Clicking a ball only queues `view axis <name>`; dragging the disc (or a ball) orbits by
  writing `OrbitCamera` directly, the same "gesture, not command" exception as the console resize
  handle, and it publishes `UiPointerCapture` so the viewport camera stays out of the way.
- **Camera flights**: `view axis` does not jump the camera. `ViewTransition` (a `Resource` holding a
  `Copy` of the from/to poses) is advanced by `advance_view_transition`, eased with smoothstep over
  0.3 s, taking the short yaw arc; any manual gesture or `view reset` cancels it. `view projection`
  is a separate resource (`ViewProjection`) the same sync system derives the `Projection` component
  from - `Projection` has no `PartialEq`, so it is written from change ticks only.
- **Reactive scheduling**: `UpdateMode::reactive_low_power(60s)` for both `focused_mode`
  and `unfocused_mode`. Any system mutating camera, materials, geometry or UI writes
  `RequestRedraw`. Never redraw continuously while idle.
- **Thin egui systems**: UI closures only compute layout and emit commands/state flags.
  No solver steps, mesh generation or disk I/O inside a UI closure.
- **Settings ownership + derived state**: `GuiColors` (`src/app/settings.rs`) is the single
  owner of user-editable colors. Everything visual (`ClearColor`, the background material
  uniform) is *derived* from it in a `run_if(resource_changed::<GuiColors>)` system, so a change
  has exactly one write site. `FontSettings` owns the two text sizes the same way: `menu`
  (egui `text_styles`, app bar height, command reference) and `console` (console log/prompt),
  both with `FONT_SIZE_MIN..=FONT_SIZE_MAX`; `ui::fonts::apply_font_size` derives the styles from
  `menu_scale()`. `NavigationStyle` owns the mouse bindings: `viewport::orbit::drag_gesture()` is the
  only mapping (the camera and the `View control` table are tested against the same three rows).
  `GizmoSettings` owns the gizmo corner and size the same way: the overlay draws itself from it and the
  `Gizmo` tab edits it. `ViewProjection` owns the projection (not persisted).
  The dialog keeps a `draft` (previewed live) plus an `applied` snapshot it restores on cancel, per tab.
- **Localization (`src/i18n`, compile-time only)**: the interface chrome is translated, commands are
  not. One flat `res/i18n/<code>.toml` per language; `build.rs` parses them and writes
  `$OUT_DIR/translations.rs` (a `Translations` struct of `&'static str` + one `static` per language +
  `all()`), which `src/i18n/mod.rs` `include!`s. `en.toml` is the canonical key set and every other
  language must match it exactly (a missing/extra key fails the build). At runtime selecting a
  language is one `match` -> `&'static Translations`; reading a string is a field load - no I/O, no
  parsing, no hashing. `Language` is persisted; the `Language` tab lives in `ui settings` and OK
  emits `language <code>`. Commands/args/usage/log stay English (`.clinerules/50-localization.md`).
- **Persisted settings (`src/app/persist.rs`) - the convention for every new setting**:
  - one `SettingsFile` schema (`version`, `window`, `colors`, `console`, `fonts`, `language`,
    `navigation`, `gizmo`) in the per-user `settings.toml` (`%APPDATA%\rFEA`, `~/Library/Application Support/rFEA`,
    XDG `rfea`; `RFEA_CONFIG` overrides the path);
  - `ConfigStore` (resource) owns the file, the dirty flag and the write policy (on exit, plus at
    most once per second while running, atomic `.tmp` + rename); systems describe changes with
    `set_colors/set_console/set_fonts/set_language/set_navigation/set_gizmo/set_window`, commands
    with `Effect::SaveSettings`;
  - the file is read in `AppShellPlugin::build`, *before* the window exists, so size/position/
    maximized are applied by the platform window; a `Startup` system then clamps the geometry
    (`fit_to_monitors`, pure + tested) and requests maximization, and `capture_settings` (`Last`,
    `NonSendMarker`) samples `WindowMoved`/`WindowResized` + `is_maximized()`;
  - a struct reachable from `SettingsFile` gets `Serialize`/`Deserialize` +
    `#[serde(default)]`, so a new field is persisted automatically and an old file keeps defaults;
    the round-trip test builds its fixture without `..Default::default()`, so adding a field breaks
    its *compilation* until it is covered. Never `#[serde(skip)]` a user setting;
  - a written-by-a-newer-rFEA file is never loaded or overwritten; an unparsable one is copied to
    `settings.toml.bak` and the defaults are used - a settings problem never stops the app, it
    produces one console line.
- **egui layering (Bevy 0.20 / egui 0.36)**: systems run on `EguiPrimaryContextPass`; a panel is
  created inside a root `Ui` (`Ui::new(ctx, id, UiBuilder::new().layer_id(LayerId::background())
  .max_rect(..))`). The bar's root `Ui` is the bar strip; the console's root `Ui` is the strip
  below `app_bar::bar_height(fonts)`, so both can dock without fighting each other. Menus use
  `MenuBar`/`ui.menu_button` + `ui.close()`, dialogs use `egui::Modal`. The chain ends with the
  orientation gizmo, which draws last on the background layer - above the 3D view, below any modal
  (modals live on `Order::Foreground`). Each UI system returns
  early when its panel is closed.
- **Console panel look**: a 1 px outline (`Frame::NONE.fill(console bg).stroke(1 px edge color)`)
  plus a 10 px invisible grab band (`root.style_mut().interaction.resize_grab_radius_side`), never
  a thick bezel. The edge color is `ConsolePalette::edge()` (50/50 blend of the two console colors).
  Panel ids are salted per dock side because egui persists the outer rect per id.
- **Fullscreen background material**: one clip-space triangle (`z = 0` = far plane in reverse-Z)
  with `cull_mode = None`, `NoFrustumCulling` and `NotShadowCaster`. Four linear corner colors
  cover solid and gradient modes with a single shader/draw call.
- **Error strategy**: subsystem/lib code returns `Result<T, E>` with `thiserror` enums and
  `?`; only the binary/application boundary uses `anyhow`. No `.unwrap()`/`.expect()`
  outside tests.
- **Frame discipline**: pre-allocate buffers at startup, reuse via `.clear()`; no heap
  allocation in per-frame update/render paths; every motion scaled by `dt`.
- **Type-driven domain**: enums / type-state for units, load kinds, boundary conditions
  and solver stages so invalid states cannot be represented.
- **Plugin interface (planned)**: versioned, documented trait + boilerplate + example.
  Python scripts first, native dylib modules later. Plugin API is `pub`; internals stay
  `pub(crate)`.

## Critical paths

1. Input (egui widget / console prompt) -> `CommandRequest` -> `dispatch_commands` ->
   `Effect` -> resource write + `CommandLog` lines -> derived state refresh -> `RequestRedraw`.
2. Model change -> solver request (state) -> assembly -> solve -> results resource ->
   UI/viewport read the results.
3. Startup: App builder -> minimal plugin set -> window + camera + grid -> egui context
   -> settle into idle sleep.

## Resource layout (`res/`)

- **One root only**: `AssetPlugin { file_path: "res" }` (`ASSET_ROOT` in `src/app/mod.rs`).
  Runtime paths are relative to it (`icons/gui/mesh.png`). Never introduce a second `assets/`
  folder; packaged builds ship `res/` next to the executable.
- `res/icons/app/png/rfea_<size>.png` is the master PNG set; `rfea.ico` and `rfea.icns` are
  **generated** by `src/bin/gen_app_icons.rs` (`cargo run --bin gen_app_icons`) - never hand-edit.
- Windows: `build.rs` (`winresource`) embeds `rfea.ico` + version info into the exe (Explorer,
  taskbar, Alt+Tab). The title-bar/taskbar `ICON_SMALL` is applied at runtime by
  `src/app/icon.rs` with a `NonSendMarker` system over `WINIT_WINDOWS`, using a PNG embedded
  through `include_bytes!` so it works from any CWD.
- Linux: X11 uses the runtime `_NET_WM_ICON`; Wayland resolves the icon through
  `res/packaging/linux/rfea.desktop` and the app id `rfea` (`WINDOW_APP_ID` = `Window::name`).
- macOS: `.app` bundle only (`res/packaging/macos/Info.plist` + `rfea.icns`).
- `res/i18n/<code>.toml`: UI translations, **compile-time only** (parsed by `build.rs`, embedded as
  `&'static str`; never read at runtime). `en.toml` is the canonical key set.
- Install/regeneration details live in `res/README.md`, `res/i18n/README.md` and `res/packaging/README.md`.

## Conventions

- Visibility: `pub(crate)` by default; `pub` only for documented public/plugin API.
- Units: SI internally; conversion only at IO/UI boundaries.
- No `unsafe` without a `// SAFETY:` justification comment.
- Doc comments (`///`) with `# Errors` / `# Panics` on all public items.
