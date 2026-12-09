# Tech Context

## Stack (as locked in `Cargo.lock`)

| Item | Value |
|---|---|
| Language | Rust, edition 2024 |
| Toolchain | rustc/cargo 1.100.1, pinned by `rust-toolchain.toml` (float-free) |
| Engine | bevy 0.20.1, `default-features = false` |
| GUI | bevy_egui 0.43.1 (features `render`, `default_fonts` only) -> egui 0.36.2 |
| Renderer | wgpu 30.0.2 |
| Math | glam 0.33.12 |
| License | GPL-3.0 |

Direct dependencies: `bevy`, `bevy_egui`, `winit` 0.30 (`default-features = false`, used for the
`Icon` type and `Window::is_maximized()`), `thiserror` 2.0.21 (`CommandError`), `anyhow` (app
boundary), `serde` 1 (feature `derive`) + `toml` 1.2 (`settings.toml` in `src/app/persist.rs`, and
build-time parsing of `res/i18n/*.toml`). Build dependencies: `toml` 1.2 (i18n codegen, all targets)
and `winresource` 0.1 (Windows only, embeds the exe icon + version metadata). Everything else in the
lock file is transitive.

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
  stores colors as `#RRGGBB` through `app::settings::hex_color`, the same syntax the `colors`
  commands parse (`settings::parse_hex` is the single implementation).
- `Panel::default_size` is laid out ~11 points larger than the rect `show()` reports, so mirroring
  the measured panel size every frame shrinks it by that margin per frame: the console write-back
  only runs while the pointer is down (a drag).
- **`Frame::show` returns the rect of its *content*, not the panel's**: a docked panel whose content
  is narrower than the panel reports a smaller rect than it occupies, and a size mirrored back from it
  collapses the panel to its `size_range` minimum (that is exactly how the tool bar "moved instead of
  resizing"). Fill the panel first - `ui.set_min_size(ui.available_size())` at the top of the panel
  closure - so the reported rect is the panel's own; the tool bar's drag test
  (`dragging_the_inner_edge_resizes_the_panel`) pins it headlessly.
- UI font size: `Style::text_styles` is a public `BTreeMap<TextStyle, FontId>`; rebuild it from
  `egui::style::default_text_styles()` (Body/Monospace 13, Small 9, Heading 18) scaled by
  `FontSettings::menu_scale()` (the menu size; the console has its own `console` size). `TextStyle`
  and `FontId` are `Clone` but **not** `Copy`. Apply through `Context::all_styles_mut` (mutates the
  dark *and* light styles) and only when the size actually changes - `ui::fonts::apply_font_size`
  guards that with a `Local<Option<f32>>`. The app bar height is `bar_height(fonts)` (13 pt text ->
  24 pt bar) so it grows with the chosen menu size.
- `DirectionalLight` uses `shadow_maps_enabled` (default `false`), not `shadows_enabled`.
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

