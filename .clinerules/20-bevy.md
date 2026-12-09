# Real-Time 3D & Desktop App Rules

## Frame Loop & Hot-Path Performance
- **Zero Allocations Per Frame:** Never allocate on the heap (`Vec::new()`, `String`, `Box`, `format!`) inside the `update` or `render` loop. Pre-allocate buffers at startup or during scene load and reuse them via `.clear()`.
- **Frame-Rate Independence:** Multiply all movement, physics, and animation steps by delta time (`dt: f32`). Never tie simulation logic to frame count.
- **Data-Oriented Layout:** Keep hot-path data contiguous in memory (`Vec<T>`, flat arrays, or ECS components). Avoid pointer-chasing structures (`Box<dyn Trait>`, `Rc`, linked lists) for per-frame entity updates.
- **Math Crate Consistency:** Use `glam` (`Vec3`, `Mat4`, `Quat`) for all linear algebra unless the chosen engine mandates its own math types. Avoid converting between different math libraries inside the render loop.

## GPU & Rendering (`wgpu` / Engine Pipelines)
- **GPU Buffer Alignment:** When defining uniform or storage structs shared with WGSL shaders, always derive `bytemuck::Pod` and `bytemuck::Zeroable` with `#[repr(C)]`. Explicitly verify 16-byte alignment rules to prevent silent shader corruption.
- **Batching & State Changes:** Minimize pipeline swaps, bind group changes, and draw calls. Group draw calls by material/pipeline and use instanced rendering (`draw_indexed` with instance buffers) for repeated meshes.
- **Shader Validation:** Keep `.wgsl` shaders modular and verify shader compilation errors immediately. Do not ignore `wgpu` validation layer warnings in debug builds.
- **Asset Loading:** Load textures, meshes, and audio asynchronously or on worker threads. Never block the main `winit` event loop with synchronous disk I/O (`std::fs::read`) after startup.

## Desktop Windowing & Threading (`winit` / UI)
- **Non-Blocking Event Loop:** Keep the main thread strictly focused on window events, input polling, and GPU command submission. Offload heavy compute, asset decoding, or network tasks to a thread pool (`rayon` or `std::thread`).
- **Surface Resizing:** Always handle `WindowEvent::Resized` and `SurfaceError::Lost` / `Outdated` gracefully by reconfiguring the swapchain/surface and guarding against zero-width or zero-height dimensions (e.g., when minimized).
- **GUI Integration:** If using an immediate-mode UI overlay (`egui`), keep UI state decoupled from simulation state and avoid heavy layout calculations when panels are collapsed.

## Build & Compile Speed Optimization
- **Fast Debug Iteration:** Ensure `Cargo.toml` uses `opt-level = 1` for the dev profile and `opt-level = 3` for dependencies (`[profile.dev.package."*"]`), so real-time frame rates remain playable during debug builds.
- **Asset Paths:** Resolve asset paths relative to the executable or a configurable workspace root, never via hardcoded absolute paths.


# Bevy 0.20 & bevy_egui 0.43 (egui 0.36) Architecture Rules

## Crate & Version Discipline
- **Verify Crate Versions First:** Always check `Cargo.toml` before writing Bevy or `bevy_egui` code. This project targets **Bevy 0.20** (with `default-features = false`, rendering/windowing only) and **bevy_egui 0.43** (`egui 0.36`).
- **Avoid Stale Training Patterns:** Do not use deprecated Bevy 0.14–0.17 or egui <0.36 signatures. If a compiler error occurs on an API signature, inspect the dependency source in `~/.cargo/registry/src/` instead of guessing.
- **Minimal Feature Footprint:** Never re-enable audio, gamepad (`gilrs`), or unused game plugins in `Cargo.toml` unless explicitly requested.

- **Thin UI Systems:** Keep `egui` closures strictly focused on layout and mutating lightweight state. Never run heavy mesh generation, FEA solver steps, or synchronous disk I/O inside a UI closure.

- **Modal cost & input:** draw every dialog with `ui::modal_drag::modal_frame(ctx)` (the popup look with a
  shallow shadow) instead of `egui::Modal`'s default halo, and publish `UiPointerCapture` while a modal is
  open (`capture_modal_pointer` in `src/ui/mod.rs`) so the camera never orbits or zooms behind it.

## Reactive Desktop Power Efficiency & Build Speed
- **Strict Idle Sleep (`0%` CPU/GPU):** `UpdateMode::reactive_low_power(Duration::from_secs(60))` is the
  **resting** mode for both `focused_mode` and `unfocused_mode`. The single exception is a live pointer
  gesture: a held mouse button (or `EguiWantsInput::is_using_pointer()`) switches `focused_mode` to
  `UpdateMode::Continuous`, so a dragged dialog or camera is not coalesced behind the pending present, and
  the release restores the low-power mode (`keep_awake_while_the_pointer_is_down` in `src/app/mod.rs`).
  **Never** leave `Continuous` on while idle.
- **Shallow swapchain:** the primary window keeps `present_mode: PresentMode::AutoVsync` (adaptive vsync,
  no tearing) and `desired_maximum_frame_latency: Some(1)`. The defaults (`Fifo` + latency 2) queue every
  frame two to three vsyncs deep, which is what makes a dialog being dragged trail the cursor (~33-50 ms).
- **Explicit Redraws (`RequestRedraw`):** Whenever a system mutates camera transforms, materials, scene geometry, or UI state that affects visuals, emit `redraw_writer.write(RequestRedraw)`. Never trigger continuous redraws while idle.
- **Fast Dev Compilation:** Dynamic linking is the *default* feature `dev-dynamic-linking` (-> `bevy/dynamic_linking`), so plain `cargo run` / `cargo check --all-targets` / `cargo test` / `cargo clippy` already use it. **Never** pass `--features bevy/dynamic_linking` by hand and never mix flagged and unflagged commands: each switch recompiles `bevy`, `bevy_internal`, `bevy_diagnostic` and relinks the 83 MB `bevy_dylib.dll` (~850 MB PDB). Release builds use `cargo build --release --no-default-features` (guarded by a `compile_error!` in `src/main.rs`).

## UI Copy (STRICT)
- **No explanatory text in GUI controls.** A control shows its own name, value and unit - nothing
  else: no helper sentence, no description line under a panel title, no "this panel will show…" or
  "coming soon" placeholder, no prose in an empty pane, no legend inside a widget.
- **Add interface prose only when the user asks for that exact text.** Absent an explicit request,
  leave the surface bare; do not "helpfully" explain a control to the user.
- A panel whose subsystem does not exist yet stays **empty apart from the title it already has**.
- Explanations live in `docs/` (user reference), in the console log and in `CommandError` text -
  those stay verbose and English, because they are the documentation, not the chrome.
- Tooltips/hover text are allowed only as the **name** of an icon-only control (e.g. a tool sidedock tab),
  never as a sentence about it.

## Colour scheme (STRICT)

Five user settings in `[colors]` (`GuiColors`, `src/app/settings.rs`) are the whole colour scheme of the
chrome. **No widget may hard-code a chrome surface colour** - read them from `GuiColors`.

- **Background frame color** (`background_frame`, `colors set frame <#rrggbb>`, default `#181818`): the
  surface everything is drawn *on* - the application bar, the status bar along the bottom edge, the tool
  sidedock strip, every dialog frame (`modal_drag::modal_frame`) and the tabs of a dialog that are
  **not** open.
- **Background dialog color** (`background_dialog`, `colors set dialog <#rrggbb>`, default `#303030`):
  the raised surface - the **open tab and the content it opens** (the tool sidedock pane, every dialog
  body through `chrome::body`). An open tab is square on the side that touches its content and is filled
  with this colour, so it runs into that content; the others stay flat on the frame colour. That is what
  makes a tab look like the tab of its content, as in `UI Settings`.
- **Background top level color** (`background_top`, `colors set top <#rrggbb>`, default `#242424`): the
  fill of a **titled section inside a dialog body** - every `chrome::section` call, e.g. the three groups
  of the `Colors` tab, the two of `Fonts`, the three of `Context menu` and `Grid` - and of every
  **collapsible frame of a tool pane** (`chrome::collapsible`, the four frames of the `geometry` tab). It
  is one step darker than the body, so a section reads as cut into it rather than raised.
- **Background intermediate color** (`background_intermediate`, `colors set intermediate <#rrggbb>`,
  default `#363636`): the **recessed area inside a section** - `chrome::intermediate`, e.g. the text
  preview of the `Fonts` tab.
- **Background highlighted color** (`background_highlighted`, `colors set highlighted <#rrggbb>`, default
  `#656565`): the background of a **chosen line** - the row of the style in use in the `View control`
  table, painted through `egui::Grid::with_row_color` so it sits behind the text.
- **Tabs** use `chrome::tab_fill` / `chrome::tab_rounding`; a hovered tab takes the dialog colour too.
- **Foregrounds are derived, never fixed**: `chrome::foregrounds` / `chrome::is_dark` pick light or dark
  icons, tab labels, dialog text, section titles and preview text for the surface they sit on, so a light
  surface colour stays readable. `chrome::section` / `chrome::intermediate` therefore set their own
  `override_text_color`; a table drawn inside a section never inherits the body's.
- **Drag edge color** (`drag_edge`, `colors set edge <#rrggbb>`, default `#CCCCCC`): **every edge the user
  can drag** - the console panel edge and the tool sidedock edge today, any future one - draws its
  hover/drag highlight with this colour. Implement it by setting
  `widgets.hovered.fg_stroke` / `widgets.active.fg_stroke` on the panel's **root `Ui`** style: that is the
  stroke `egui::Panel` paints a resizable edge with. Never give one edge a colour of its own.
- The viewport background (`colors set background solid|gradient …`) and the console palette
  (`colors set console …`) are **separate concepts** and are not part of these surfaces.
- The five surfaces are edited in `UI Settings ▸ Colors ▸ Global application` and saved with the other
  colours in `[colors]` of `current.toml`; `colors` prints them as canonical lines like every other
  setting.
