# Resource layout

Everything the app needs at runtime or while packaging lives under `res/`. Bevy
is configured with `AssetPlugin { file_path: "res" }` (`src/app/mod.rs`), so
runtime asset paths are relative to this folder (e.g. `icons/gui/mesh.png`) and
packaged builds ship `res/` next to the executable.

```
res/
  icons/
    app/                 OS / executable icon
      png/               master PNG set, one file per size
        rfea_16.png ... rfea_512.png
      rfea.ico           Windows: embedded in rFEA.exe by build.rs
      rfea.icns          macOS: .app bundle icon
    gui/                 runtime toolbar / panel icons
  packaging/
    linux/rfea.desktop   desktop entry (Icon= and StartupWMClass=rfea)
    macos/Info.plist     .app bundle manifest
  shaders/               WGSL sources loaded through the asset server
    viewport_background.wgsl
  i18n/                  UI translations (compile-time only: parsed by build.rs,
    en.toml              embedded as `static &str`, never read at runtime)
    fr.toml
  shortcuts/
    default.toml         default keyboard shortcuts, read-only (the app never writes
                         it; a test compares it with `src/shortcut/action.rs`, and the
                         user's own mapping is `shortcuts.toml` in the settings folder)
```

## App icon

`png/rfea_512.png` is the master artwork; replace the whole size set together so every
container stays consistent. `rfea.ico` and `rfea.icns` are **generated files** - do not edit
them by hand:

```powershell
cargo run --bin gen_app_icons
```

The generator is plain `std` Rust (no `iconutil`, ImageMagick or Python), so it
runs on Windows, Linux and macOS, and it validates that every PNG listed in
`ICO_SIZES` / `ICNS_CHUNKS` really is the size its name claims.

Which icon each OS actually shows:

| OS | Mechanism | File |
|---|---|---|
| Windows | executable resource (Explorer, taskbar, Alt+Tab) + `ICON_SMALL` at runtime | `rfea.ico` |
| Linux/X11 | `_NET_WM_ICON` set at runtime | `png/rfea_256.png` (embedded in the binary) |
| Linux/Wayland | `.desktop` entry matched through the app id `rfea` | hicolor install, see `packaging/README.md` |
| macOS | `.app` bundle (runtime icons unsupported by `winit`) | `rfea.icns` |

## GUI icons

`icons/gui/*.png` are runtime assets loaded through the asset server, e.g.
`asset_server.load("icons/gui/mesh.png")` from the future `src/ui/` subsystem.

The docked tool sidedock (`src/ui/sidebar.rs`) does **not** use them: its seven tab glyphs are painted with
egui primitives, because a ~30 pt icon-only strip needs small monochrome shapes that stay crisp at any
DPI and follow the theme colour. The PNG set is reserved for a wide ribbon toolbar, where the
illustrations read at their natural size.

File names are the command/tool names they illustrate: `new_project`,
`open_project`, `save`, `undo`, `redo`, `import`, `export`, `model`, `mesh`,
`materials`, `supports`, `loads`, `boundary_conditions`, `displacement`,
`deformation`, `stress`, `results`, `run_analysis`, `stop_analysis`, `report`,
`settings`, `help`, `zoom_in`, `zoom_out`.

Keep that scheme (snake_case, no size suffix) when adding icons.
