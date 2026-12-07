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
| Window | `1280 x 720` physical pixels, placed by the window manager, not maximized |
| Settings file | `settings.toml` in the per-user configuration folder (see [Persistence](#persistence)) |

## GUI bindings

| GUI control | Command |
|---|---|
| `View ▸ Command Line` (checkbox) | `console toggle` |
| `View ▸ Perspective mode` (submenu) | one radio item per mode: `view projection perspective` / `view projection parallel` |
| `Settings ▸ UI Settings…` | `ui settings` |
| `Help ▸ Command Reference` | `help` |
| UI Settings dialog `OK` | `colors set background …` + `colors set console …` + `font menu size …` + `font console size …` + `language …` + `view navigation …` + `gizmo corner …` + `gizmo size …` + `menu background …` + `menu text …` + `menu font size …` (the lines `colors`, `font`, `language`, `view navigation`, `gizmo` and `menu` print) |
| UI Settings ▸ `Language` tab | `language <en\|fr>` on `OK`; previews the language live while the dialog is open |
| UI Settings ▸ `View control` tab | `view navigation <style>` on `OK`; previews the style live while the dialog is open, so the new mouse chords can be tried before accepting |
| UI Settings ▸ `Gizmo` tab | `gizmo corner <corner>` + `gizmo size <points>` on `OK`; previews the corner and size live while the dialog is open, so the gizmo moves while it is being set |
| UI Settings ▸ `Context menu` tab | `menu background <#rrggbb> <opacity>` + `menu text <#rrggbb>` + `menu font size <points>` on `OK`; previews the appearance and the text size live while the dialog is open |
| UI Settings ▸ `Grid` tab | `grid show`/`grid hide` + `grid scale <units>` + `grid subdivision <cells>` + `grid fade <units>` + the two `grid color …` lines on `OK`; previews the grid live while the dialog is open, and its `Reset to defaults` button puts every control of the tab back to the `grid reset` values (applied on `OK`) |
| orientation gizmo, click a ball | `view axis <x\|-x\|y\|-y\|z\|-z>` |
| orientation gizmo, drag it | orbits the camera directly (gesture, like the console edge drag) and cancels a running `view axis` flight |
| orientation gizmo, right-click | opens the contextual menu; its first item sends `view projection parallel` (or `perspective`, whichever is not in use) |
| console prompt `Enter` | the typed line, verbatim |
| console edge drag | writes `ConsoleLayout.size` directly (gesture), same field `console size` writes |
| window move / resize / maximize | written to `settings.toml` directly (gesture), restored on the next start |

## Persistence

Every user-facing setting is stored in one file per user, so the next start looks like the last session.

| Platform | File |
|---|---|
| Windows | `%APPDATA%\rFEA\settings.toml` |
| macOS | `~/Library/Application Support/rFEA/settings.toml` |
| Linux/BSD | `$XDG_CONFIG_HOME/rfea/settings.toml`, else `~/.config/rfea/settings.toml` |

- `RFEA_CONFIG` replaces the whole path, which is what a portable install uses; `settings path` prints
  the one in effect.
- Stored today: GUI and console colors, the menu and command-line font sizes, the interface language,
  the 3D navigation style, the console's visibility, dock and size, the orientation gizmo's corner and
  size, the contextual menus' background colour, opacity, text colour and text size, the ground grid's
  fading distance and two grey levels, the window size and position and whether it is maximized. The
  camera pose, the projection and the console history are **not** stored.
- Also **not** stored: the grid's visibility, cell size and subdivision count. They describe the ground
  plane of the model, so they belong to the project rather than to the user - they are session state
  until `io/` saves them with the project file (see [`grid`](#grid)).
- The file is written on exit (window close or `quit`) and at most once per second while the
  application runs; `settings save` writes it immediately.
- A missing key keeps its default and an unknown key is ignored, so the file can be edited by hand -
  stop rFEA first, because the running application owns and rewrites it. Deleting the file restores
  every default.
- A file that cannot be parsed is copied to `settings.toml.bak` and the defaults are used; a file
  written by a newer rFEA is neither loaded nor overwritten.
- Window geometry is stored in physical pixels and fitted to the monitors that exist at start, so a
  window saved on a screen that is no longer connected comes back on screen instead of off the
  desktop.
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

### `colors`

```
colors [set background solid <#rrggbb>
      | set background gradient <#start> <#end> [<direction>]
      | set console <#background> <#text>
      | reset]
```

| Form | Behaviour |
|---|---|
| `colors` | Prints the two canonical commands that reproduce the current colors. |
| `set background solid <color>` | Flat viewport background (also the frame clear color). |
| `set background gradient <start> <end> [direction]` | Two-color background. `direction` ∈ `vertical`, `horizontal`, `diagonal-down`, `diagonal-up`; omitted keeps the current direction. |
| `set console <background> <text>` | Console panel fill and text/hint color; the outline is a 50/50 blend of both. |
| `reset` | Every GUI color (background **and** console) back to the defaults. |

Effect: `Colors(GuiColors)`.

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
- Both sizes are stored in the `[fonts]` table of `settings.toml`, as `menu` and `console`. The text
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
  `font-size` in the `[menu]` table of `settings.toml`), so fading a menu never loses the colour that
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
`View control` tab, a `Gizmo` tab, a `Context menu` tab and a `Grid` tab. The `Fonts` tab holds one
slider per text size (menu and command line); the `View control` tab holds the `3D navigation` listbox
plus a table of the `Orbit`/`Pan`/`Zoom` chords of each style (see [`view`](#view)) - the row of the
style in use is bold and framed by two light rules, so the chords that actually apply stand out while
the other styles stay comparable; the `Gizmo` tab holds a live preview of the view with the gizmo in
place, a 2x2 corner picker laid out like the view itself, and the size slider (see [`gizmo`](#gizmo));
the `Context menu` tab holds the background colour, the opacity, the text colour, the text size and a
preview of a menu item over a checkerboard, so the transparency is visible (see [`menu`](#menu)); the
`Grid` tab holds the `Show grid` switch, the cell size, the subdivision count, the fading distance, the
two line colours and a `Reset to defaults` button (see
[`grid`](#grid)). Edits are previewed live and, on `OK`, the dialog sends the canonical `colors set …`
lines, the canonical `font menu size …` and `font console size …` lines, the canonical `language …`
line, the canonical `view navigation …` line, the canonical `gizmo corner …` / `gizmo size …` lines,
the canonical `menu background …` / `menu text …` / `menu font size …` lines and the canonical
`grid …` lines (so the log records the accepted settings). `Cancel`, `Esc` and a backdrop click restore
the values captured when the dialog opened.

The dialog opens centred on the view and can be moved out of the way by dragging its title bar (the
pointer shows a grab hand there). The position is not a setting: it is never written to
`settings.toml`, and the dialog opens centred again the next time.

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
- The `projection` mode is session state, not a setting: it is not written to `settings.toml`, and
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
- The style is stored as `navigation = "blender" | "autocad" | "maya" | "viewer"` in `settings.toml`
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
- The placement is stored in the `[gizmo]` table of `settings.toml` as `corner` and `size`; the `Gizmo`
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
- The fading distance and the two greys are user settings (the `[grid]` table of `settings.toml`). The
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

### `settings`

```
settings [path|save]
```

| Form | Behaviour |
|---|---|
| `settings path` | Prints where `settings.toml` lives, including a `RFEA_CONFIG` override. |
| `settings save` | Writes the file now; the log reports the path it was written to. |

- Everything the application remembers lives in that one file (see [Persistence](#persistence)); it is
  written on exit anyway, so `save` is for writing it while rFEA is still running - before editing it
  by hand, for example.
- `settings save` has **no GUI control**: it is typed into the console. (It used to be the
  `Settings ▸ Save Settings Now` menu item, which was removed.)
- Without a settings file (no `%APPDATA%`/`$HOME`, and no `RFEA_CONFIG`) both forms fail with
  `settings are not available: this platform has no configuration folder`.
- A file written by a newer rFEA is never overwritten, and `save` says so instead of pretending.

Effect: `SaveSettings` (`save` only).

### `quit`

```
quit
```

Closes the application (`AppExit::Success`). No confirmation, no save.

Effect: `Exit`.

## Planned (not implemented yet)

Reserved names, added to the list above only when the owning subsystem lands:

- `file new|open|save|save-as` (needs `io/`)
- `model node|member|material|section|support|load …` (needs `model/`)
- `solver run|results …` (needs `solver/`)
- `undo`, `redo`, `history` (needs the undo stack on the command bus)
- `script run <file>` (needs the plugin/script host)
