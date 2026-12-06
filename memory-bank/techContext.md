# Tech Context

## Stack (as locked in `Cargo.lock`)

| Item | Value |
|---|---|
| Language | Rust, edition 2024 |
| Toolchain | rustc/cargo 1.100.1, stable-x86_64-pc-windows-msvc |
| Engine | bevy 0.20.1, `default-features = false` |
| GUI | bevy_egui 0.43.1 -> egui 0.36.2 |
| Renderer | wgpu 30.0.2 |
| Math | glam 0.33.12 |
| License | GPL-3.0 |

Direct dependencies today: `bevy`, `bevy_egui` only. Everything else in the lock file is
transitive.

## Bevy features enabled (and why)

Windowing + rendering only: `bevy_winit`, `bevy_window`, `bevy_render`,
`bevy_core_pipeline`, `bevy_pbr`, `bevy_mesh`, `bevy_image`, `bevy_asset`,
`bevy_camera`, `bevy_light`, `bevy_color`, `bevy_input_focus`, `bevy_picking`,
`mesh_picking`, `tonemapping_luts`, `ktx2`, `zstd_rust`, `multi_threaded`, `x11`,
`wayland`.

Deliberately OFF: audio (no `vorbis`/`wav`/`mp3`), physics, gamepad (`gilrs`) and other
game-oriented plugins. Do not re-enable unless explicitly requested.

## Commands

```powershell
cargo check --all-targets                          # fast borrow/type feedback (primary loop)
cargo check --features bevy/dynamic_linking        # fastest incremental check
cargo run  --features bevy/dynamic_linking         # playable dev binary
cargo fmt --check                                  # formatting gate (must pass)
cargo clippy --all-targets -- -D warnings          # lint gate (must be clean)
cargo test                                         # unit + integration tests
cargo add <crate>                                  # add deps; never hand-edit versions
```

## Build profiles

- `dev`: `opt-level = 1`, dependencies `opt-level = 3` -> smooth viewport while debugging.
- `release`: `lto = "thin"`, `codegen-units = 1`, `strip = true`.

## Platforms & constraints

- Targets: Windows (primary dev), Linux (x11 + wayland), macOS. No OS-specific code
  without a `cfg` gate.
- Open source only, GPL-3.0 compatible; no proprietary SDKs or fonts.
- Asset paths resolved relative to executable/workspace root - never hardcoded absolute.
- Error handling: `thiserror` in subsystems, `anyhow` at the app boundary (add with
  `cargo add` when the first error types land).
- `memory-bank/roadmap.md` is off limits (`.clinerules/00-ignore-folder.md`).
- `memory-bank/activeContext.md` and `memory-bank/progress.md` are git-ignored (local notes).

## Gotchas

- Bevy 0.20 / egui 0.36 signatures differ from older training data: when unsure, read the
  crate source in `~/.cargo/registry/src/` instead of guessing.
- `bevy/dynamic_linking` needs the matching DLLs; keep it out of release builds.
- `src/` is empty: `cargo check` fails with "no targets specified in the manifest" until
  `src/main.rs` (or `src/lib.rs`) exists.
- Workspace is not a git repository yet (no `.git`).
