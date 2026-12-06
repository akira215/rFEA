# Packaging

The Windows binary already carries its icon (embedded by `build.rs`); these files
cover the desktop integration for Linux and macOS. Adjust paths to the prefix you
install into.

## Linux

```bash
PREFIX=/usr/local
install -Dm755 target/release/rFEA "$PREFIX/bin/rFEA"
install -Dm644 res/packaging/linux/rfea.desktop "$PREFIX/share/applications/rfea.desktop"
for size in 16 24 32 48 64 128 256 512; do
  install -Dm644 "res/icons/app/png/rfea_${size}.png" \
    "$PREFIX/share/icons/hicolor/${size}x${size}/apps/rfea.png"
done
install -d "$PREFIX/share/rFEA"
cp -r res "$PREFIX/share/rFEA/"
```

`rfea.desktop` uses `Icon=rfea` and `StartupWMClass=rfea`. The app sets the same
value as its Wayland app id / X11 `WM_CLASS` and Windows window class
(`WINDOW_APP_ID` in `src/app/mod.rs`), so the desktop shell associates the window
with the installed icon. Wayland does not support runtime window icons, so the
`.desktop` entry is the only icon source there.

## macOS

```bash
APP=rFEA.app
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/rFEA "$APP/Contents/MacOS/rFEA"
cp res/packaging/macos/Info.plist "$APP/Contents/Info.plist"
cp res/icons/app/rfea.icns "$APP/Contents/Resources/rfea.icns"
cp -r res "$APP/Contents/MacOS/res"   # runtime resources next to the binary
```

`CFBundleIconFile` points at `rfea.icns`. macOS ignores runtime window icons, so
the bundle is the only place the icon is picked up. Bevy resolves `res/` relative
to the executable, hence `Contents/MacOS/res`.

## Windows

Nothing to do: `build.rs` embeds `res/icons/app/rfea.ico` (icon, product name and
version metadata) into `rFEA.exe`, and the window receives `ICON_SMALL` at
runtime. Ship `res/` next to `rFEA.exe` so the GUI icons can be loaded.
