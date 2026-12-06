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
| Console colors | background `#121214`, text `#E2E2E4` (outline = 50/50 blend of both) |
| Camera | focus `(0, 0.9, 0)`, radius `9`, yaw `0.7 rad`, pitch `0.35 rad` |

## GUI bindings

| GUI control | Command |
|---|---|
| `View ▸ Command Line` (checkbox) | `console toggle` |
| `Settings ▸ GUI Colors…` | `gui colors` |
| `Help ▸ Command Reference` | `help` |
| GUI Colors dialog `OK` | `colors set background …` + `colors set console …` (the two lines `colors` prints) |
| console prompt `Enter` | the typed line, verbatim |
| console edge drag | writes `ConsoleLayout.size` directly (gesture), same field `console size` writes |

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

### `gui`

```
gui colors
```

Opens the modal `GUI Colors…` dialog, which previews edits live and, on `OK`, sends the two
canonical `colors set …` lines (so the log records the accepted palette). `Cancel`, `Esc` and a
backdrop click restore the colors captured when the dialog opened.

Effect: `OpenColorsDialog`.

### `view`

```
view reset
```

Puts the orbit camera back to its spawn pose (focus, radius, yaw, pitch). Panning, orbiting and
zooming only move the camera; nothing is persisted.

Effect: `ResetCamera`.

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
