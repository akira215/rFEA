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
| UI font | `13` points, allowed range `8 … 32` |
| Interface language | `english` (or `french`); commands and the command reference stay English in both |
| Camera | focus `(0, 0.9, 0)`, radius `9`, yaw `0.7 rad`, pitch `0.35 rad` |
| Window | `1280 x 720` physical pixels, placed by the window manager, not maximized |
| Settings file | `settings.toml` in the per-user configuration folder (see [Persistence](#persistence)) |

## GUI bindings

| GUI control | Command |
|---|---|
| `View ▸ Command Line` (checkbox) | `console toggle` |
| `Settings ▸ UI Settings…` | `ui settings` |
| `Settings ▸ Save Settings Now` | `settings save` |
| `Help ▸ Command Reference` | `help` |
| UI Settings dialog `OK` | `colors set background …` + `colors set console …` + `font size …` + `language …` (the lines `colors`, `font` and `language` print) |
| UI Settings ▸ `Language` tab | `language <en\|fr>` on `OK`; previews the language live while the dialog is open |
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
- Stored today: GUI and console colors, the UI font size, the interface language, the console's
  visibility, dock and size, the window size and position and whether it is maximized. The camera
  pose and the console history are **not** stored.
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
font [size <points>|reset]
```

| Form | Behaviour |
|---|---|
| `font` | Prints the canonical `font size …` command that reproduces the current size. |
| `font size <points>` | Sets the size of the UI text (menus, dialogs, console and command reference). The value is clamped to `8 … 32` points. |
| `font reset` | Back to the default `13` points. |

Effect: `Fonts(FontSettings)`.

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

Opens the modal `UI Settings…` dialog, which has a `Colors` tab, a `Fonts` tab and a `Language` tab.
Edits are previewed live and, on `OK`, the dialog sends the canonical `colors set …` lines, the
canonical `font size …` line and the canonical `language …` line (so the log records the accepted
settings). `Cancel`, `Esc` and a backdrop click restore the values captured when the dialog opened.

Effect: `OpenUiSettingsDialog`.

### `view`

```
view reset
```

Puts the orbit camera back to its spawn pose (focus, radius, yaw, pitch). Panning, orbiting and
zooming only move the camera; nothing is persisted.

Effect: `ResetCamera`.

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
