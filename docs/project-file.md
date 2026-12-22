# Project document (`.rfea`)

`file open`, `file save` and `file save as` - `File ▸ Open…`, `File ▸ Save` and
`File ▸ Save as…` - read and write the whole session in one **TOML text file** with the
`.rfea` extension. The file is plain, hand-editable text: no binary section, no line endings
to preserve. See [`commands.md`](commands.md#file) for the command forms.

## What the document holds

- the **geometry**: every section, material, group, node and beam, with the ids the model
  attributed;
- the **current group** - the group a member created next joins;
- the **project units** (length, angle, force);
- the **project-level fields of the ground grid** (visibility, cell size, subdivision);
- the **reserved sections** of the features that will consume the model: `[supports]`,
  `[loads]`, `[load-combos]`, `[joints]` and `[results]`.

It never holds **view state** (camera, projection, colours, panels, selection) and never a
**user setting** (fonts, colours, console, tiles): those live in `current.toml` (see
[`commands.md`](commands.md#settings)). The grid is deliberately split: its fading distance and
its two line greys are a user setting, its visibility, cell size and subdivision are the
model's ground plane and therefore the document's. The same split applies to the **recent
projects** list of `File ▸ Open recents`: it is stored in `current.toml`, not in the document.

## Layout (version 6)

```toml
# rFEA project document - see docs/project-file.md
version = 6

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

[[sections]]
id = 1
name = "Pipe 20"
shape = "pipe"          # the profile family the section was built from
[sections.definition]   # its dimensions, in SI metres
d = 0.02
t = 0.002
[[sections.contours]]   # the outline it is measured from (see below)
[[sections.contours.edges]]
from = [0.01, 0.0]
to = [-0.01, 0.0]
[sections.contours.edges.arc]
center = [0.0, 0.0]
radius = 0.01
ccw = true
[sections.mesh]         # optional: the tessellation of the outline (see sections.md)
size = 0.005            # global target edge length, in metres
sites = [{ at = [0.02, 0.03], size = 0.002, radius = 0.008 }]
fixed = [[0.02, 0.03]]
vertices = [[0.0, 0.0], [0.01, 0.0]]    # metres
triangles = [[0, 1, 2]]                 # counter-clockwise index triples
[[sections.mesh.curves]]                # optional: local density along an object
points = [[0.0, 0.05], [0.1, 0.05]]     # the sampled polyline, `[y, z]` metres
size = 0.0025                           # target edge length on the curve, metres
radius = 0.01                           # the global length is back this far away, metres
[[sections.construction]]                # optional: construction objects (custom sections)
from = [0.0, 0.005]                      # an edge, metres - a construction circle is two arcs
to = [0.01, 0.005]

[[materials]]
id = 1
name = "S235"
standard = "EN 10025-2" # optional: the standard it refers to
young = 2.1e11          # Pa
poisson = 0.3           # -
shear = 8.1e10          # Pa
density = 7850.0        # kg/m3
expansion = 1.2e-5      # 1/K
yield = 2.35e8          # Pa
tensile = 3.6e8         # Pa, optional like every characteristic
conductivity = 50.0     # W/(m*K)
specific-heat = 450.0   # J/(kg*K)

[[groups]]
id = 1
name = "Default"
color = [250, 250, 250, 255]   # [r, g, b, a] - the fourth number is the alpha factor
section = 1             # optional: the section its members are made of
material = 1            # optional: the material its members are made of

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

## Sections

A `[[sections]]` entry is a beam profile the model measured once and carries with the document
(see [`sections.md`](sections.md) for the catalogue and the formulas):

- `id`, `name` - the id the model attributed and the unique name;
- `shape` - the parametric family it was built from (`round`, `pipe` or `rect`), or `custom` for a
  profile drawn in the custom-section editor (its outline is the whole geometry, there is no
  dimension table);
- `[sections.definition]` - the dimensions the family was built with, in **SI metres** (the
  Section dialog and `section add` take **millimetres**; the file keeps the model's SI), keyed as
  the command line spells them (`d = 0.02`, `h = 0.2`, …);
- `[[sections.contours]]` - the outline itself: closed loops of `[[sections.contours.edges]]`, each
  an edge from `from` to `to` (arrays of two metres) that runs on the `[sections.contours.edges.arc]`
  circle (`center`, `radius`, `ccw`) when it is curved. The first loop is the counter-clockwise
  outline and the following ones are clockwise holes.
- `[sections.mesh]` - optional: the **tessellation** of the outline (built with the draft as soon
  as its contour closes, saved by `section save`). `size` is the global target edge length in metres, `sites` the local
  density edits placed at a point (`at`, `size`, `radius`, all metres), `curves` the local density
  edits placed along an object (`section mesh density`): each holds the sampled polyline `points`
  (arrays of `[y, z]` metres; a straight line is its two ends, an arc is sampled at the local
  length), the target edge length `size` on it and the `radius` at which the global length is back.
  `fixed` lists the nodes the user added or refined, `vertices` the mesh nodes (arrays of `[y, z]`
  metres) and `triangles` its counter-clockwise index triples. `curves` is written only when there
  is one, so a section without object density looks exactly like a version-3 record. The **mesh
  itself** is stored, not just its recipe, so a saved section's nodes and elements come back
  unchanged.
- `[[sections.construction]]` - optional: the **construction objects** of a custom section that
  guided its tessellation (`section construction`), each an edge like a contour edge (`from`, `to`,
  optional `arc`) in metres. A construction circle is stored as its two half-turn arcs; `section
  edit` folds them back into the circle. Absent for a section without construction objects.

The **outline is authoritative**: the section is measured from it when the document opens, and the
`shape` + `definition` are the recipe that lets the dialog edit the profile again. A record that
gives only the recipe is rebuilt from it. The measured values (area, `Iy`, `Iz`, `J`, `ky`, `kz`)
are **not stored** - they are derived, so a file can never carry a stale one. The tessellation is
the exception: it is a user-edited mesh (local density edits, added nodes) and therefore part of
the record. A `custom` section's `J`, `ky` and `kz` read `(pending)` until the torsion finite
element computation on its mesh lands.

`section = N` in a `[[groups]]` entry makes that group's members be made of section `N`; it is
optional, and a group without one has no profile (`- None -` in the group table).

## Materials

A `[[materials]]` record is the nine characteristics of a material **in SI** (Pa, kg/m³,
1/K, W/(m·K), J/(kg·K)) with the id the model attributed, its unique name and the optional
`standard` it refers to (`EN 10025-2`, `ASTM A572/A572M`, …). The record is validated on open
the way `material save` validates it: a blank name, a non-finite value, a Young modulus,
shear modulus, density or specific heat that is not greater than zero, a negative yield
strength, tensile strength or conductivity or a Poisson ratio outside `(-1, 0.5)` refuses the
document with `material N: …`. Every key is optional: a record written before the tensile
strength existed reads `tensile` as zero, which is a strength "not stated".

`material = N` in a `[[groups]]` entry makes that group's members be made of material `N`;
it is optional, and a group naming a material the document does not hold is refused. A
material a group names cannot be deleted (`material delete`).

**Every material the model holds is written here**, wherever it came from: `material custom`
with `material save`, an entry loaded from the default or user library (`material load`), or
a project record edited through `material edit`. A library entry becomes the project's **own
copy** under a fresh id, so the document is self-contained - `file open` brings the whole list
back without the library files, and saving or editing the project never writes the libraries
(`res/materials/default.toml` is read-only; `user_settings/materials.toml` changes only on
`material user save|export|delete`).

**Every section the model holds is written here**, wherever it came from: a parametric profile
(`section add parametric`, the Section dialog), a profile drawn in the custom-section editor
(`section save`), or an entry added from the user section library (`section user add`). A
library entry becomes the project's **own copy** under a fresh id, so the document is
self-contained - `file open` brings the whole list back, each section editable with `Edit
Section`, without the library folder - and saving or editing the project never writes the
library (`user_settings/sections/` changes only on `section user save|export|delete`).

## Reserved sections

`[supports]`, `[loads]`, `[load-combos]`, `[joints]` and
`[results]` are **not interpreted by this build**. They are read as opaque TOML and written
back unchanged when the project is saved again, so a document written by a build that fills
them keeps its content here. When the corresponding feature lands, it defines the records
inside its section (adding fields is backward-compatible: every section is optional and every
unknown key it does not read is preserved by the reserved-table mechanism).

`[results]` is reserved for the solver: `file save` after a computation will store what the
solver produced, and a project opened without a solver build keeps it.

## Version and converters

`version` is the schema version (`PROJECT_VERSION` in `src/io/project.rs`, currently `6`).

- A file with a **higher** version is refused: `the project file is from a newer rFEA
  (version N, this build reads 6)`. It is never guessed at, and an open that fails changes
  nothing.
- A **converter** reads an older version and writes the current one. The version is the first
  thing to inspect; every field of the current schema is optional (bar `version`), so a
  layout that only gained keys reads an older file with the defaults. Version 1 files (no
  `[sections.mesh]`), version 2 files (no `[[sections.construction]]`), version 3 files (no
  `[[sections.mesh.curves]]`), version 4 files (no `[[materials]]` - the reserved
  `[materials]` table's empty form reads as "no material", and a group carries no `material`
  key) and version 5 files (a group colour of three numbers, `[r, g, b]`, which reads as an
  opaque `[r, g, b, 255]`) open unchanged.
- `file save` always writes `version = 6` and the current key set.

## Validation on open

The whole document is validated against the model's own rules (`Model::from_parts`) before
anything is applied:

- at least one group, with unique ids, unique non-empty names;
- section and group names unique and non-empty, section ids unique and greater than zero, every
  group naming a section the document holds, and every section record describing a profile this
  build reads (a known `shape`, its dimensions, and a closed outline that encloses an area); a
  stored `[sections.mesh]` must cover that outline - finite vertices, in-range counter-clockwise
  triangles, every triangle inside the material and the triangle area matching the section's;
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
