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
| User library | `section user` | available: the profiles the user saved (see *User library* below) |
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
`Enter` in the name field is `OK`: a valid name opens the editor exactly as a click on `OK` would,
and a name the line cannot carry - blank, or holding a double quote - changes nothing and raises a
warning on the status bar.

The editor tab is the section's name, and **right-clicking the tab** offers `Rename`: the title
becomes a text field in the tab with the whole name selected, `Enter` (or a click anywhere else)
commits it and `Esc` puts the rename down. The name committed is the `section name` line: it is
made unique among the sections of the project (`Bar` becomes `Bar 2` while the project holds a
`Bar`, `Bar 4` while `Bar 2` and `Bar 3` are taken too), so a draft can never carry, or be saved
under, a name the project already has.

- **The plane is the beam's local Y-Z**: `Y` to the right (the member's reference axis), `Z` up.
  The `Y` axis is drawn green and the `Z` axis blue; `X`, along the member, is not drawn.
- **The grid** is 10 mm with a 100 mm line every tenth cell, in the colours of
  `UI Settings ▸ Grid`. A level whose cells are too small to read is not drawn.
- **The view** pans, zooms and turns **in its own plane** with the same chords as the 3D camera
  (`UI Settings ▸ Navigation`): the orbit chord turns the canvas, the pan chord pans it and the
  wheel zooms - scrolling up zooms in, the direction the 3D camera's wheel has. It can never tilt
  out of the plane. A **double click of the middle mouse button** on the canvas fits the view to
  everything the draft draws (`section zoom all`) - the same line the right-click menu's `Zoom All`
  item queues, with the roll kept.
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
  and the placed line continues from its end, so an outline is a chain of clicks. The draft's
  **intersections are resolved** in the same click (see *Points are first-class* below): a line
  drawn across another line or a fillet arc gets a point where they meet and both are split
  there; across a circle it is cut at the circumference, and a circle two points of the outline
  sit on is cut into arc edges between them (a line crossing a circle twice leaves two
  selectable arcs, as two crossing circles cut each other into arcs); and a line ending on
  another line or an arc cuts it. The line
  in hand is drawn as a **ghost** - the draft line's width in the `Beams ▸ Ghost` colour
  (`beams ghost color`), like the 3D beam tool's ghost member - so the edge being edited reads
  apart from the lines already placed until it is validated. `Esc` puts the
  tool down - the console records `section tool line off` - and the line in hand goes with it; the
  drawn ones stay.
- **The point tool** (`section tool point on`) places **one point per click**, on the same crosshair
  and the same `Y`/`Z` block, and queues `section point <y> <z>` for each: the line and the typed
  coordinate are one action. It reads the same locks as the line tool's ends - `snap node`,
  `snap middle` (the middle of a drawn line), `snap beam` (a point along a drawn line or a circle's
  circumference, `From start` for a typed distance) and `snap grid`, the 3D point tool's own set;
  `snap ortho` runs its axis through the point the step in hand holds - the line's first point, the
  point a circle or an arc placed before - so it applies to the edge tools, not to a lone point -
  and every point starts a fresh block, so the two fields of each are read (or locked) for that
  point alone. A point placed where the draft already
  holds one reuses it, which is what makes the command idempotent; the point is ringed as open
  until two lines meet it - and a point placed **on a line or a fillet arc** splits that edge in
  two with the new point in the middle (see *Points are first-class* below).
- **The rectangle tool** (`section tool rectangle`) draws a rectangle from its two **opposite
  corners**, each entered by the same mechanisms as any other point (`Y`/`Z` block, `snap node`,
  `snap middle`, `snap beam`, `snap grid`). After the first corner a **ghost rectangle** follows
  the crosshair - the four sides the second corner would close - and the second corner completes
  it as one `section rectangle <y1> <z1> <y2> <z2>` line (millimetres, normalised to the low
  corner then the high one): the four straight edges and their four corner points are one edit
  and one undo entry, and the draft's intersections are resolved afterwards like every outline
  edit. `snap ortho` is not applied to the second corner - the rectangle's edges lie on the axes
  already, and an axis through the first corner would collapse it to nothing - and a corner on the
  first corner's `Y` or `Z` makes no rectangle, so the first corner stays in hand. `Esc` queues
  `section tool rectangle off` and drops the corner in hand.
- **The circle tool** (`section tool circle <method>`) draws a circle in one of three ways, picked
  from the context menu of the circle icon in the `Geometry` frame:
  - **`Center + Radius`** (`section tool circle center`): the **centre** is entered first, by the
    same mechanisms as a node-tool point (`Y`/`Z` block, `snap node`, `snap grid`). The block then
    turns into the single **`Radius`** field: type the radius and press `Enter`, or click on the
    view with the crosshair - the radius point is aimed with **every snapping lock** (`snap node`,
    `snap middle`, `snap beam` along a line or a circle, `snap ortho` about the centre, `snap
    grid`) - and the circle is centred on the centre and **crosses the second selected point**.
  - **`Diameter`** (`section tool circle diameter`): two points, as for any other point; they are
    the two ends of a diameter, and `snap ortho` confines the second end to an axis through the
    first.
  - **`3 points`** (`section tool circle 3points`): three points, as for any other point; the
    circle passes through all three, and `snap ortho` runs its axis through the point just placed,
    so the second point is measured from the first and the third from the second (three points on
    one axis make no circle, and the click is refused).
  While a circle is being drawn a **ghost circle** follows the crosshair live (the centre and its
  distance, the first diameter end and its mirror, or the circle through two points and the
  crosshair - none while the three points are on one line), and the points already picked are
  marked at the ghost transparency. The **last validated step** completes the circle as one
  `section circle …` line (`center`, `diameter`, `3points` in millimetres); a zero radius, two
  identical diameter ends and three points on one line are refused by the command, so the click
  and the typed line fail the same way. The validated circle becomes a **point** at its centre and
  a **circle** around it: the centre snaps under `snap node` with the same ring highlight as every
  other point, is picked and moved like one (moving it carries the circle), and the **circle
  itself is picked on its circumference** (`section select circle <id>`, hover and selection
  rings on the curve, box and lasso by the circumference) so **every modifier acts on it** - move
  and rotate carry the centre with the radius kept, scale takes the factor on the radius,
  symmetry and copy add a copy, offset adds a concentric copy at `radius ± d` and delete removes
  the circle (its centre point stays). The circle is a
  closed loop of its own - the fill highlight and the `Section Properties` numbers both take it
  in, and a circle inside a closed loop is a hole. `Esc` queues `section tool
  circle off` and drops the circle in hand.
- **The arc tool** (`section tool arc <method>`) draws an arc edge in one of three ways, picked
  from the context menu of the arc icon in the `Geometry` frame (an open quarter circle with its
  two ends marked):
  - **`3 points`** (`section tool arc 3points`, the default): the **start**, a point the arc runs
    **through** and the **end**, each entered by the same mechanisms as any other point (`Y`/`Z`
    block, `snap node`, `snap middle`, `snap beam`, `snap grid`); `snap ortho` runs its axis
    through the point just placed - the start for the middle point, the middle point for the end.
    The middle point is construction input only: the edge has its two ends as points of the
    draft, never the middle one.
  - **`Start, center, end`** (`section tool arc start-center-end`): the **start**, the **centre**
    of the circle and an **end** pick. The radius is the distance from the start to the centre;
    the end pick is **projected onto the circle along its ray** from the centre, and the arc
    sweeps **counter-clockwise** from the start ray to that end ray - the ghost shows the sweep
    while the pointer moves. The centre pick reads the snapping locks with the ortho axis running
    through the start, and the last step with the ortho axis running through the centre.
  - **`Start, center, angle`** (`section tool arc start-center-angle`): the **start**, the
    **centre** and the swept angle. The block turns into the single **`Angle`** field, in
    **degrees**: live as the counter-clockwise sweep from the start ray to the crosshair ray
    about the centre, or typed - positive turns counter-clockwise, negative clockwise. `Enter`,
    a click or a typed number validates it; zero and a whole turn or more either way make no arc.
  While an arc is being drawn a **ghost arc** follows the crosshair (the arc through the two
  points picked so far and the crosshair, the arc to the crosshair's ray about the centre, or the
  arc the `Angle` field gives), with the points already picked marked at the ghost transparency.
  The last validated step completes the arc as one `section arc …` line (`3points`,
  `start center end`, `start center angle` - millimetres and degrees); the two ends become points
  of the draft (the circle's centre does not: it is the arc's centre handle, picked once the edge
  exists), a click and a typed line fail the same way, and the new edge resolves the draft's
  intersections like every outline edit. `Esc` queues `section tool arc off` and drops the arc
  in hand.
- **The fillet tool** (`section tool fillet <fillet|chamfer>`, the `Fillet` icon's menu) rounds a
  corner of the outline off - with an **arc** tangent to both lines (`Fillet`) or with a **straight
  cut** between two points equidistant from it (`Chamfer`). The crosshair turns on and the block
  beside it asks `Select 1st line`: click one line of the corner under the crosshair. The block
  then asks `Select 2nd line`; a second line that shares no point with the first raises a warning
  on the status bar (`The two lines have no common point`) and the gesture waits for another pick,
  while one that meets the first - a line of the draft always ends at a **point**, and a corner is
  the point two lines share - turns the block into one **`Radius`** (fillet) or **`Distance`**
  (chamfer) field, reading the **distance from the corner to the crosshair** live. As the pointer
  moves, the corner the gesture would make is drawn as a **ghost**: the two adjacent lines cut back
  to their tangent points and the arc (or the straight cut) joining them. `Enter`, a click, or
  `,`/`Tab` after a typed size validates it: the two lines end at the tangent points, the new arc
  or straight edge joins them, the **old corner point is deleted** (when no other line or circle
  uses it) and the corner leaves as one `section fillet <line1> <line2> <radius>` or `section
  chamfer <line1> <line2> <distance>` line; the gesture then starts over for the next corner. A
  corner the geometry cannot make - a radius or distance too large for the two lines, a collinear
  pair, an edge that is already an arc - raises its warning on the status bar and leaves the corner
  in hand (`Esc` puts the tool down, `section tool fillet off`). Arming the tool while **two lines
  that share a point** are selected takes them as the corner and opens directly at the size step.
  A fillet edge is a true arc of the draft - it snaps, is picked and moves on its curve, and the
  contour, fill and `Section Properties` read it exactly; moving **one** end of an arc edge
  **refits** it through its old midpoint - the circle through the moved end, the end that stayed
  and the point half way along the arc - so the edge stays an arc and the moved end lands exactly
  where it was aimed (a circle cut into arcs refits each piece about its own midpoint, and only
  three points in line straighten an edge into its chord), while moving both ends carries the arc
  along. The
  shortened lines and the new arc resolve the draft's intersections afterwards, like every outline
  edit: a fillet arc splits like a straight line - a point on it cuts it, a crossing splits it
  into two arcs on its circle, and a circle it crosses cuts it at the circumference. The context
  menu's **`Radius`** re-cuts a fillet between two straight lines at its corner with a new radius
  (`section radius line <id> <radius>`); any other arc edge - a **circle segment**, e.g. the half
  of a cut circle - takes its new radius about its own centre (see *Changing a radius* below).
- **A method menu owns the pointer while it is up**: the menus of the circle, the arc and the
  fillet icons close on a pick, on `Esc`, or on a click outside them, and a **click back on the
  canvas** while one is up is read as the click on its **first** method (`Center + Radius`,
  `3 points`, `Fillet`): it queues that method - the tool starts straight from the view - closes
  the menu and places nothing on the canvas (the next click places the first point); a click on
  another control only closes the menu.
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
  - An edge is covered on the **curve the user sees**: a straight line is its one segment, an arc
    edge (a fillet, a **circle segment** of a cut circle) is tested on its arc - a box or a lasso
    drawn over the bulge of a circle segment selects that edge, and never a chord it does not
    draw.
  - **`Delete`** removes the picked objects (`delete`, the `delete-selection` shortcut - the
    command acts on the view in front): a picked point takes the lines through it and the circles
    centred on it, the survivors are renumbered, the fill follows the edit and the pick is
    cleared. Nothing picked prints `nothing is selected in the section draft - click a point or a
    line first` and changes nothing.
  - **Moving a picked point or line** works like the 3D view's move: a **click** on a picked
    object (a press and its release, or the press of a drag) grabs it - the press itself starts
    the move - and the pointer then carries it **with the button up** (or still held, if the move
    was started by a drag). A **second click** lands it: one `section move by <dy> <dz>` is queued
    (its press, not a release, ends the move; `Enter` and the last `,` land it too), and `Esc`
    cancels the whole gesture. The context menu's **`Move`** starts the same move from an origin
    the user picks first: the crosshair shows `Select Origin` with the live `Y`/`Z` fields of the
    point it stands on, every enabled snap captures a point, a typed field owns its coordinate
    (`Y` first, `,`/`Tab` locking and handing over, `,` on `Z` taking the origin like `Enter`),
    and once it is taken the block reads the move's own fields exactly as the click grab does.
    During any move, `!` switches the block to **polar** (`Dist` + `θ` relative to the move
    origin), `@` to the **relative** vector (`ΔY` + `ΔZ` from the origin) and `#` to the
    **absolute** coordinates of the origin point (`Y` + `Z`), for the rest of the gesture and
    whatever snapping mode aims the pointer; the pointer still aims the move and the ghost follows
    the fields, and a new move starts automatic. What travels is the picked points **and both
    ends of every picked line**, so a line picked on its own moves as if its two points had been
    picked. An **arc edge** whose **one** end moved is refitted through its old midpoint (the circle
    through the moved end, the end that stayed and the point half way along the arc) and stays an
    arc - the moved end still lands exactly where the block aims it; both ends carried by the move
    translate the arc. The block automatically reads `Dist` and `θ` on the free plane, `ΔY` and `ΔZ` when a `snap node` /
    `snap middle` capture gives the target, and one `Dist` along the `snap ortho` axis. The free
    plane is the only plane the editor has, so a move never asks for a height, and `snap grid`
    rounds the pointer onto the 10 mm lattice. **Under `snap ortho` the move is confined to that
    axis**: the grabbed point travels along the Y or Z axis through where it started, the axis the
    pointer runs along on screen; an object snap under the pointer (`snap node`, `snap middle`,
    `snap beam`) still **wins over the lock** - its ring is drawn on the point and the move lands
    on it, exactly as on every other crosshair; with nothing under the pointer `!`/`@`/`#` keep
    the one distance field (they still set the session's mode, for the moves to come), and
    `snap grid` rounds the distance along the axis. The crosshair stands where the grabbed point
    would land, and the move reads the object snaps its origin pick does - a node, a middle, a
    point along an edge - **at the positions the draft still holds**: the geometry the move
    carries is a snap target like any other, so the ghost lands on the old object and the move is
    what draws it at the offset (a capture on the grabbed point itself is dropped, or the move
    would stay where it started). A **pointer away from the canvas pauses the move**: the
    crosshair keeps its point and keys or clicks that go to another pane take nothing - `Esc`
    still cancels it. The moved geometry is previewed as a ghost at the
    `Nodes ▸ Ghost` transparency, the status bar reads `Moving` while the move is in hand, and the
    original geometry stays drawn under the ghost.
  - **The handles of an arc edge** are drawn on every arc edge - a fillet or a segment of a cut
    circle - as a filled **diamond** at the middle of the arc and a thin **cross** at the centre
    of the circle it runs on (once per circle, however many arcs are cut from it). They are
    **derived**, not points of the draft: nothing of them is stored, and a point of the draft
    wins the pointer over one, and a handle over the arc edge it lies on. In the selection mode a
    **press** on a handle grabs it at once (its hover ring is all the feedback it needs) and the
    move block carries it: the next click (or `Enter`) lands it, `Esc` cancels it.
    - The **middle** handle makes the edge the **arc through its two ends and the handle's
      point** - the circle of those three points (the three-point arc) - and the moved point
      lands exactly where the block aimed it; the ends stay where they are. After the move the
      handle is redrawn at the new arc's true middle. Dragged onto the line of its two ends the
      edge straightens into its chord.
    - The **centre** handle translates the **whole circle**: every arc edge on it keeps its
      radius and turn, every point on its circumference moves with it - the cut points and the
      ends of the lines that meet them, so a cut circle moves as one circle and a fillet with its
      two tangent points - and an arc on another circle that shared a moved point is refitted
      through its old midpoint.
    - With `snap node` a handle is captured **like a point of the draft**: the creation tools lock
      onto either handle with the same capture ring, and during any move a handle is a capture
      target (never one the gesture carries itself). A point placed on an arc's middle handle is a
      point on the arc and splits it there.
    - The move ends as `section arc line <id> middle <y> <z>` or `section arc line <id> center
      <y> <z>` (the absolute coordinates in millimetres, the very numbers the block's `#` mode
      shows as `Y`/`Z`), so the pointer and the console mean the same thing, and the edit is one
      undo entry.
  - The **context menu** follows the pick: with something picked it offers `Move` (the origin pick
    above) and `Delete` (`delete`); with nothing picked it offers `Close contour`. Below a
    separator, on every shape of the menu, it offers **`Save section`** (`section save`) and
    **`Save to library`** (`section user save`), both inert while the draft cannot be saved (an
    open chain, a loose point, a junction); below another separator comes **`Radius`** over a
    **circle**, a circle's **centre** or an **arc edge** - a fillet or a circle segment - which
    arms the radius edit of that curve and is absent everywhere else, then **`Center on CoG`**
    (`section center cog`) and **`Zoom All`** (`section zoom all`), which end every shape of the
    menu - with a pick or without one, in the selection mode and with whichever tool is in hand -
    since they act on the whole section rather than the pick: `Center on CoG` is disabled while no
    closed contour encloses an area, `Zoom All` centres the view on the bounding box of everything
    the draft draws - points, straight and arc edges, circles and construction objects - and zooms
    it to fit the pane with a margin on every side, the plane keeping the roll it has; it is
    disabled while the draft holds nothing.
  - **Changing a radius** is that **`Radius`** item (`section radius circle <id>` / `section
    radius line <id>`): the crosshair then shows a **`Radius`** field, live as the distance from
    the circle's centre (a fillet's corner, the centre of the circle a circle segment runs on) to
    the pointer, with a **ghost** of the curve at that radius. A typed number owns the field -
    `Enter`, or `,`/`Tab` after a typed number, sets it - and a click sets the radius at the
    crosshair; the edit ends as one `section radius circle <id> <radius>` or `section radius
    line <id> <radius>` line and one undo entry. `Esc` puts it down through `section radius off`,
    the status bar reads `Editing Radius`, and any outline edit drops it. A **circle** keeps its
    centre and takes the new radius (bigger or smaller); a **fillet arc** between two straight
    lines is **re-cut at its corner** - both of its ends move along their lines to the new
    **tangent points**, so the fillet stays tangent to both lines and a radius too large for them
    is refused with its reason on the console; **any other arc edge**, a **circle segment**,
    takes its circle with it - the **circle** it runs on changes its radius, so **every** arc
    edge on it (the other pieces of a cut circle) takes the new radius and every point on it
    moves along its ray from the centre by the same factor: every arc keeps its **start and end
    angles**, the lines that ended there follow, and no arc is left with an end off its circle
    (cut a circle into segments by crossing it, select the segment to keep and `Delete` the
    rest, then set the radius of the remaining arc).
- **Points are first-class**: the draft is the list of its **points**, the **lines** that run
  between them and the **circles** centred on them, so a point no line uses is still a point of the
  draft - it is drawn, and the next line can start or end on it, or a circle can be centred on it.
  A point that **fewer than two lines** meet is not part of the outline yet, so it wears a thin
  **ring**: the mark of an open point (the end of a chain, or a point drawn on its own). A circle's
  centre is the exception - it is a point of the draft, never a vertex of the contour - so a centre
  no line uses is drawn without a ring. The ring is a read-out, never a record - the line that
  joins the point drops it on the next frame, so what is ringed is exactly what the geometry still
  lacks.
- **Intersections are resolved**: after every edit of the outline - a line or close, a point, a
  circle, a move, a fillet or chamfer, a radius - three rules run to a fixpoint, the twin of the 3D geometry
  cleaner's node-on-member and crossing-members rules. They work on **every edge** - a straight
  line or the arc of a fillet - and on the **circles**:
  1. **A point that lies on an edge splits it.** A point placed on a line or an arc (the point
     tool, a typed `section point`, the end of a line that lands on another edge) cuts the edge in
     two at the point; an edge drawn over a point the draft already holds is cut at that point. An
     arc cut in two stays two arcs on its own circle. A circle's centre that is no edge's vertex
     cuts nothing; a point on a circle's circumference is no vertex of the circle either - a
     circle is cut into arcs only when **two** points or more lie on it (rule 3).
  2. **Two edges that cross get a point where they meet.** A line and a line, a line and an arc,
     two arcs: both are split at a new point at the crossing. Two curves that cross twice (a line
     through an arc's circle, two arcs) are cut at both crossings; a tangent touch, two arcs on
     one circle and parallel or collinear lines share no crossing.
  3. **Circles.** An edge that crosses a circle's circumference is cut at a new point there, and
     a circle that holds **two points or more** on its circumference - the crossings of the edges
     through it, or points of the draft lying on it - is **cut into arc edges** between them, in
     the order they run round it, on its own centre and radius: a line crossing a circle twice
     leaves two arcs a click, a box or a lasso picks, editable and deletable like any other edge.
     Its centre point goes when nothing else uses it, and a point that already lay on the circle
     becomes a vertex of the new arcs. A circle nothing meets twice stays a circle; two circles
     that cross cut each other into arcs the same way.
  The rules repeat until none changes anything, the console names every split (`line split at
  (25, 0)`, `lines cross at (50, 0): point added, both lines split`, `circle crossed at (30, 50):
  point added, line split`, `circle cut into 2 arcs`, `circles cross at (…) and (…): points
  added, both circles cut into arcs`), and the split is part of the edit's one undo entry. A
  crossing is a junction of four
  edges; a loop of two arcs (or an arc and a chord) is a closed contour, a loop of two straight
  lines is not.
- **The locks** are the 3D snapping modes, with the same meaning:
  - `snap ortho` confines the point in hand to one axis through the point the step measures from -
    the line's first point (the chain's last), the point a circle or an arc picker placed before,
    the centre a radius or an end step reads, a symmetry's first axis point, the corner a fillet's
    size reads and the centre a radius edit measures from - the axis the pointer runs along on
    screen (`+Y`, `-Y`, `+Z`, `-Z`). A point block turns into **one distance field** labelled with
    that direction; the modifier gestures' `Angle`, `Factor` and `Dist` fields, the fillet's size
    and the radius edit read their crosshair through the same object snaps a creation tool's block
    does - the crosshair turns onto the node, the middle or the point along the edge, with its
    capture ring - and with nothing under the pointer `snap ortho` keeps it on the axis through
    the point the gesture holds; on a move the object snap wins over that axis like everywhere
    else. A step that holds no point reads no axis: the point tool, the rectangle's second corner
    (an opposite corner an axis through the first would collapse), the mesh tools, the offset's
    distance and an origin pick. An object snap under the pointer wins over it (see the precedence
    below).
  - `snap middle` captures the middle of a line already drawn, and `snap beam` captures a point
    **along** a line - or **along the circumference of a circle**; the block then reads **`From
    start`**, the distance from the line's start - and, for a circle, the arc length from its `+Y`
    point, counter-clockwise - and a typed distance places the point on the curve (outside it is
    refused). A circle's **centre** is captured by `snap node`, like any other point of the draft.
  - `snap node` captures the nearest **point of the draft** (so two lines meet exactly) and
    `snap grid` rounds the coordinates the pointer is free to move onto the 10 mm lattice.
  A captured point wears a small ring in the crosshair colour. A **locked field** owns its
  coordinate, so nothing is captured while one is in hand - but the **ortho lock does not**: a point,
  a middle or an edge under the pointer takes the crosshair even with `snap ortho` on, and the block
  shows that object's coordinates instead of the one distance (the axis is back as soon as the
  pointer leaves the object).
- **The right-click menu with nothing picked** offers `Close contour`, queueing its `section
  close` line, so a menu click and a typed line are the same action.
  `Close contour` adds the line that joins the two **open ends** of the chain the last line belongs
  to - the points that meet one line. It follows the chain itself rather than the drawing order:
  from each end of the last line it goes on along the one other line meeting each point while every
  point on the way meets two lines, so a line deleted from a closed contour is put back between the
  two points it left open (whichever line of the chain it was), and a rectangle drawn as a chain
  closes back onto its first corner. A contour that is closed already, a single line or a junction
  changes nothing, and the console says so. Closing also ends the chain, so the next click starts
  a new one. `Esc` closes the menu instead of putting the tool down.
- **Saving stores the loops the way a section reads them** (`section save`, `section user save`):
  the inside is decided by **containment**, not by the drawing order. A loop that sits inside an
  **odd** number of other loops is a **hole**, an even number is a solid outline - so a hole is
  found whichever way it was drawn (clockwise or counter-clockwise), and a piece of material
  inside a hole (an island) is a second solid part. The section's contours are stored **outlines
  counter-clockwise and holes clockwise**, whichever direction they were drawn in - the direction
  of the drawing never makes a section unwritable. An open chain, a point no line uses, a junction
  (a crossing of two edges or of two circles is one - the crossing point meets four edges) or a
  loop that crosses or touches another is refused with the reason.
- The material of a closed contour is **highlighted** on the canvas - filled under the outline
  with the user's fill colour and transparency the moment a loop closes, holes cut out, and
  following every edit. That fill mesh (holes bridged into their outline and ear-clipped, arcs
  sampled at a 0.05 mm chord tolerance) is the highlight's triangulation; the mesh the stress
  computation runs on is the **tessellation** of the `Tessellation` frame (see *Tessellation*
  below), built as soon as a contour closes and saved with the section by `section save`.
- **Every object is one command**: the line tool queues `section line <y1> <z1> <y2> <z2>`
  (millimetres), the point tool `section point <y> <z>`, the rectangle tool `section rectangle
  <y1> <z1> <y2> <z2>` when its second corner validates, the circle tool `section circle center
  …` / `diameter …` / `3points …` when its last step validates, the arc tool `section arc 3points
  …` / `start center end …` / `start center angle …` the same way and the fillet tool `section
  fillet <line1> <line2> <radius>` / `section chamfer <line1> <line2> <distance>` when its size
  validates, the radius edit `section radius circle|line <id> <radius>` when its `Radius` field
  validates, the lines a user can type, and the ends of a line resolve to points of the draft; a
  selection, a box, a lasso and a move are `section select …` and `section move by …`, so the
  pointer and the console are one action throughout. The draft is not a model record until
  `section save` stores it as a section of the model (outline and tessellation together,
  `shape = "custom"`, one undo entry), but **every edit of the draft is on the undo history**:
  `undo`/`redo` step back and forth through the lines, points, circles, corners, moves, radii,
  deletions, `Center on CoG` and the tessellation's size and density edits of the draft
  itself - the splits an edit resolved go with the edit as one entry.
  What is view state - the selection, the tool in hand, `section axes` and `section mesh show` - is
  not on the history. Opening another draft (`section custom`, `section edit`) forgets the edits
  of the one it discarded. `section edit <id>` opens a saved section back in the editor with its
  mesh: every section the project holds is listed in the properties panel's `Sections` sheet, and
  a **right click** on a row offers `Edit Section` while a **double click** on the row does the
  same - both queue `section edit <id>` and bring the section editor tab to the front (or switch
  to it when it is already open).
- **Construction objects** guide the tessellation without being part of the contour. The
  construction toggle that closes the `Geometry` frame's tool row (`section construction
  [on|off|toggle|cancel]`) marks the **picked lines** (straight or arc edges) and **circles** as
  construction objects, or turns them back; the pick is the one `section select` names - points
  are ignored. `toggle` (the icon's line) flips the pick as a
  group: an all-construction pick returns to contour objects, any other becomes construction. With
  no line or circle picked the action parks in its *select items* step, like the modifiers: an
  empty draft is refused, and otherwise the canvas asks `Select items` - the construction icon lit
  and the status bar reading `Construction` - until `Enter` confirms the pick (a pick of points
  alone confirms nothing), the lines and circles picked then becoming construction (or contour)
  objects; `Esc` queues `section construction cancel` to put the step down. A
  construction object is drawn apart from the outline - lighter, in the user's construction colour,
  thickness and line type (`sections construction width|color|style`, default 1 pt in the muted
  grey `#9AA0A6`, dashed) - and a picked or hovered one is highlighted in the hover or selection
  colour and width over that same line type (dashed stays dashed, dotted stays dotted), so the
  highlight never turns it into a contour line - and the contour never reads it: it closes no loop,
  splits no edge, is
  split by nothing (a line drawn across the outline cuts it as it always did, but toggling it to
  construction leaves the contour whole again), leaves no point loose and adds nothing to the fill
  or `Section Properties`; the draft's points, snapping, picking, moves, copies and deletions
  still see it like any other geometry. Turning a contour edge into construction opens the contour
  at its ends. A construction object is one draft undo entry, and the tessellation is rebuilt with
  the new constraint set.
- **The pane of the tool sidedock's `Sections` tab** carries the editor's three frames beside its
  `New Custom` button: `Geometry`, whose icon-only buttons (their names on hover) put one tool in
  hand - the **select** cursor first (`section tool select`, lit while no creation tool is in
  hand), then create point, line, rectangle, circle, arc, fillet -
  `Tessellation`, the mesh controls below, and `Section Properties`, the read-out below. Every
  creation-tool button queues the `toggle` form of its line -
  `section tool <point|line|rectangle|circle|arc|fillet> toggle` - so a click and a
  typed line are one action; the icon of the tool in the editor's hand reads as lit, and a second
  click puts it down, which is how the canvas reaches its selection mode. The **rectangle** icon
  (a rectangle with its two opposite corners marked) toggles like the point and the line; the
  **circle** icon opens the menu
  of its three construction methods instead (`Center + Radius`, `Diameter`, `3 points`), each
  queueing its `section tool circle <method>` line; the **arc** icon (an open quarter circle with
  its two ends marked) the menu of its three methods (`3 points`, `Start, center, end`,
  `Start, center, angle`), queueing `section tool arc 3points`, `section tool arc start-center-end`
  and `section tool arc start-center-angle`; and the **fillet** icon (an `L` corner with a rounded
  turn) the menu of the two corners it makes (`Fillet`, `Chamfer`), queueing `section tool fillet
  fillet` and `section tool fillet chamfer`. The **construction** icon (a dotted segment) closes the
  row: it is an **action on the pick**, not a tool in hand - a click queues `section construction
  toggle`, which turns the picked lines and circles into construction objects (see *Construction
  objects* below) or back, and the icon reads lit while every picked line and circle is one - or
  while the toggle waits for the items (`Select items`, confirmed with `Enter`). Under
  that row sits a second one of eight icon-only **modifier** buttons: `Move` (`section move`),
  `Rotate` (`section rotate`), `Delete` (`section erase`), **`Center on CoG`** (`section center cog` -
  the whole draft slides so the centroid of its closed contour lands on the origin, without turning
  anything), `Symmetry` (`section symmetry`), `Scale` (`section scale`), `Copy` (`section copy`) and
  `Offset` (`section offset`). The `Geometry` frame holds those two rows of tools and nothing else:
  the appearance settings of the editor live in the `Section view` tab of `UI Settings`. The frames
  are **disabled while the 3D view is the one in front**, because their tools act on the section view.
- **`Section Properties` reads the closed contour of the draft**: the numbers appear as soon as a
  loop closes and follow every edit, with `Perimeter`, `Area`, the centroid (`CoG y`, `CoG z` in
  mm), the centroidal second-moment matrix (`Iy`, `Iyz`, `Iz`), the **principal** moments (`Iu`,
  `Iv`, with `Iu >= Iv`), the radii of gyration (`rGu`, `rGv`), the angle `α` (deg) of the `u` axis
  from `+Y` towards `+Z` and the elastic section moduli (`Wel.u`, `Wel.v`). The numbers are
  **tabulated in two columns**: each pair (`Perimeter`/`Area`, `CoG y`/`CoG z`, `Iy`/`Iz`,
  `Iyz`/`α`, `Iu`/`Iv`, `rGu`/`rGv`, `Wel.u`/`Wel.v`) is one line, labels flush left on each
  column's edge and numbers flush right on each column's edge, so both columns line up whatever
  the numbers are; a pane too narrow for two columns stacks the pairs into one column, and one
  narrower than a cell puts the number under its label. Every number is a
  **read-only** label, rounded to two decimals with a `,` thousand separator; the unit family -
  `mm`/`mm2`/`mm3`/`mm4` or `cm`/`cm2`/`cm3`/`cm4` - follows the size of the section (a 50 mm
  extent switches to centimetres), while the centroid stays in millimetres. A chain that is still
  **open** is left out of the numbers - a closed loop with a dangling line is still measured - and
  raises a warning line in the frame, so the numbers never silently include a contour that is not
  closed yet. The frame's **axes icon** queues `section axes toggle`: the canvas draws a local
  gizmo at the centroid along the principal axes (`u` in the gizmo's red, `v` in its green, a
  fixed screen size), each axis lettered `u`/`v` just past its arrow tip in its own colour, and
  any edit of the draft puts it away, because the axes it draws no longer describe the section.
  **`Center on CoG`** - the icon on the second row of `Geometry`, and an item of the context
  menu - queues `section center cog`: the whole draft is translated rigidly (no rotation, and the
  tessellation's density edits travel with it) so the centroid read here as `CoG y`/`CoG z` sits
  on the origin and then reads `0.00 mm`.
- **How the draft is drawn is a user setting** - `sections point size|color`, `sections line
  width|color`, `sections construction width|color|style`, `sections ring diameter|color`,
  `sections fill color` (alpha included - the transparency of the highlight),
  `sections mesh color` and `sections handle size|color`, edited by the `Section view` tab of
  `UI Settings` (`ui settings`) and stored in `[section-editor]` of `current.toml`: the point marker 2 mm in red,
  the line the near-white 1.6 pt the editor has always drawn with, a construction object 1 pt in
  the muted light grey `#9AA0A6` drawn **dashed** (solid, dashed or dotted), the ring of an open
  point 8 pt beyond the marker in red, the highlight of a closed contour the bright green
  `#4BF05066` (RGB 76 240 80 at a `0.40` alpha), the tessellation the same bright green
  `#4CF050` and the arc handles 2.5 mm across in the amber `#F0B040`.
  A point marker is a **world** size (millimetres, scaled by the zoom); a line and a
  ring are screen sizes (points), so the ring keeps its weight at any zoom.

## Tessellation

The **tessellation** is the quality mesh of the section the finite element computation runs on:
the filled area of the closed contour - the outline minus its holes, an island inside a hole
meshed again - discretised into well-shaped triangles and drawn under the outline on the canvas.
It is built by the editor itself the moment a contour closes - the tessellation is **derived from
the draft**, so no button or command has to ask for it - and rebuilt by every later edit of the
contour; the eye icon of the `Tessellation` frame (`section mesh show`) paints or hides it.

- **Only the filled area is meshed.** Each solid part is meshed on its own: its outline and its
  holes become constraint edges of a **constrained Delaunay triangulation** (the open-source
  `spade` crate: exact predicates, constraint edges, Ruppert-style refinement with the faces
  outside the outline and inside the holes excluded). Faces outside the material are dropped, and
  the result is checked to cover exactly the section's area before it is kept.
- **Construction objects are constraints.** Every construction line (straight or arc edge) and
  every construction circle is sampled at the local target edge length and added to the
  triangulation as constraint edges after the refinement - a crossing with the boundary ring or
  with another construction curve splits that constraint edge there - so **no triangle crosses a
  construction object** and the material on both sides of it is still meshed. A construction
  curve outside the material constrains only faces that are dropped anyway.
- **The mesh is unstructured.** The interior is seeded sparsely - a cell of about `1.5×` the local
  target length, its point jittered slightly off the cell centre by a deterministic hash - and the
  triangles are then filled by **area-driven Delaunay refinement**: a face larger than the target
  area of its own size field takes a new point at its circumcentre (or its centroid near the
  boundary), and the angle refinement runs after every pass. The result is a graded, gently
  irregular Delaunay-refinement pattern (like RDM7's automatic mesh), not a lattice of regular
  triangles; the same settings always build the same mesh.
- **The mesh is painted in the user's mesh colour** (`sections mesh color`, the `Mesh` row of
  `Style`, default the bright green `#4CF050`): its triangle edges, plus a small square marker on
  each node the user added or refined - every other vertex is plain edge crossing, so the mesh
  stays quiet under the outline.
- **No thin triangles.** The triangulation is refined until the smallest interior angle is about
  25° wherever the boundary allows it - an acute corner of the contour itself cannot be widened
  without changing the geometry, so it stays as drawn. The `Tessellation` frame prints the numbers
  the mesh holds: `Nodes`, `Triangles` and `Min angle`.
- **Density is a single number**: the `Size:` field of the `Tessellation` frame, or
  `section mesh size <mm>`, is the **global target edge length** in millimetres (at least `0.1`,
  five millimetres for a fresh draft). The boundary is sampled at that spacing and the refinement
  fills each face to the target area of that length, so a finer length gives more elements.
  Changing it while a mesh is shown rebuilds the mesh.
- **Local density is a size field.** `section mesh refine node <y> <z> [size <mm>]` - a click of
  the `refine` mesh tool, `section tool mesh refine`, or a console line - increases the density at
  the **mesh node nearest** the click: a density site is anchored there
  with the target edge length asked for - or half of the local length when none is given - and the
  node is kept in the mesh, so the triangles around it get smaller.
  `section mesh add node <y> <z> [size <mm>]` (`section tool mesh node`) places a **new node**
  inside the material: a forced vertex with its own density site, so placing several nodes
  densifies a region. The site's target length grows linearly back to the global one over **six
  global target lengths** around it - the affected zone is a disk about six elements of the normal
  mesh wide (30 mm at the default 5 mm target), whatever the density factor asked for.
  `section mesh remove node <y> <z>` drops the edit nearest a point. A point
  outside the material is refused, and so is a density that would need more than 20 000 nodes.
- **Local density along an object** is the local-density tool of the `Tessellation` frame (the
  second icon, `section mesh density toggle`): it asks for the **objects** to densify - the points,
  lines (straight or arc edges) and circles of the draft, picked as usual and confirmed with
  `Enter` - and then for the **increase factor** in a `Factor` field beside the crosshair (the
  default `2`, twice as dense, until something is typed), then for the **distance** the density
  reaches in a `Distance` field - in **multiples of the mesh `Size`**, the default `6` until
  something is typed (`Enter`, `,`/`Tab` or a click takes the factor and opens the distance, and
  applies there; `Esc` puts the gesture down; the console line is
  `section mesh density <factor> <distance>`). The target edge length **on** a picked object
  becomes `size / factor` - a
  **density curve** is stored along each picked line, arc edge or circle (a circle as its two
  half-turn arcs) and a **density site** at each picked point - and it grows linearly back to the
  global `size` over that distance (six global target lengths by default, 30 mm at the default 5 mm
  target), so
  the mesh is that many times finer against the object and grades back to normal density over that
  zone. The outline is sampled **at the local length, along the line**: a picked **line** (or
  circle) is fine along its **whole length**, with a band of `size / factor` mesh reaching about
  the zone into the material beside it; a picked **point** - a corner, say - is fine only in the
  **vicinity** of that point, and the lines that meet there are sampled finer and finer as they
  run into the zone and back at the global `size` beyond it, the part of their length outside the
  zone being the plain mesh (nothing outside the material is meshed: the zone is a disk clipped to
  the section). The density edit is one
  undo entry of the draft, `section mesh remove node` near the object drops it, and it travels
  with the section under `Center on CoG`.
- **The density stays on the object it was placed on.** Each density edit is attached to the
  point, line or circle it was made on: moving, dragging, rotating, scaling or mirroring the
  object, re-radiusing an arc edge or a circle, filleting a corner next to it, or cutting the line
  at a crossing / the circle into arcs carries the edit along, so the higher density keeps
  affecting the same stretch of contour. A cut line keeps its edit on **both** halves, a cut circle
  on **every** arc it became, and an attached edit is never dropped because the material moved
  away from it - it goes only with its object (`delete`, a fillet that consumes a corner point, a
  `remove node` near it). A copy made with `section copy` or `section offset` starts without
  density. `section save` stores the density as geometry alone, so a draft reopened with
  `section edit` keeps its mesh and its density edits where they are but no longer follows the
  objects.
- **The mesh follows the outline.** It appears the moment a contour closes, goes when the contour
  opens again, and every edit that changes the closed contour rebuilds it, dropping the density
  edits that are not attached to an object and left the material. The size and the local density
  edits - `section mesh size` and the `refine|add|remove node` lines - are undo entries of the
  draft, like its outline edits: `undo` rebuilds the mesh of the state it returns to. The
  tessellation is derived from the draft, so `section mesh generate` (rebuild, show, print the
  summary) records nothing.
- **Saving and loading.** `section save [<name>] [group <id>]` stores the draft as a **section**
  of the model with its outline, its tessellation and its construction curves together
  (`shape = "custom"`, one undo entry); `group <id>` makes that group's members be made of it in
  the same change, so the profile is used by any beam of the group at once. A draft opened from a
  section (`section edit <id>`) is **updated in place** by `section save`: it keeps its id, so
  every group already made of it follows the edit. The project document writes the tessellation
  as `[sections.mesh]` and the construction curves as `construction` in the section record (see
  [`project-file.md`](project-file.md)), so a `file open` restores them, and `section edit <id>`
  opens a saved section - outline, mesh and construction objects together - back in the editor,
  the two half-turn arcs of a construction circle folding back into the circle they were. A
  stored mesh is checked
  against the section's outline on load and refused if it does not cover it. The torsion constant
  `J` and the shear factors `ky`/`kz` of a custom section read `(pending)` until the torsion finite
  element computation on the mesh lands; the area and the second moments are measured from the
  outline exactly, as for every section.
- **Every section of the list is in the project file.** `file save` writes each section the model
  holds into `[[sections]]` - a parametric profile, a profile drawn and saved in the editor, or an
  entry added from the user library (`section user add`, the library dialog's `Add`): a library
  entry becomes the project's **own copy** under a fresh id, never a reference, so `file open`
  brings the whole `Sections` list back with each section editable (`Edit Section`), the library
  folder is not needed to open the project, and saving or editing the project never writes the
  library.
- **Closing the editor.** The section editor's tab carries a **cross** at its right edge while a
  draft is open (a middle click on the tab does the same): it queues `section discard`, which
  drops the draft and hides the editor pane. A draft holding work the project does not have -
  drawn geometry on a fresh `section custom`, or an edit since `section edit` or the last
  `section save` - is never thrown away on the spot: the **Unsaved section** dialog opens with
  three answers, `section unsaved save` (store the draft in the project and close), `section
  unsaved discard` (close without saving) and `section unsaved cancel` (leave the editor as it
  was - also what `Esc` and a click on the backdrop answer). An empty draft, or one undone back
  to the state the project holds, closes at once, and the console says which draft went
  (`the custom section "Bar" was discarded`). `file new` (`File ▸ New`) and `file open` (another
  project) close the editor the same way - a draft is not part of any project, and its `source`
  id names a section of the old model - so a new drawing starts with no editor open, and the
  console names the draft it dropped.

## User library

The profiles the user saved live in a folder beside the settings - `user_settings/sections/` on
every platform (see [`commands.md`](commands.md#persistence)) - **one `<slug>.toml` per section**,
so a profile is one file that can be copied, mailed or put under version control. It is user
data, never part of a project: saving into it changes no model, is not an undo entry, and is not
written in the project document.

- `section user` opens the **User library** dialog (the `User library` item of the `Sections`
  sheet's method menu queues it): one row per entry - the name, its profile (`custom`,
  `round d=20`, …) and `Add` / `Delete` - with `Save draft` (`section user save`) while a
  custom-section draft is open. Every button queues the command line the user could have typed.
- Saving is on the editor's own controls, the saves inert while the draft cannot be saved (an open
  chain, a loose point): the canvas' right-click menu offers **`Save section`** (`section save`)
  and **`Save to library`** (`section user save`), the section editor tab's right-click menu
  offers `Rename`, then below a separator `Save section` and `Save to library`, and the tool
  sidedock's `Sections` tab carries three icons beside `New Custom`, a gap between every control
  of the row - an **up arrow out of a tray** that loads from the library (`section user`, the
  dialog), a **floppy disk** (`section save`) and a **down arrow into a tray** (`section user
  save`), the two saves inert while the 3D view is the one in front.
- `section user save [<name>]` writes the open draft - outline, tessellation and construction
  curves, the very record `section save` stores - into the library. An entry of the same name is
  replaced (`user section "Bar" replaced: <file>`; a new one prints `saved`).
- `section user add <name> [group <id>]` restores an entry into the project: a section with a
  fresh id and a name unique in the model (`Bar` becomes `Bar 2` while the project holds one), its
  mesh checked against its outline exactly as a project document's is, and - with `group <id>` -
  the group made of it in the same undo entry.
- `section user export <id>` stores a section of the model (parametric or drawn) in the library
  under the name it carries; `section user delete <name>` removes an entry; `section user list`
  prints them (`user section: IPE 200 (custom)`).

A library file is the project document's `[[sections]]` record without its `id`, with
`version = 1` on top; a file from a newer rFEA is refused, a file that cannot be read is reported
and skipped. The file name is a lowercase slug of the name (`IPE 200` -> `ipe-200.toml`), the
name inside the file is authoritative, and two names with the same slug get the next free file
(`bar-2.toml`).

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
