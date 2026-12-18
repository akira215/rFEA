# Keyboard shortcuts

A keyboard shortcut runs a command - or a short series of commands - through the same
command bus as the console prompt and the GUI controls. `F8`, for instance, runs
`snap ortho toggle`, which is exactly what the status bar's `Ortho` icon queues and what the
user can type; the console records the line either way.

## The two files

| File | Role |
|---|---|
| `<user settings folder>/shortcuts.toml` | **Your mapping.** Created from the defaults on the first start and rewritten the moment a binding changes. It sits next to `current.toml` (see [Persistence](commands.md#persistence) for the folder of each platform). |
| `res/shortcuts/default.toml` | **Defaults of this build**, shipped with the application. The application never writes it, and a unit test keeps it equal to the actions in code - editing the copy that ships changes nothing. |

Both are flat tables of one line per action:

```toml
version = 1

[shortcuts]
toggle-ortho = "F8"
```

- An action that is missing from `shortcuts.toml` keeps the default of this build, so a
  file that only overrides one key is enough.
- An action or a key chord this build does not know is skipped, with one line in the
  console - a shortcut file never stops the application.
- A file that cannot be read at all is kept next to itself as `shortcuts.toml.bak` and the
  defaults are used. Delete `shortcuts.toml` to go back to the defaults.
- A key belongs to **one** action: binding a chord another action holds is refused and the
  line says which action owns it.

## Key names

The key comes last, after any modifiers (`Ctrl`, `Shift`, `Alt`, in any order and any
case). A chord is always written back in one order - `Ctrl`, `Shift`, `Alt`, then the key.

| Keys | Names |
|---|---|
| Letters | `A` … `Z` |
| Digits (top row) | `0` … `9` |
| Function keys | `F1` … `F24` |
| Navigation and editing | `Esc`, `Space`, `Enter`, `Tab`, `Backspace`, `Delete`, `Insert`, `Home`, `End`, `PageUp`, `PageDown`, `Left`, `Right`, `Up`, `Down` |
| Punctuation | `Comma`, `Period`, `Minus`, `Equal`, `Slash`, `Backslash`, `Semicolon`, `Quote`, `Backquote`, `BracketLeft`, `BracketRight` |

A modifier on its own is not a chord, and a key outside this table cannot be bound (the
dialog ignores it while it is waiting for a key).

## The actions

| Action id | Default | Runs |
|---|---|---|
| `undo` | `Ctrl+Z` | `undo` |
| `redo` | `Ctrl+Y` | `redo` |
| `toggle-ortho` | `F8` | `snap ortho toggle` |
| `toggle-grid-snap` | `F9` | `snap grid toggle` |
| `toggle-node-snap` | `F3` | `snap node toggle` |
| `toggle-middle-snap` | `F4` | `snap middle toggle` |
| `toggle-beam-snap` | `F5` | `snap beam toggle` |
| `toggle-tangent-snap` | `F6` | `snap tangent toggle` |
| `node-tool` | `N` | `model node tool toggle` |
| `beam-tool` | `B` | `model beam tool toggle` |
| `delete-selection` | `Del` | `delete` |

Each line is the one the matching GUI control queues - `Edit ▸ Undo` and `Edit ▸ Redo` for the two
history actions, the status bar's snapping icons for the snapping modes, the `Nodes` and `Beams` frame
icons for the two tools, the context menu's `Delete` for the deletion - so a key and a click are one
action. `undo` / `redo` step through the model changes a command made, a viewport gesture included: a
graphical move is one `model node move by …` and therefore one entry on both stacks. The two tools are
modes: the key that arms one puts it down again, and arming the beam tool puts the node tool down,
exactly like the icons. `delete` takes no argument: the objects it removes are the ones selected in
the 3D view, one change each and beams first, so `undo` steps back through them object by object.

An action is code, not text: it owns the commands it queues, so `shortcuts.toml` can only
say which key it has and can never carry a command of its own. Adding one is a variant of
`ShortcutAction` in `src/shortcut/action.rs` - id, commands, default chord and a
translated label - plus the line in `res/shortcuts/default.toml` that the test compares
with.

## Editing the mapping

`Help ▸ Keyboard Shortcuts…` (or `shortcut dialog`) lists every action with its key, its
default and the commands it runs. Click a `Keys` cell and press the new chord; `Reset to
defaults` puts the draft back. Nothing is applied until `OK`, which sends one
`shortcut set <action> <chord>` per changed row (or `shortcut reset <action>` when a row
goes back to its default), so the console records exactly what changed and the same
mapping could be typed instead:

```
shortcut                                  # print the mapping
shortcut set toggle-ortho Ctrl+F8         # give the ortho toggle another key
shortcut reset toggle-ortho               # back to F8
shortcut reset                            # every action back to its default
```

A shortcut is inert while the UI owns the keyboard - an open dialog, a context menu, the
snap radius popup or a text field - so a bound key never types into a field or closes a
dialog behind the user.
