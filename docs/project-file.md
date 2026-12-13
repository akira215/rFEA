# Project document (`.rfea`)

`file open`, `file save` and `file save as` - `File ▸ Open…`, `File ▸ Save` and
`File ▸ Save as…` - read and write the whole session in one **TOML text file** with the
`.rfea` extension. The file is plain, hand-editable text: no binary section, no line endings
to preserve. See [`commands.md`](commands.md#file) for the command forms.

## What the document holds

- the **geometry**: every group, node and beam, with the ids the model attributed;
- the **current group** - the group a member created next joins;
- the **project units** (length, angle, force);
- the **project-level fields of the ground grid** (visibility, cell size, subdivision);
- the **reserved sections** of the features that will consume the model:
  `[sections]`, `[materials]`, `[supports]`, `[loads]`, `[load-combos]`, `[joints]` and
  `[results]`.

It never holds **view state** (camera, projection, colours, panels, selection) and never a
**user setting** (fonts, colours, console, tiles): those live in `current.toml` (see
[`commands.md`](commands.md#settings)). The grid is deliberately split: its fading distance and
its two line greys are a user setting, its visibility, cell size and subdivision are the
model's ground plane and therefore the document's. The same split applies to the **recent
projects** list of `File ▸ Open recents`: it is stored in `current.toml`, not in the document.

## Layout (version 1)

```toml
# rFEA project document - see docs/project-file.md
version = 1

[units]
length = "m"            # m | cm | mm
angle = "deg"           # deg | rad
force = "kN"            # N | daN | kN

[grid]
visible = true
cell = 1.0              # one minor cell, in world units
subdivision = 10        # minor cells between two major lines

[model]
current-group = 1

[[groups]]
id = 1
name = "Default"
color = [250, 250, 250]

[[nodes]]
id = 1
x = 0.0                 # SI metres
y = 0.0
z = 0.0

[[beams]]
id = 1
start = 1               # node ids
end = 2
group = 1               # group id - its colour paints the member
orientation = 0.0       # radians about the member axis, from the horizontal

# --- reserved for the features that will consume the model ---
[sections]
[materials]
[supports]
[loads]
[load-combos]
[joints]
[results]
```

- **Coordinates are SI metres**, whatever the project unit is: the unit below `[units]` only
  chooses what the interface shows, exactly like the model itself.
- **Ids belong to the model** and are written verbatim. On opening, the next-id counters
  restart one past the highest record. Opening also clears the undo history and the
  selection, so a number reused after a document that dropped its highest record can never
  alias a stale reference.
- **A missing section is the defaults.** `version` is the only required key; a document that
  lacks `[units]` or `[grid]` leaves those session values untouched, and missing geometry
  arrays are empty.

## Reserved sections

`[sections]`, `[materials]`, `[supports]`, `[loads]`, `[load-combos]`, `[joints]` and
`[results]` are **not interpreted by this build**. They are read as opaque TOML and written
back unchanged when the project is saved again, so a document written by a build that fills
them keeps its content here. When the corresponding feature lands, it defines the records
inside its section (adding fields is backward-compatible: every section is optional and every
unknown key it does not read is preserved by the reserved-table mechanism).

`[results]` is reserved for the solver: `file save` after a computation will store what the
solver produced, and a project opened without a solver build keeps it.

## Version and converters

`version` is the schema version (`PROJECT_VERSION` in `src/io/project.rs`, currently `1`).

- A file with a **higher** version is refused: `the project file is from a newer rFEA
  (version N, this build reads 1)`. It is never guessed at, and an open that fails changes
  nothing.
- A **converter** reads an older version and writes the current one. The version is the first
  thing to inspect; every field of the current schema is optional (bar `version`), so a
  layout that only gained keys reads an older file with the defaults.
- `file save` always writes `version = 1` and the current key set.

## Validation on open

The whole document is validated against the model's own rules (`Model::from_parts`) before
anything is applied:

- at least one group, with unique ids, unique non-empty names;
- node and beam ids unique and greater than zero, coordinates and orientations finite;
- a beam whose two ends are nodes the document holds, in a group it holds, and not on itself;
- a `current-group` the document does not hold falls back to the lowest group id;
- units the application knows (`m`/`cm`/`mm`, `deg`/`rad`, `N`/`daN`/`kN`).

A document that fails prints `nothing opened: …` and leaves the model, the units, the grid
and the history exactly as they were. The file is never modified by an open.

## Saving

`file save` writes the document of the moment to the file the session is attached to; a
session that was never saved or opened asks for a name first (`file save as`). The write is
atomic (`.tmp` + rename), so an interrupted save leaves either the old file or the new one -
never a truncated one. The project file name is shown at the top of the `File` menu
(`Untitled` until the session is attached to one).

## A new project

`file new`/`File ▸ New` starts an empty project: the model goes back to its one `Default`
group and no geometry, the project units and the grid's visibility/cell/subdivision return to
their defaults, the current group is the default one, the undo history is cleared and the
session detaches from its file (the `File` menu shows `Untitled` again, and the reserved
sections are dropped with the document). User settings - colours, fonts, the grid's fade and
greys, the panel layout - are untouched: `file new` resets the project, not the application.

## Unsaved changes

Whether the document holds work that is not on disk is tracked as a flag: every model change
(including an import and an undo/redo), a units change, the grid's visibility/cell/subdivision
and the current group mark it dirty; opening, saving and `file new` clear it.

`file new` and `file open` would throw that work away, so they **hold the request back** and
open the **Unsaved changes** dialog instead of running. The dialog reads *You have unsaved
changes. What would you like to do before leaving?* and offers three answers:

| Answer | Effect |
|---|---|
| `Save` | Writes the document first - asking for a file name when the session has never been saved - and then performs the waiting `file new` / `file open`. A failed save, or a dismissed save dialog, cancels the waiting action. |
| `Discard` | Performs the waiting action without saving. |
| `Cancel` | Performs nothing; the project stays exactly as it was. `Esc` and a click on the backdrop are this answer. |

The dialog's buttons and every other control are the commands `file unsaved save`,
`file unsaved discard` and `file unsaved cancel`, so the whole flow is typeable and appears in
the console log. `file save` on its own never asks: it writes the file and clears the flag.
