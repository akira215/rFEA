# System Patterns

## Architecture: one folder per subsystem

Rule: each subsystem lives in its own folder under `src/` so it can be developed
and reasoned about in isolation.

Planned layout (folders marked `*` exist, the rest is planned):

```
src/
  main.rs      thin entrypoint: build App, register plugins, run
  app/    *    app shell: window, states, schedules, settings, hotkeys
  ui/     *    egui layer: app bar, dialogs, command palette / console
  command/     Command registry + parser + dispatcher (single source of truth)
  viewport/ *  3D background material, camera controller, grid, picking, redraw signalling
  model/       domain: nodes, members, materials, sections, loads, supports
  solver/      assembly, linear solve, post-processing
  plugin/      script/module host + documented public plugin API
  io/          project (de)serialization, import/export
```

## Core patterns

- **Plugin composition (Bevy)**: every subsystem exposes `fn plugin(app: &mut App)`.
  `main.rs` only composes plugins. Subsystems never reach into each other's internals;
  they communicate through resources and events.
- **Command bus is the spine**: every user action is a `Command` value registered with
  name, args, help text and undo/redo semantics. GUI widgets and the CLI both emit
  commands; neither mutates the model directly. This satisfies "every action has a CLI
  command" and gives uniform scripting + undo for free.
- **Domain model is the single source of truth**: the model lives in one resource; the
  render scene is *derived* from it. Never treat ECS transforms as authoritative
  geometry - rebuild the derived scene on model-change events.
- **Reactive scheduling**: `UpdateMode::reactive_low_power(60s)` for both `focused_mode`
  and `unfocused_mode`. Any system mutating camera, materials, geometry or UI writes
  `RequestRedraw`. Never redraw continuously while idle.
- **Thin egui systems**: UI closures only compute layout and emit commands/state flags.
  No solver steps, mesh generation or disk I/O inside a UI closure.
- **Settings ownership + derived state**: `GuiColors` (`src/app/settings.rs`) is the single
  owner of user-editable colors. Everything visual (`ClearColor`, the background material
  uniform) is *derived* from it in a `run_if(resource_changed::<GuiColors>)` system, so a change
  has exactly one write site. The dialog keeps a `draft` (previewed live) plus an `applied`
  snapshot it restores on cancel.
- **egui layering (Bevy 0.20 / egui 0.36)**: systems run on `EguiPrimaryContextPass`; a panel is
  created inside a root `Ui` (`Ui::new(ctx, id, UiBuilder::new().layer_id(LayerId::background())
  .max_rect(..))`) and the root `Ui` is kept to the panel's strip so egui never claims pointer
  input over the 3D viewport. Menus use `MenuBar`/`ui.menu_button` + `ui.close()`, dialogs use
  `egui::Modal`. Each UI system returns early when its panel is closed.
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

1. Input (egui / CLI / winit) -> `Command` -> dispatcher -> model mutation + undo entry
   -> model-change event -> derived scene refresh -> `RequestRedraw`.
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
- Install/regeneration details live in `res/README.md` and `res/packaging/README.md`.

## Conventions

- Visibility: `pub(crate)` by default; `pub` only for documented public/plugin API.
- Units: SI internally; conversion only at IO/UI boundaries.
- No `unsafe` without a `// SAFETY:` justification comment.
- Doc comments (`///`) with `# Errors` / `# Panics` on all public items.
