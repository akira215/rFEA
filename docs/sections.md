# Beam sections

A **section** is the cross-section of the members of a group: the profile a beam is made of.
It is a model record of its own - it has an id the model attributes and never reuses, a unique
name, and every change to it is on the undo history - and a group names the one its members
use ([`model group section`](commands.md#model)). Several groups may share one section.

Sections are managed with the [`section`](commands.md#section) command: `section list` prints
them, `section add parametric …` builds a profile, `section dialog` opens the creation dialog,
and the `Sections` sheet of the properties panel lists them and opens the same dialog.

## How a section is described

The `+` row of the `Sections` sheet opens a **menu of the five methods** a section can be
described with, and each item is the command line that does the same thing:

| Method | Line | State |
|---|---|---|
| Parametric | `section dialog` | available: a family and its dimensions (see below) |
| Variable | `section variable` | answers what it will open (one profile interpolated between the two ends of a member) |
| Library | `section library` | answers what it will open (the commercial catalogue) |
| User library | `section user` | answers what it will open (the profiles the user saved) |
| Custom | `section custom` | available: an outline drawn in the 2D editor (saved into a section in a later phase) |

A method whose tool has not landed yet is still a **valid, typeable line**: it answers
`! … is not available yet - it will …` and points at this document, so the menu never does
something the console cannot explain.

## Custom sections

`Custom` in the menu, or `section custom` in the console, asks for a **name** and then opens the
**custom-section editor**: a 2D canvas in its own tab of the 3D view's group, titled with the
name the line printed. The name is made unique like any other record's (`Bar` becomes `Bar 2`
while it is taken). One draft at a time - choosing `Custom` again replaces it, and the log names
the draft it discarded. The tool sidedock's `Sections` tab carries a **`New Custom`** button that
opens the same name dialog, so the editor is one click away from where sections are worked on.

- **The plane is the beam's local Y-Z**: `Y` to the right (the member's reference axis), `Z` up.
  The `Y` axis is drawn green and the `Z` axis blue; `X`, along the member, is not drawn.
- **The grid** is 10 mm with a 100 mm line every tenth cell, in the colours of
  `UI Settings ▸ Grid`. A level whose cells are too small to read is not drawn.
- **The view** pans, zooms and turns **in its own plane** with the same chords as the 3D camera
  (`UI Settings ▸ Navigation`): the orbit chord turns the canvas, the pan chord pans it and the
  wheel zooms. It can never tilt out of the plane.
- **The orientation gizmo** sits where `gizmo corner` and `gizmo size` put it - the same place,
  and the same balls, spokes and hover behaviour as the 3D view's (`View ▸ Gizmo` settings). It
  draws the two axes of the plane only: clicking a ball turns the plane until that axis points
  **up** (`Z`, `-Z`, `Y` or `-Y`), gliding as the 3D camera does, and dragging it turns the plane
  in its own plane.
- **The line tool** is the 3D one's twin. A crosshair stands on the snapped point with the `Y`
  and `Z` fields beside it, in **millimetres**; typing digits takes the first field over, `,` or
  `Tab` locks it and hands the keys to `Z`, `Enter` places the point, and a click places the point
  under the crosshair. A locked field pins that coordinate and leaves the other to the pointer,
  like the 3D crosshair. **Every line starts and ends at a point of the draft**: placing the second
  point of a line creates it between two points, a point the draft already holds is reused (two
  lines drawn onto the same place share one point, rather than a pair of values a nanometre apart),
  and the placed line continues from its end, so an outline is a chain of clicks. `Esc` puts the
  tool down - the console records `section tool line off` - and the line in hand goes with it; the
  drawn ones stay.
- **The node tool** (`section tool node on`) places **one point per click**, on the same crosshair
  and the same `Y`/`Z` block, and queues `section point <y> <z>` for each: the line and the typed
  coordinate are one action. It reads `snap node` and `snap grid` only - the middle, beam and ortho
  locks describe an edge, and a point has none - and every point starts a fresh block, so the two
  fields of each are read (or locked) for that point alone. A point placed where the draft already
  holds one reuses it, which is what makes the command idempotent; the point is ringed as open
  until two lines meet it.
- **With every tool down the canvas is in its selection mode** - the editor's select tool, the 2D
  twin of the 3D view's:
  - The pointer highlights the **point** under it, or the **line** when no point wins, in the
    `Nodes` / `Beams` hover colours: a point ring is the 3D node's own ring and a line the beam's
    own highlight, so a pick reads the same in both views.
  - A **click** names the object: `section select point <id>` or `section select line <id>`
    (`Shift` + click is the `toggle` form). The ids are **1-based** like every id of the
    application, and `section select` is the one place the draft's indices meet them.
  - A click on the **empty canvas** arms the rectangle: it follows the pointer and the next click
    commits it - **leftwards** a crossing selection (anything touched), **rightwards** an enclosing
    one (only what is wholly inside) - in the colours, dashes and fill of `select window`.
  - A **drag** on the empty canvas draws the **lasso**, committed by its release; it is always a
    crossing selection, exactly like the 3D lasso.
  - An empty box clears the pick (`section select clear`), and `Esc` drops an armed box or a
    running gesture without a command - neither ever changed the draft.
  - A **drag of a picked point or line** moves it: what travels is the picked points **and both
    ends of every picked line**, so a line picked on its own moves as if its two points had been
    picked. The block reads `Dist` and `θ` on the free plane, `ΔY` and `ΔZ` when a `snap node` /
    `snap middle` capture gives the target, and one `Dist` along the `snap ortho` axis. The free
    plane is the only plane the editor has, so a move never asks for a height, and `snap grid`
    rounds the pointer onto the 10 mm lattice. The moved geometry is previewed as a ghost at the
    `Nodes ▸ Ghost` transparency, the release (or `Enter`) queues **one** `section move by <dy>
    <dz>`, and `Esc` cancels the whole gesture.
- **Points are first-class**: the draft is the list of its **points** and the **lines** that run
  between them, so a point no line uses is still a point of the draft - it is drawn, and the next
  line can start or end on it. A point that **fewer than two lines** meet is not part of the
  outline yet, so it wears a thin **ring**: the mark of an open point (the end of a chain, or a
  point drawn on its own). The ring is a read-out, never a record - the line that joins the point
  drops it on the next frame, so what is ringed is exactly what the geometry still lacks.
- **The locks** are the 3D snapping modes, with the same meaning:
  - `snap ortho` confines the far end to one axis through the line's first point - the axis the
    pointer runs along on screen (`+Y`, `-Y`, `+Z`, `-Z`) - and the block turns into **one
    distance field** labelled with that direction; an object snap under the pointer wins over it (see
    the precedence below).
  - `snap middle` captures the middle of a line already drawn, and `snap beam` captures a point
    **along** a line; the block then reads **`From start`**, the distance from the line's start,
    and a typed distance places the point on the line (outside it is refused).
  - `snap node` captures the nearest **point of the draft** (so two lines meet exactly) and
    `snap grid` rounds the coordinates the pointer is free to move onto the 10 mm lattice.
  A captured point wears a small ring in the crosshair colour. A **locked field** owns its
  coordinate, so nothing is captured while one is in hand - but the **ortho lock does not**: a point,
  a middle or an edge under the pointer takes the crosshair even with `snap ortho` on, and the block
  shows that object's coordinates instead of the one distance (the axis is back as soon as the
  pointer leaves the object).
- **The right-click menu** offers `Close contour` and `Finish section`, each queueing its own
  `section close` / `section finish` line, so a menu click and a typed line are the same action.
  `Close contour` adds the line from the last point drawn back to the open start of its chain: it
  walks back along the chain while the point it meets meets two lines, and stops on the point that
  meets one, so a rectangle drawn as a chain closes back onto its first corner. A contour that is
  closed already, a single line or a junction changes nothing, and the console says so. Closing
  also ends the chain, so the next click starts a new one. `Esc` closes the menu instead of
  putting the tool down.
- **`Finish section`** reads the closed contour and meshes the material inside it:

  - **The inside is decided by containment**, not by the drawing order. A loop that sits inside an
    **odd** number of other loops is a **hole**, an even number is a solid outline - so a hole is
    found whichever way it was drawn (clockwise or counter-clockwise), and a piece of material
    inside a hole (an island) is a second solid part. The loops are stored the way the rest of the
    model reads them: outlines counter-clockwise, holes clockwise.
  - **The material is triangulated**: holes are bridged into their outline by a segment that
    touches nothing, and the resulting polygon is ear-clipped. Arcs are sampled by a chord
    tolerance (0.05 mm), so a section of straight edges - one drawn here - is meshed exactly.
  - The console reports what was found (`finished: 1 outline, 1 hole, 8 triangles, A 96 cm2`) and
    the canvas fills the material with a faint overlay until the next edit. An open chain, a point
    no line uses, a junction, a crossing or a hole touching its outline is refused with the reason.
  - The mesh is **derived, never stored**: it is what the stress computation of a section will run
    on (the torsion constant and the stresses of a custom outline come from it), and saving the
    finished contour as a section arrives with that step.
- **Every object is one command**: the line tool queues `section line <y1> <z1> <y2> <z2>`
  (millimetres) and the node tool `section point <y> <z>`, the lines a user can type, and the ends
  of a line resolve to points of the draft; a selection, a box, a lasso and a move are
  `section select …` and `section move by …`, so the pointer and the console are one action
  throughout. The draft is transient - it is not a model record and not on the undo history - and
  saving it into a section (`model section save`) arrives in a later phase.
- **The pane of the tool sidedock's `Sections` tab** carries the editor's two frames beside its `New
  Custom` button: `Geometry`, whose five icon-only buttons (their names on hover) put one drawing
  tool in hand - create node, line, construction line, circle, radius - and `Tessellation`, the
  room the mesh controls will fill. Every button queues the `toggle` form of its line -
  `section tool <node|line|construction|circle|radius> toggle` - so a click and a typed line are
  one action; the icon of the tool in the editor's hand reads as lit, and a second click puts it
  down, which is how the canvas reaches its selection mode. `node` and `line` are the two tools the
  canvas draws with today; the other three answer what they will draw, with this document, until
  their phase lands. Both frames are **disabled while the 3D view is the one in front**, because
  their tools act on the section view.
- **How the draft is drawn is a user setting** - `sections point size|color`, `sections line
  width|color` and `sections ring diameter|color`, queued by the `Style` group of `Geometry` and
  stored in `[section-editor]` of `current.toml`: the point marker 2 mm in red, the line the
  near-white 1.6 pt the editor has always drawn with, and the ring of an open point 8 pt beyond the
  marker in red. A point marker is a **world** size (millimetres, scaled by the zoom); a line and a
  ring are screen sizes (points), so the ring keeps its weight at any zoom.

## Geometry

The geometry of a section is drawn in the beam's local **Y-Z plane**: `Y` is horizontal (the
member's reference axis, which the orientation angle turns) and `Z` vertical. It is one or more
**closed loops** of straight and circular segments; the first loop is the counter-clockwise
outline, the following ones are clockwise **holes** (a tube is an outer circle and a concentric
hole). That representation covers every parametric profile, a profile drawn in the editor and
one read from a drawing, and the measurements below are exact for it - a round bar answers
`pi d²/4`, never the area of a polygon that approximates the circle.

A profile's **dimensions are always millimetres** - `section add … d=20` is a 20 mm bar in a
metre project as well as in a millimetre one - and the model stores the metres they convert to.

The geometry is stored in the project document as `[[sections.contours]]` (see
[`project-file.md`](project-file.md)); the parametric recipe (`shape` and its dimensions) is kept
beside it so the profile can be opened for editing again. The model stores **SI metres**.

## What a section measures

| Value | Meaning | Unit printed |
|---|---|---|
| `A` | enclosed area | `cm²` |
| `Iy` | second moment about the horizontal centroidal axis - the strong axis of an I profile standing on its web | `cm⁴` |
| `Iz` | second moment about the vertical centroidal axis | `cm⁴` |
| `Iyz` | product of inertia about the centroidal axes (a solver value, not printed) | `cm⁴` |
| `J` | Saint-Venant torsion constant | `cm⁴` |
| `kY`, `kZ` | Timoshenko shear correction factors (dimensionless) | - |

The area, the centroid and the second moments are integrated **in closed form** from the outline
(Green's theorem over straight and circular edges), so they are exact. `J` depends on the profile
family rather than on the outline alone, so the family supplies it and records how it was found
(`exact` today; thin-walled and numerical methods arrive with the families that need them). The
values are **recomputed whenever the geometry changes and on every load**, and never stored: the
file cannot carry a stale number.

## The parametric families

| Family | Token | Dimensions |
|---|---|---|
| Round bar | `round` | `d` |
| Round tube | `pipe` | `d` (outer), `t` (wall) |
| Rectangular bar | `rect` | `h` (height), `b` (width) |

```text
section add parametric round "Bar 20" d=20
section add parametric pipe  "Tube 20x2" d=20 t=2 group 2
section add parametric rect  "Plate" h=200 b=20
```

The dimensions are typed in **millimetres**, always - a profile is described in mm (`IPE 200`
is `h=200`, `b=100`), so the project length unit does not apply to them - and the model stores
the metres they convert to. A profile with a
dimension that is not positive, or a wall that leaves no opening, is refused before anything is
built. The rest of the catalogue - square and rectangular tubes with their corner radii, the
T/U/L/I shapes with inner fillets, the flanges in the middle, the variable sections and the
commercial library - arrives as new tokens beside these three.

## The dialog

`section dialog` (and the `+` row of the `Sections` sheet) opens the **Section** dialog: pick a
shape, type its dimensions, read the live preview and the computed values, pick the group the
profile is assigned to (the current group by default, `- None -` for none) and press `OK`. The
dialog queues one line - `section add parametric … [group <id>]` - so the console records the
creation exactly as a typed command, and the profile and its group binding are one undo entry.

## Formulas

With `A` the area and the centroid at `(ȳ, z̄)`:

- centroid: `ȳ = ∫∫ y dA / A`, `z̄ = ∫∫ z dA / A`;
- second moments: `Iy = ∫∫ z² dA - A z̄²`, `Iz = ∫∫ y² dA - A ȳ²` (parallel-axis theorem);
- round bar: `J = π d⁴ / 32`, `k = 6/7`;
- round tube (outer `D`, inner `d = D - 2t`): `J = π (D⁴ - d⁴) / 32`, `k = 1/2`;
- rectangular bar (`a` the longer side, `b` the shorter):
  `J = a b³ [1/3 - 0.21 (b/a)(1 - b⁴ / (12 a⁴))]`, `k = 5/6`.
