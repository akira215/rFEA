# DXF and DWG exchange

`File ▸ Import…` and the `File ▸ Export…` submenu - the `file import "…"` and
`file export "…" [<release>]` commands - exchange drawings with any CAD application
through the open-source
[`acadrust`](https://crates.io/crates/acadrust) engine (DXF ASCII and binary, DWG
native binary, both R12 through R2018+; MPL-2.0 licence, GPL-3.0 compatible).

The commands themselves are described in [`commands.md`](commands.md#file); this page
is the long version of what a drawing becomes in rFEA and what rFEA writes back.

## Choosing the file

`File ▸ Import…` and `File ▸ Export…` - and the bare `file import` / `file export`
commands - open the **operating system's own file dialog** (`rfd`): `IFileDialog` on
Windows, `NSOpenPanel` / `NSSavePanel` on macOS, the XDG Desktop Portal on Linux and
BSDs (with zenity as rfd's fallback, and no GTK build dependency). The dialog offers a
`DXF` and a `DWG` filter, the chosen file's extension selects the format, and the OS
remembers the folder it was left on. The export dialog starts from `drawing.dxf`; a
name typed without an extension takes `.dxf`. On Linux the desktop must provide a
portal backend or zenity at runtime.

## Drawing release

An export is written as one of the releases the engine supports, chosen in the
`File ▸ Export…` submenu or on the command line:

| Format | Releases |
|---|---|
| DXF | 2018, 2013, 2010, 2007, 2004, 2000, R14 |
| DWG | 2018, 2013, 2010, 2007, 2004, 2000, R14 |

- `File ▸ Export… ▸ DXF 2018` (… `DWG R14`) queues `file export dxf 2018` and opens the
  save dialog on that one filter; `file export "<file>" 2013` writes directly. The
  release defaults to **2018**.
- An older release is a real down-save: the writer emits that file version and converts
  or omits the entities it cannot hold. rFEA only writes straight `LINE`s on layers,
  which every listed release holds, so a member survives all of them.
- The release is visible in the file (`$ACADVER` in a DXF, the DWG version code) and in
  the console line, e.g. `exported 12 beams and 3 layers to frame.dwg (DWG 2013)`.

## What is imported

| Drawing entity | rFEA |
|---|---|
| `LINE` | one beam |
| `LWPOLYLINE`, `POLYLINE`, `POLYLINE2D`, `POLYLINE3D` | one beam per straight segment between consecutive vertices; a **closed** polyline also gets the last-to-first segment |
| `POINT` | one node |
| anything else | ignored, and counted in one console line |

- A polyline's **bulge** (an arc segment) is not an arc in rFEA: the segment is the
  straight chord between the two vertices. Export never writes arcs either.
- A block reference (`INSERT`) is **not exploded**: only the entities drawn in model
  space are read.
- Entity colour is not imported; the **layer** decides the colour (see below).

## Nodes, and why there are no duplicates

Members and nodes are the model: an end is a node, and two ends on one point share
one node.

- Every endpoint is quantised to **one micrometre** - the model's geometric tolerance -
  so two ends that a conversion left a fraction of a micrometre apart still land on
  one node.
- An endpoint the model already holds is **reused**, so importing a drawing next to
  existing geometry connects to it instead of stacking a second node on the point.
- A segment between a pair of nodes that already carries a beam is skipped; the
  same drawing imported twice adds nothing the second time.
- The geometry cleaner runs after the import as it does after every model change:
  a node lying on a member is inserted into it, two crossing members get the node
  where they meet, and coincident nodes are merged.

## Layers are groups

rFEA has no layers: a member's colour is its **group**'s, and a drawing's layers map
onto them.

- An entity's layer becomes the group its member joins. The name is compared
  **case-insensitively** (DXF layer names are), so `Walls` and `WALLS` are one group.
- A group that already exists **keeps its colour**: importing into a model that has
  `Walls` paints the new members with that group's colour.
- A layer no group holds creates one, named after the layer. A name another group
  already holds gets a number (`Walls 2`, …), exactly like `model group add`.
- The new group is painted with the **layer's colour**, converted from its ACI or true
  colour - opaque, because a drawing has no alpha for a layer colour. AutoCAD's colour 7 -
  the default pen, white on a dark background and black on a light one - and a layer without
  a usable colour take rFEA's default group colour, RGBA `250/250/250/255`.
- A layer that carries only points creates no group: a node has no group.

## Units

rFEA stores metres. A drawing says what its units mean in its `$INSUNITS` header
variable.

| `$INSUNITS` | One drawing unit |
|---|---|
| 1 | 25.4 mm (inch) |
| 2 | 304.8 mm (foot) |
| 4 | 1 mm |
| 5 | 10 mm (centimetre) |
| 6 | 1 m |
| … | the other AutoCAD codes, survey units included |
| 0, absent, unknown | the **project length unit** (`units length`, `m` by default) |

- Import multiplies every coordinate by that factor.
- Export writes every coordinate in the **project length unit** and sets `$INSUNITS`
  accordingly (`4` for `mm`, `5` for `cm`, `6` for `m`), so a CAD application reads the
  drawing at its real size.
- The console names the unit an import used, so a scale surprise is one line away.

## What is exported

- one **layer per group**, named after the group and painted with the group's colour.
  A DXF/DWG layer colour has no alpha, so a group's alpha factor stays in rFEA: the layer
  takes the group's RGB. DXF forbids `< > / \ " : ; ? * | =` in a table name, so those
  characters (and control characters) become `_`; a name two groups would share after that
  (or by case) gets a number, and a group named like the drawing's built-in `0` layer takes
  that layer over;
- one `LINE` per beam, on the layer of its group, drawn ByLayer;
- **no points**: a node is one end of a member, not a `POINT` entity;
- no arcs, text, hatches or blocks - the model holds straight members only.

Export overwrites an existing file without asking: pick another name in the dialog to
keep it.

## Limits

- Only lines, polylines and points are exchanged; the rest of a drawing is ignored on
  import and never written on export.
- The geometry is read from model space; layouts, external references and the contents
  of blocks are not.
- A very large drawing is parsed on the command's frame, like a settings file load, and
  can take a moment; the reactive shell resumes as soon as the import is done.
