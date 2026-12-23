# System Patterns

## Architecture: one folder per subsystem

Rule: each subsystem lives in its own folder under `src/` so it can be developed
and reasoned about in isolation.

**This block is the navigation index** (`.clinerules/30-memory-bank.md`): open the owning
file from here instead of scanning `src/`. Every file has exactly one entry, and adding,
renaming, moving or deleting a file updates this block in the same change.

```
src/main.rs                thin entrypoint: build App, compose AppShellPlugin, dev-linking guard
src/bin/gen_app_icons.rs   dev tool: res/icons/app/png/*.png -> rfea.ico / rfea.icns
src/app/mod.rs             AppShellPlugin: window (present mode + frame latency), WinitSettings +
                           keep_awake_while_the_pointer_is_down, ASSET_ROOT, plugin composition
src/app/settings.rs        user settings resources: GuiColors, ConsoleLayout, FontSettings,
                           NavigationStyle, GizmoSettings, MenuSettings, GridSettings (+ hex helpers),
                           PropertiesLayout / PropertiesTab = the properties panel: whether it is
                           shown, which of its five sheets (`nodes`, `beams`, `groups`, `sections`,
                           `materials`)
                           is the open tab, and
                           its width - one pane whose body is the node table, the beam table, the
                           group table or the section table,
                           NodeDisplay / BeamDisplay = how the markers and the members are drawn
                           (size, colour, hover/selection emphasis, the length of a selected
                           beam's local-gizmo axes, the size of the mid handle that marks a
                           captured member middle, and the colour - alpha included - each tool's ghost
                           is previewed with: `nodes ghost color`, `beams ghost color`),
                           SectionDisplay = how the section editor draws its draft: the point
                           marker (mm, a world size, red by default), the line (points of screen,
                           the near-white 1.6 pt the editor has always drawn with), the ring
                           around a point fewer than two lines meet (extra diameter in points,
                           8 by default, thin and red), the fill of a closed contour (a bright
                           green `#4CF050` = RGB 76 240 80 at `0.40` transparency), the mesh
                           colour (default the same bright green), the arc handles (mm, a
                           world size, amber `#F0B040` by default) and a **construction**
                           object (thickness in points, a muted light grey `#9AA0A6` and a line
                           type `ConstructionStyle { Solid, Dashed, Dotted }`, default 1 pt
                           dashed) -
                           `[section-editor]`,
                           `sections point|line|construction|ring|fill|mesh|handle …`,
                           CursorDisplay = the creation crosshair's span and colour, the size and colour
                           of its text and the two plates of the coordinate fields with the transparency
                           they share (persisted too),
                           UnitSettings = project display units, SnapSettings (grid snapping, node
                           snapping with its capture radius, middle snapping and beam snapping of the two
                           creation tools, tangent snapping of the section editor's line tool, and the
                           ortho lock of the beam tool), InputMode (the input mode of a move's vector
                           fields: `Auto` follows the aim geometry, `Polar`/`Relative`/`Absolute` are
                           the `!`/`@`/`#` layouts; session state like SnapSettings, the default of
                           every move in both views until the user changes it) and the two armed tools
                           NodeTool / BeamTool (the last three session-only, not persisted; both publish
                           the point the next click would use, the middle each captured (`middle`), the
                           member's point `snap beam` captured (`beam_snap`, a `BeamSnap` with the
                           member's id, its ends and the point) and BeamTool the node it snapped to
                           (`snap`) and the member the crosshair is drawing),
                           TilesFile / PaneKind / TileNode = the saved arrangement of the tiled workspace
                           (flat nodes, children as indices, shares and visibility)
src/app/persist.rs         persistent data (pointer) + user settings files: SettingsFile schema,
                           ConfigStore (folder layout, save/load/save-as, write policy), PersistPlugin,
                           restore_tiles (the workspace opens on startup where it was left) and
                           RecentProjects - the last seven `.rfea` files opened or saved, newest
                           first, stored as `recent` in `current.toml` (user state, never in the
                           project document); `sections_folder` = `user_settings/sections/`, the
                           user section library of `io::section_file`, `materials_file` =
                           `user_settings/materials.toml`, the user material library of
                           `io::material_file`
src/app/input.rs           UiPointerCapture: the panels' hit test the camera honours - `over_ui`
                           (the pointer sits on a panel; the tile workspace publishes it for the
                           whole tiled area outside the 3D pane) and `menu_open` (a menu of the
                           chrome is up, kept apart so a view can ignore the click that dismisses
                           it); TilesView: the rectangle the tile workspace gave the 3D pane
src/app/icon.rs            AppIconPlugin: runtime title-bar icon
src/command/mod.rs         CommandPlugin, CommandRequest, CommandLog, Effect, CommandTargets,
                           CommandPanels, dispatch_commands (the only writer), canonical-line
                           helpers (`beam_shown_command`/`beam_part_token`), COMMAND_REFERENCE;
                           `Effect::BeamShown { beam, part, shown }` -> `BeamVisibility` (view
                           state, `prune_view_state` prunes the selection and the eyes after every
                           model change and clears both on `file new|open`); `SectionMethod` = the five ways a section
                           can be described (the `Sections` sheet's menu), each a `section …`
                           line; `MeshMethod { Refine, Node }` (the mesh tool's two methods,
                           `section tool mesh …`) and the section-mesh effects
                           (`SectionMeshSize|Generate|Show|DensitySelect|Factor|Off|Density|RefineNode|AddNode|RemoveNode`,
                           `SectionMeshMethod`, `SaveSection { name, group }` -> `Model::AddSection`
                           or an in-place `Model::UpdateSection` when the draft came from `section
                           edit` (`SectionView::source`), + `UpdateGroup` for `group <id>`, with the
                           mesh; the **user section library** effects `SaveUserSection { name }` /
                           `AddUserSection { name, group }` / `DeleteUserSection { name }` /
                           `ExportUserSection(SectionId)` / `OpenUserSectionDialog` (files read and
                           written in the dispatcher, `report_section_saved` prints the line; never
                           an undo entry except the add, which is a model edit), `EditSection(id)`,
                           `SectionCenter` -> `center_on_centroid()`
                           + the offset line, `SectionArcHandle { line, handle, at }` -> the view's
                           `set_arc_handle` + the split lines; `section_arc_handle_command` =
                           `section arc line <id> middle|center <y> <z>` the canvas queues and
                           `sections_commands` now prints fourteen lines); `SectionConstruction
                           { lines, circles, construction }` (`section construction
                           [on|off|toggle]`: the view's `set_construction` through
                           `record_draft_change`), `SectionConstructionSelect(ConstructionAction)`
                           (nothing picked: `arm_construction`) and `SectionConstructionCancel`
                           (`section construction cancel`: `cancel_construction`);
                           `ImportDrawing`/`ExportDrawing` read or
                           write a drawing in the dispatcher, next to the history entry the plan
                           becomes (`io::plan_file` + `apply_model_edit`) and the lines it prints;
                           `OpenProject`/`SaveProject` read or write the `.rfea` project document
                           (`io::project`), an open replacing the model, units and grid and
                           clearing the history and the selection, a save writing the current
                           path unless the line names one; a successful open or save records the
                           file in the settings' recent projects (`remember_project`), and
                           `ClearRecent` forgets the list; `NewProject` resets the project and
                           `SaveUnsaved`/`DiscardUnsaved`/`CancelUnsaved` answer the unsaved
                           prompt, which holds a `NewProject`/`OpenProject` back while
                           `ProjectState::dirty`; the dispatcher marks the document dirty from
                           `apply_model_edit` and from a **model** undo/redo (`apply_undo`/
                           `apply_redo` answer `Undone::{Nothing, Model, Draft}` - a draft undo
                           only requests a redraw) and from a units, grid or current-group
                           change; every section-draft edit is recorded in the same step by
                           `record_draft_change`/`record_draft_edit` (snapshot before/after,
                           label = `printed_label`: the last output line the handler wrote);
                           `DrawingDialogMode` and the
                           `OpenDrawingDialog` message (mode, format, version) open the OS dialog
                           for the bare forms; `ProjectDialogMode` / `OpenProjectDialog` do the
                           same for `file open` and the save forms without a file; `SettingsDialogMode` /
                           `OpenSettingsDialog` do the same for `settings load|save as`;
                           **materials**: Effects `MaterialCustom`, `MaterialLoad { library, name }`
                           (to the draft), `AddLibraryMaterial { library, name }` (the table's row
                           click: one `AddMaterial` through `apply_model_edit`, the name made
                           unique, dirty, then `open_existing` on the added record),
                           `MaterialEdit(id)` (opens the record); **every one of them ends in
                           `show_material_tab`** (sidebar tab `Materials`, `visible`, tile
                           `Focus` on the tool sidedock) - which is what `MaterialView::opened`
                           makes the pane react to; `MaterialName|MaterialStandard|MaterialSet` (the
                           draft), `SaveMaterial { name }` (one
                           `AddMaterial`/`UpdateMaterial` through `apply_model_edit`, the draft
                           marked saved), `SaveUserMaterial`,
                           `DeleteUserMaterial`, `ExportUserMaterial`,
                           `OpenMaterialLibraryDialog(library)`, `MaterialUnsavedSave|Discard|Cancel`;
                           the effect loop runs from a `VecDeque` so an answer pushes the held
                           effect back; **the leave gate**: `leaves_material(next)` (`Effect::Sidebar`
                           to another tab or hidden) and `MaterialEdit|Load|Custom|AddLibraryMaterial`
                           are held in `MaterialView::hold` while `unsaved()` and the
                           `MaterialUnsavedDialog` opens instead; `file new|open` close the view;
                           `CommandTargets` reads `DefaultMaterials`/`UserMaterials`
                           (`MaterialEntry`), `CommandPanels` the two material dialogs
src/command/builtin.rs     CommandSpec table + pure handlers: every verb's behaviour (nodes, beams,
                           groups and the `section` verb - `section add parametric <shape> <name>
                           <dim>=<value>… [group <id>]` builds the profile, measures it and binds the
                           group in one batch, `section list|properties|rename|delete` and
                           `section dialog` (Effect::OpenSectionDialog), `section save [<name>]
                           [group <id>]` (in place for a draft `section edit` opened: the name is
                           unique in the model but for that section) / `section edit <id>`,
                           `section user [list | save [<name>] | add <name> [group <id>] | delete
                           <name> | export <id>]` (the user section library: `section_user` +
                           `user_section_save|add|delete|export|list`, `existing_user_section`),
                           `section center cog` (`center_section`: the whole
                           draft onto its centroid, `Effect::SectionCenter`), `section zoom all`
                           (`section_zoom`: fits the section view to the whole draft,
                           `Effect::SectionZoomAll`; refuses an empty draft with
                           `NO_SECTION_GEOMETRY`), `section arc line
                           <id> middle|center <y> <z>` (`section_arc`: one handle of an arc edge,
                           validated against `SectionSnapshot::arcs`), `section construction
                           [on|off|toggle|cancel]` (`section_construction`: the picked lines/circles
                           flagged as construction or contour objects, `Effect::SectionConstruction`;
                           nothing picked parks the toggle in its select items step, `cancel` puts
                           it down),
                           `section mesh
                           size|generate|show|density [<factor>|on|off|toggle]|refine|add|
                           remove node` and `section tool mesh [refine|node]`, and `model group section
                           <group> <section|none>` (the group record carries the section id) -
                           `model node add` / `model beam add` cut the member a created node
                           lands inside, `model beam split <id> <distance>` cuts one at a distance from
                           its start - the middle snapping is that same cut at half the length -
                           `model beam line|profile <id> [on|off|toggle]` (`beam_shown`: hides or
                           shows that drawing of a member, prints the canonical line, answers the
                           bare form with the state as it stands, returns `Effect::BeamShown`) -
                           `split_edits` / `split_member` - `model node move by <dx> <dy> <dz>` and the
                           `translate_edits` plan behind every move: the selection by one vector, the
                           cuts it makes and the merges a node landing on another one causes, all in
                           one batch - `model beam group <id> <group>`, and `model group add|rename|
                           color|current|delete`: the model's `unique_group_name` appends a number to a
                           taken name, `current_group` picks the group a new member joins (its effect is
                           `Effect::CurrentGroup`, not a model edit), `rgb`
                           and `group_color_text` bridge a group's colour to `#RRGGBB` - `model clean` -
                           the properties panel, the two tools, the two dialogs, `file new|open|save|
                           save as|recent|unsaved` (the project document: `new` resets the project,
                           `open`/`save` carry paths and the unsaved answers are commands) and the
                           versioned `file import|export` - plus `delete`, the
                           selection expansion of the context menu and the `Del` key)
src/command/clean.rs       the geometry cleaner: merge_coincident, drop_duplicates, cut_at_nodes and
                           join_crossings over a scratch copy, repeated until a pass changes nothing
                           (MAX_PASSES / MAX_FIXES_PER_PASS make an endless loop impossible), plus
                           `fold` - a command's change and its fixes as one Batch - which
                           `apply_model_edit` runs after **every** model effect, so no history entry
                           holds a geometry the cleaner has not finished with. **`material`**:
                           `list|properties|edit|add <default|user> "<name>"|rename|delete|custom|
                           load <default|user> "<name>"|library [default|user]|default [list]|user
                           [list|save|delete|export]|save [<name>]|name|standard|set <field>
                           <value>|unsaved save|discard|cancel` (`material_line` prints the eight
                           characteristics in their engineering units) plus `model group material
                           <id> <material|none>`; `group_line` prints `, material N (name)` / `, no
                           material`
src/command/parser.rs      tokenizer (parse_line) + shared color syntax (parse_color/format_color)
src/command/registry.rs    CommandRegistry, CommandSpec (with its Scope), CommandContext,
                           SectionSnapshot (the section editor as a command sees it: open, name,
                           point/line counts, selection/moved, tool/method/axes/mesh flags,
                           `construction_lines`/`construction_circles` (`section construction`),
                           `mesh_size` (metres, the density factor bound) and `density_armed`
                           (`section mesh density`)
                           and `centroid: Option<DVec2>` for `section center cog` - `PartialEq`, no
                           `Eq`: it carries a float), `MaterialSnapshot { open, name, source,
                           unsaved }` + `default_materials`/`user_materials` (`LibraryEntry { name,
                           standard }`) for the `material` verb, docs/commands.md sync test
src/command/history.rs     History: the undo/redo stacks of the model **and** the section draft
                           (HistoryEntry = the line a command printed + a RecordedChange - a
                           ModelEdit, or Draft { before, after } of the custom-section draft with
                           the `DraftState` of `section_view.rs`); `clear` empties both when a
                           project document replaces the model, `forget_draft` drops only the
                           draft entries when another draft opens (`section custom`, `section
                           edit`)
src/model/mod.rs           Model resource (sections, groups, nodes and beams by id + the four
                           next-id counters), apply/invert of a ModelEdit (with Batch),
                           ModelError, ModelPlugin - the
                           model always holds at least one group (the **current** one is the group a
                           new beam joins; `default_group` is the lowest id, the one it falls back to)
                           and every beam names one the model holds; `current_group` /
                           `set_current_group` = the pick, project state the history never records;
                           `from_document` is the one door a whole project document is built through
                           (the same rules `apply` enforces, counters = max id + 1, every group's
                           section and material present) and `from_parts` the section-less form the
                           model tests use; **materials** (`src/model/material.rs`): the materials
                           map, `next_material_id`, `unique_material_name`, `groups_using_material`,
                           `MaterialNameTaken`/`MaterialInUse`/`InvalidMaterial`/`GroupMaterialMissing`
src/model/group.rs         GroupId and Group (id + unique user-defined name + colour as [u8; 3]
                           + the optional section and the optional material its members are made
                           of),
                           DEFAULT_GROUP_NAME / DEFAULT_GROUP_COLOR (250/250/250) - the records that
                           paint the members and name their profile
src/model/section/mod.rs   SectionId and Section (id, unique name, the parametric family it was
                           built from, its dimensions, the outline, the values measured from it
                           and `tessellation: Option<Tessellation>` - the mesh `section save`
                           stores - and `construction: Vec<Edge>`, the construction curves the
                           mesh was built around, restored by `section edit`), SectionError
                           (Shape/Contour/Region/Tessellation/Draft),
                           `Section::new`/`restore`/`new_custom` (checked_tessellation: a stored
                           mesh must cover the outline), `profile()` -> `Option<Profile>` (the 3D
                           view's extrusion, see `profile.rs`) - the profiles of the model
src/model/section/profile.rs  `Profile { rings, caps }` + `Profile::of(&Contours)`: what the 3D view
                           extrudes - every solid part's boundary rings sampled at `MESH_CHORD`
                           (outline CCW, holes CW, `Regions`' own winding) and the material
                           triangulated (`SectionMesh::of`) for the caps - derived, never stored
src/model/section/contour.rs  the section geometry: Edge (straight or on a circular Arc), the
                           closed Loop/Outline builders and Contours, whose moments are integrated
                           in closed form (Green's theorem over line and arc edges, the trig powers
                           expanded through complex exponentials): the exact area, centroid and
                           Iy/Iz/Iyz, plus `polylines` for the dialog preview and
                           `Loop::polyline(chord)` (a sagitta-bounded sampler for the analysis),
                           `Loop::signed_area`/`is_ccw`/`reversed` (a hole and an outline of the
                           same shape)
src/model/section/properties.rs  SectionProperties (area, Iy, Iz, Iyz, J, ky, kz, centroid,
                           Method) measured from the contours, and the cm²/cm⁴ read-out;
                           `Method { Exact, Pending }` (Pending prints `(pending)` - a custom
                           section's J/ky/kz await the torsion FEM on its mesh)
src/model/section/report.rs  what the custom editor reads from the draft: SectionReport (the
                           closed loops' SectionMeasurements + `open` while a contour is
                           unclosed), SectionUnits (mm- or cm-family by the 50 mm extent:
                           lengths/areas/moduli/second moments), the principal axes (Iu >= Iv,
                           angle from +Y towards +Z, rGu/rGv, Wel.u/Wel.v), the perimeter
                           (Loop::perimeter), `centroid()` (SI) beside `centroid_mm()`, and
                           `CENTRED_TOLERANCE` (1 nm: the "already centred" no-op of
                           `section center cog`) - a pure read, none of it stored
src/model/section/shapes.rs  the parametric families (Shape::Round/Pipe/Rect) and `Shape::Custom`
                           (not in `ALL`, no dimensions, its stored outline is the geometry;
                           `from_token("custom")`, torsion `(0.0, Method::Pending)`), the dimensions
                           each takes (name + default), the outline each builds, and the torsion
                           constant and shear factors the outline alone cannot answer
src/model/section/draft.rs SectionDraft (the name + the editor's **points**, the **lines that
                           run between them** - each an **edge** `DraftLine { start, end, arc,
                           construction: bool }` (`arc: Option<DraftArc { center, radius, ccw }>`,
                           a fillet edge on its own circle) - and the **circles** centred on them:
                           `DraftCircle { center: usize, radius, construction: bool }`
                           (`construction` marks a **construction object**: `set_construction`,
                           `touches_construction`, `construction_edges` - each line/arc as an
                           `Edge` and a circle as two half-turn arcs - and
                           `push_construction_edge|circle`; a construction line/circle is drawn
                           apart, never part of the contour: `degree`/`degrees`, `is_open_point`,
                           `rings_open`, `closed_loops`, `loops`, `closing_line`, `chain_walk`
                           and `resolve_intersections` skip it; copies inherit the flag);
                           `push_point`/`push_line`/`push_circle`
                           resolve every end/centre to a point of the draft, reusing one within a
                           nanometre, so a line always starts and ends at a point; `line_points`/
                           `line_middle`/`edge_closest` (arc-aware: a fillet is picked, snapped and
                           measured on its curve), `circle_center`, `is_circle_center`,
                           `degrees`/`degree` (the line degrees), `is_open_point`/`rings_open` (a
                           circle centre no line uses is never open), `nearest_endpoint`/
                           `nearest_middle`/`nearest_curve` (lines, **arc edges** AND circumferences
                           -> `CurveSnap { Line{..}, Arc{..}, Circle{..} }` with
                           `point`/`distance`/`point_at`: `From start` of an arc edge is arc length
                           from its start, of a circle arc length from its `+Y` point, CCW),
                           `circumcircle` (shared with the command and the canvas ghost),
                           `circle_loop` (a circle is two half-turn arcs), `arc_points`/`arc_steps`
                           (the sampled polyline the canvas paints; steps from the on-screen radius
                           so a chord's sagitta stays under `ARC_SAGITTA` = 0.2 pt, clamped
                           8..=256 - the fillet reads as a round arc at any zoom),
                           `move_plan` -> `MovePlan { points, arcs }` / `move_points` (the pure
                           plan the ghost draws and the move applies: both ends of an arc edge
                           carry its centre; an arc whose **one** end moved is **refitted through
                           its old midpoint** - `refit_arc`: `circumcircle` of the moved end, the
                           end that stayed and the old middle, `ccw` the way that puts the middle
                           on the arc - so it stays an arc; only three points in line straighten
                           it into its chord),
                           **the arc handles** (derived, never stored): `ArcHandle { Middle,
                           Center }`, `arc_handles` -> `Vec<ArcHandleSpot { line, handle, at }>`
                           (the middle of every arc edge, the centre once per circle
                           `same_circle`), `arc_handle_position`, `arc_circle_geometry` (the
                           points on the circle and the arc edges a centre move carries),
                           `arc_handle_plan` -> `ArcHandlePlan { points, arcs }` / `set_arc_handle`
                           (middle: the edge refitted through its ends and the point -
                           `refit_arc`, a straight chord when the three points are in line;
                           centre: the whole circle translates, other arcs refitted through their
                           old midpoints), `ArcHandleError { Missing, NotAnArc }`, `nearest_node`
                           (the `snap node` target: draft points and handles, a point winning a
                           tie),
                           `translate` (the whole draft rigidly: every point and the tessellation
                           settings, for `section center cog`),
                           `PlaneTransform { about, shift, angle, factor, mirror }` (`rotate`,
                           `scale`, `mirror(first, second)`, `translation`, `apply`,
                           `radius_factor`, `reverses_turn` - a turn/scale is
                           `about + shift + R(angle)·factor·(p − about)`, a mirror conjugates `M`
                           by the axis angle), `transform_plan` -> `TransformPlan { points, arcs,
                           circles }` (with `point_at`/`arc_of`/`radius_of`) / `transform_points`
                           (both ends transformed: rigid arc - centre transformed, radius ×
                           factor, turn flipped by a mirror; one end: refitted through the old
                           midpoint; a circle centred on a moved point scales its radius),
                           `copy_plan` -> `CopyPlan { points, lines, circles }` / `copy_points`
                           (the picked lines copied with both ends - a shared point copied once -
                           and the picked points; an arc copy's centre transformed, its radius
                           scaled and turn flipped; a circle centred on a copied point copied;
                           the identity copies nothing; the copies are appended after the
                           originals),
                           `offset_plan` -> `CopyPlan` / `offset_points` / `offset_distance`
                           + `OffsetError { Nothing, Zero, Branching, Collapsed, NoJoin }` (the
                           offset **copy** at a signed distance, negative inner / positive outer:
                           `offset_chains` walks the pick into chains through shared points
                           (`OffsetChain { lines, interior_left: Option<bool> }`, a branch refused) -
                           the signed area of the chain closed by its last-to-first chord names the
                           interior side (`None` = no area: positive is the left of the line's own
                           direction) - `offset_sides` turns that into per-line `outer` normals (an
                           arc's `outward` = `interior_left == arc.ccw`); corners join where the two
                           offset carriers meet (`offset_join`: lines via `line_intersection` with
                           the `OFFSET_MITRE_REACH` = 50×|d| spike guard, line-arc via
                           `line_meets_circle`, arc-arc via `circles_meet`, tangent within
                           `ON_LINE_TOLERANCE` = one point), free ends along the normal / radially
                           (`offset_end`), arcs concentric at `r ± d`, circles at `radius + d`
                           (centre shared), an edge whose new end fell behind its old start =
                           `Collapsed`),
                           `closing_line` -> `ContourClose` for `section close` (joins the two
                           **degree-1 open ends** of the chain the last line belongs to: walked
                           as a graph - `chain_walk` -> `ChainWalk::{Open, Closed, Junction}` -
                           from the last line's end and start, never by drawing order, so a line
                           deleted from a closed contour is put back; direction end side ->
                           start side), and
                           `tessellation: TessellationSettings` (global target edge length, local
                           size sites, forced vertices; `tessellation()`/`tessellation_mut()`),
                           `closed_regions` -> `Regions` (the source of the fill and the mesh) and
                           `push_edge` (a line or an arc edge, for `section edit`),
                           `loops` (lines' loops with `Outline::arc` for arc edges, walked forwards
                           or reversed, + circle loops), `section_loops` (the same, oriented the
                           way a section reads them: through `Regions`, outlines CCW and holes CW
                           whichever way they were drawn - `draft_profile`/`section save` stores
                           these), `closed_loops` -> `ClosedLoops` (the loops that are
                           closed already, peeling free ends and junctions away, + `open`),
                           **the corner API**: `CornerKind { Fillet, Chamfer }`, `Corner { lines,
                           point, first, second, arc }`, `CornerError { NotTwoLines,
                           NoIntersection, NotStraight, NoCorner, NotPositive, TooLarge }`,
                           `shared_point`, `corner(first, second, size, kind)` (the pure plan: the
                           interior angle `θ`, trim `r/tan(θ/2)` for a fillet else the distance,
                           centre on the bisector at `r/sin(θ/2)`) and `round_corner` (the two lines
                           end at the tangent points, the arc or straight cut joins them as a new
                           edge, the old corner point is **deleted** when nothing else uses it),
                           `set_circle_radius` / `set_arc_radius` + `radius_plan` / `radius_origin`
                           / `fillet_corner` (the radius edit: a circle keeps its centre; a fillet
                           arc between two straight lines is **re-cut** - `fillet_sides` extends
                           the two straight neighbours to the corner they meet at, `fillet_plan`
                           makes the tangent points and arc of the new radius, both ends move
                           along their lines; **any other arc edge** runs on a circle, and the
                           **circle** takes the new radius: every arc edge on it (`same_circle`)
                           gets it and every point on it scales along its ray from the centre
                           (`point' = centre + (point - centre) * r/r0`), so all arcs keep their
                           angles and no arc is left with an end off its circle;
                           `refit_other_arcs` refits any arc on *another* circle that shared a
                           moved point through its old midpoint (`refit_arc`, the `move_points`
                           rule); invariant: an arc's ends always lie on its circle
                           (`closest_on_arc`/`arc_points` rely on it); `ArcPlan { first, second, arc }`,
                           `RadiusError::{Missing, NotAnArc, NotPositive, NoCorner, TooLarge}`),
                           `resolve_intersections` -> `Vec<Split { at, kind: SplitKind }>`
                           (the draft's twin of the model's cleaner, a pass the editor runs
                           after an outline edit; three rules, working on straight lines AND
                           fillet arcs: (1) a point strictly inside an edge - `ON_LINE_TOLERANCE`
                           1 µm, `on_open_segment`/`point_on_open_arc` - splits it in two with
                           the second half inserted right after the first (arc halves keep the
                           `DraftArc`), (2) two crossing edges get a new point and both are split
                           - `crossing_point` for two lines, `segment_circle`/`circle_circle`
                           for lines and arcs, tangency (two points closer than the tolerance)
                           and same-circle arcs cross nothing - (3) an edge crossing a
                           `DraftCircle`'s circumference is split there, and a circle with **two
                           points or more** on its circumference (`circle_with_points`: crossings
                           of the edges through it or points of the draft on it, sorted by angle)
                           is cut into arc edges between them (`cut_circle_at` /
                           `cut_circle_through`, ccw on its own centre/radius, centre point
                           dropped when unused); two crossing circles are cut into arcs the same
                           way; a circle centre that is no edge vertex cuts nothing;
                           `SplitKind::{Point, Crossing, Circle, Circles(DVec2), CircleCut(usize)}`
                           (`circle cut into 2 arcs`); a `MAX_SPLIT_PASSES`/`MAX_SPLITS` cap;
                           `push_*`/`open_section`/`restore_draft` never run it;
                           `loops`/`closed_loops` accept a loop of two arcs (or an arc and a
                           chord) - a loop of two straight lines stays `TooFewEdges`);
                           `line_edge(line)` / `circle_half_edge` (a line's or circle half's
                           `Edge`), `reattach_density` (the settings' density edits are put back
                           onto the points/lines/circles they are attached to - the view calls it
                           before every mesh rebuild; `remove` remaps targets and drops the edits
                           of removed objects, `split_line_at`/`cut_circle_through` hand the
                           shifted ids to `TessellationSettings::split_line`/`cut_circle`),
                           `DraftError` naming what is not a closed contour,
                           including a point no line uses) - transient, not a model record, not
                           on the undo history
src/model/section/region.rs  the inside of a set of closed loops: Regions/Region (an outline
                           wound counter-clockwise and its holes clockwise), decided by
                           **containment** (even-odd nesting depth, so a hole is found whichever
                           way it was drawn and an island inside a hole is a second part),
                           `area`/`holes`/`contains` (and `Region::contains`, `inside` pub(crate)),
                           RegionError (empty, crossing, touching)
src/model/section/mesh.rs  SectionMesh (vertices, counter-clockwise triangles), `of(&Regions,
                           chord)` - holes bridged into their outline by a segment that touches
                           nothing, then the shared ear clipper - `area`, `contains` and
                           `boundary_edges` (the stress phase's φ = 0 outline), the last three
                           `#[cfg(test)]`; MESH_CHORD is the arc sampling tolerance. This is the
                           **fill highlight's** fan, not the FEA mesh
src/model/section/tessellation.rs  the quality mesh the FEM runs on: SizeSite { at, size, radius,
                           target }, SizeCurve { points, size, radius, target } (a density edit
                           along an object; `target: Option<DensityTarget>` = the draft object it
                           is attached to: `Point(id)`, `Line(id)`, `Circle { id, half }`,
                           transient - not saved),
                           TessellationSettings { size, sites, curves, fixed } (size_at: min of the
                           global length and every site's / curve's linear ramp - curve distance
                           by `polyline_distance`; densify(points, edges, factor, distance): a
                           picked point -> `place_site`, an edge -> `place_curve` at size/factor,
                           each tagged with its target, the ramp
                           radius = density_radius(size, distance) = `distance` x the **global**
                           size (DENSITY_DISTANCE = 6 when the distance is no positive number - a
                           disk/slab of 30 mm at the default 5 mm, at any factor), same polyline
                           replaces, factor <= 1 adds nothing;
                           density_size, DENSITY_FACTOR = 2; refine_node/add_node/remove_node,
                           prune to the material (an attached edit is never pruned),
                           translate: the sites, curves and forced vertices move with the section;
                           the attachment upkeep: reattach_density(shape) re-derives every
                           attached edit from its object as the draft answers it now
                           (`DensityShape::Point|Edge`, dropped when the object is gone),
                           remap_density (draft renumbered by `remove`), split_line (a split line
                           keeps its edit on both halves, later line ids +1), cut_circle (a cut
                           circle's edit goes onto every arc, later circle ids -1),
                           detach_density (clears targets - `section save`)), Tessellation { settings, vertices,
                           triangles }
                           with `of(&Regions, settings, &[Edge])` - the edges are the
                           **construction** curves, sampled by `sample_edge` and inserted BEFORE
                           the refinement by `insert_chains` (`VertexGrid` snaps a segment within
                           `VERTEX_WELD` = 1 nm onto an existing vertex, then
                           `cdt.add_constraint_and_split` splits the boundary ring or another curve
                           where they cross), so no triangle crosses one and none is left flat
                           along one; `force_vertices` keeps the fixed ones; seeds keep
                           `SEED_INSET` off the boundary and `CONSTRAINT_INSET = 0.35·h` off the
                           chains; `area_candidates` skips faces outside the material by
                           `rings_contain` on the centroid (never spade's `excluded_faces`) and
                           keeps the same clearance off the chains - and `from_contours` (test
                           door), `validate(&Regions)` (finite, in range, CCW, centroids in
                           material or within `MESH_CHORD` of the rings - a fine mesh's boundary
                           polygon leads the chord polygon by up to one sagitta, so a thin
                           triangle hugging an arc has its centroid in that sliver - and area
                           match), `min_angle`, `summary` -> TessellationSummary,
                           `boundary_edges` (cfg(test)); behind it `spade`
                           (ConstrainedDelaunayTriangulation + RefinementParameters: angle limit
                           25°, area bounds, `exclude_outer_faces(chains.is_empty())` - spade's
                           crossing-parity peeling misclassifies the faces along an internal
                           constraint); boundary sampled at the local length (marched along each
                           edge, `sample_edge`), adaptive seed
                           lattice, fixed vertices forced; kept faces are chosen by `rings_contain`
                           on the centroid; MIN_SIZE 0.1 mm, DEFAULT_SIZE 5 mm, MAX_VERTICES 20000
src/model/triangulate.rs   the one ear clipper: `ear_clip`/`ear_clip_ring` (a ring, so a bridged
                           polygon with copies of a point clips), the strict self-intersection
                           check, and the geometry predicates `cross`/`point_in_triangle`/
                           `segments_intersect`/`on_segment`/`self_intersects`/`tolerance`;
                           an ear is **blocked** by a vertex inside it **or on its boundary**
                           (except a twin at one of its corners - the two sides of a bridge;
                           `touch` = `length_tolerance`), because a vertex on the ear's diagonal
                           would fold the ring when the ear is clipped (the corners of an I shape
                           line up that way); a ring with no convex corner left is a **flat
                           remainder** (all collinear) and is dropped, only a ring that still has
                           a convex corner but no ear is `SelfIntersecting`
src/model/node.rs          NodeId (attributed by the model, never reused) and Node (id + SI position)
src/model/beam.rs          BeamId and Beam (id, the two NodeIds it spans, its group, and its
                           orientation: a rotation about its own axis in radians, measured from the
                           horizontal), plus
                           `middle` (the midpoint the middle snapping captures), `with_end` (the end a
                           merge re-hangs), `is_on_segment` / ON_BEAM_TOLERANCE (the inside a node
                           created there cuts apart) and `crossing` / CROSSING_SINE (the point two
                           members meet at, interior to both, within that same tolerance)
src/model/edit.rs          ModelEdit (node, beam, group, section and material Add/Remove/Update +
                           the all-or-nothing Batch) and its exact inverse
src/model/material.rs      MaterialId, Material (id, unique name, optional standard and the nine
                           characteristics in SI: yield_strength, tensile_strength, young,
                           poisson, shear, density, expansion, conductivity, specific_heat),
                           MaterialField (the nine tokens; `ALL` = fy, fu, E, nu, G, rho, alpha,
                           lambda, cp - the order of the tab and the library table; `material
                           list` prints E first), their engineering unit - MPa (fy, fu), GPa, -,
                           GPa, kg/m3, 1e-6/K, W/(m*K), J/(kg*K) - and `to_si`/`to_unit`, the one
                           unit conversion), MaterialError and `Material::validated()` (finite;
                           E, G, rho, cp > 0; fy, fu, kappa >= 0; -1 < nu < 0.5) - what a group's
                           members are made of (`Group::material`)
src/model/units.rs         length and angle boundary: metres/radians <-> project units, parsing,
                           zero-trimmed formatting, and SAME_ANGLE (the tolerance two angles are equal within),
                           plus SECTION_UNIT - the dimensions of a section profile are always
                           millimetres, whatever the project length unit is
src/io/mod.rs              CAD exchange: CadFormat (DXF/DWG, by extension or command token),
                           DrawingVersion (2018…R14, the DXF/DWG file version each maps to),
                           CadError, the $INSUNITS metres table and the reverse code a project
                           unit exports with; `write` and `plan_file` are the two doors the
                           dispatcher calls; re-exports `project::ProjectPlugin` (the
                           `ProjectState` resource of `file open|save`); `project::section_of` is
                           `pub(crate)` - the one reader of a section record both the project
                           document and the user section library go through
src/io/import.rs           `file import`: reads a DXF/DWG through acadrust and plans the model change -
                           LINE is a beam, every polyline segment is a beam (the closing one too), POINT
                           is a node; endpoints are deduplicated on a micrometre key (the model's nodes
                           seed it), a segment an existing beam already joins is skipped, a layer is a
                           group (an existing one keeps its colour, a new one takes the layer colour,
                           ACI 7/ByLayer/ByBlock/None -> DEFAULT_GROUP_COLOR), and the whole import is
                           one Batch (groups, nodes, members) so one undo takes it back
src/io/export.rs           `file export`: the model as a drawing - one layer per group (name sanitised
                           to DXF's symbol rules, group colour), one LINE per beam on its group's layer,
                           no POINT entities, coordinates in the project unit and $INSUNITS set; the
                           document version is the requested DrawingVersion (DxfWriter::with_version,
                           dwg reads `document.version`), so `file export … R14` down-saves
src/io/project.rs          the **project document** `file open|save` (`*.rfea`, TOML): the versioned
                           ProjectFile schema (version = 4, [units], [grid], [model] current-group,
                           the typed [[sections]] array with its contour/edge/arc records, its
                           optional `[sections.mesh]` (MeshRecord: size, sites, curves
                           (CurveRecord: points, size, radius; skipped when empty, so a v3 record
                           reads unchanged), fixed, vertices,
                           triangles; a version-1 file reads without one) and its optional
                           `construction` (the construction curves, EdgeRecords):
                           [[groups]]/[[nodes]]/[[beams]] and a group's optional section), the
                           reserved sections ([materials], [supports], [loads], [load-combos],
                           [joints], [results]) kept as opaque toml::Value tables and written back
                           verbatim, the lenient `sections` reader (an old empty `[sections]` table
                           is "no section"), ProjectError, the atomic `read`/`write` over;
                           **version 5** adds the typed `[[materials]]` array (SI, `material_of`
                           validated like `material save`) and the optional `material` key of a
                           group (`GroupRecord.material`), an old empty `[materials]` table
                           reading as "no material" (`materials_of`) - `materials` is no longer a
                           reserved section; the atomic `read`/`write` over
                           `persist::write_text`, the `Model::from_document` load door, and the
                           ProjectState resource (`path`, `reserved`, `dirty` and `pending` +
                           PendingProjectAction - what the "Unsaved changes" prompt holds back) +
                           ProjectPlugin
src/io/material_file.rs    the **material libraries** (`material load|library|default|user`): one
                           TOML format (`version = 1`, `[[materials]]` records with `name`,
                           optional `standard` and the nine characteristics in the engineering
                           units of `MaterialField`), `MaterialLibrary { Default, User }`,
                           `LibraryEntry { name, standard }`, `MaterialEntry` (`of(&Material)` /
                           `to_material(id)` through `MaterialField`, validated), `parse` (newer
                           version, nameless/duplicate/unusable entry refused), `DefaultMaterials`
                           (loaded from `res/materials/default.toml` - the shipped read-only steels
                           S235..S460, A572 Gr 42..65 - never written) and `UserMaterials`
                           (`user_settings/materials.toml`, `persist::materials_file`: refresh,
                           read, `save` replacing or appending an entry, `delete`; not undo, never
                           dirty) - `docs/materials.md`
src/io/section_file.rs     the **user section library** (`section user`, `user_settings/sections/`):
                           SectionFile (version = 1, name, shape, definition, contours, optional
                           mesh + construction - the ProjectFile `[[sections]]` record minus its
                           `id`; `SectionFile::of(&Section)` / `restore_section(id, name)` through
                           `project::section_of`, so an entry's mesh is checked like a document's;
                           `profile_text` = `custom` / `round d=20`), `slug` (lowercase, runs of
                           non-alphanumerics as one `-`, Windows device names prefixed), `parse`
                           (a newer version or a nameless file refused), `UserSections` resource
                           (load(folder) = sections_folder, entries by name, refresh -> notes per
                           unreadable/duplicate file, read, save -> (path, replaced) with the next
                           free `<slug>-N.toml` for a taken slug, delete) - NO_USER_SECTIONS
src/ui/mod.rs              UiPlugin: egui pass order, reset_pointer_capture, capture_modal_pointer
                           (first in the pass, so an overlay sees a modal in the same frame),
                           Modals (the one owner of "does the UI own the keyboard?" - every dialog,
                           `SectionUserDialog`, `MaterialLibraryDialog` and `MaterialUnsavedDialog`
                           included, the context menu, the snap popup, the
                           group picker, the group sheet's row menu, the section sheet's method
                           menu and the tool sidedock's method menus: `sidebar.menu_open()`),
                           escape_tool (Esc
                           drops a live move,
                           puts the armed editing tool down through its own command, else queues
                           `select clear`)
src/ui/chrome.rs           chrome colour scheme: foregrounds/is_dark, tab_fill/tab_rounding, body/body_frame,
                           section/section_frame (titled group on the top-level surface),
                           intermediate (recessed well inside a section) and collapsible (a frame of a
                           tool pane: disclosure arrow, whole-row header, same top-level surface, and an
                           `enabled` flag that dims the title, refuses the click and disables the body)
src/ui/color_dialog.rs     the colour dialog every colour swatch opens, laid out like Blender's picker:
                           `color_edit_button(ui, &mut Color32, alpha, t) -> ColorEdit { response, open }`
                           - a swatch (interact_size, so every layout is unchanged) whose popup is a
                           hue/saturation wheel (mesh, red at the bottom, hue clockwise: `hue_of` /
                           `wheel_marker_at` are inverses; a ring marker shows the pick) with a value
                           slider beside it, a `RGB | HSV | Hex` tab row (`Button::selected`) and the
                           fields of the mode (`R`/`G`/`B` 0-255, `H`/`S`/`V` 0-1 three decimals, or the
                           hex TextEdit parsed with `settings::parse_hex`, tinted while malformed) plus
                           `A` in percent (0-100) only when `alpha`, i.e. when the setting stores its
                           transparency in the colour. A `Picker { mode, hsva, shown }` in egui temp
                           memory is the state: the colour is derived from the HSV (`write_hsva`), so a
                           grey keeps the dragged hue, and a colour changed from outside refreshes the
                           HSV. Callers keep a draft while `open` and commit one command when it closes.
src/ui/app_bar.rs          top menu bar (bar_height): File/Edit/View/Settings/Help; items queue commands
                           - the File menu shows the project document name (`Untitled` until the
                           session is attached to one) and holds New, Open…/Save/Save as…, an Open
                           recents submenu of the last seven files (each item queues
                           `file open "<path>"`, each name-only item; `No recent project` while
                           empty), Import… and an Export… submenu of the two formats and their
                           seven releases, above the two settings-file items
src/ui/tiles.rs            the tiled workspace: Pane (Viewport, Console, ToolSidedock, Properties,
                           SectionEditor), TilesState (the `egui_tiles` Tree + the saved
                           TilesFile + the queued LayoutRequests), PaneSlot (`Unmanaged`/`Hidden`/`At`), the
                           TilesBehavior (titles - the editor's is the draft's name via
                           `editor_title` - tab/separator colours, the tab cursor - an arrow over a
                           tab, the grab one only over the empty bar - and tab drags), tiles_panel (lays
                           the tree out between the two fixed strips, publishes the pane slots and the
                           3D pane, publishes the pointer capture) and apply_viewport_to_camera (the 3D
                           pane is the render camera's viewport); the 3D view and the section editor
                           are one tab group, the editor hidden until a draft opens. **The editor
                           tab's menu**: right-clicking that tab (its `on_tab_button`) offers
                           `Rename` (translated `tab_rename`, the menu drawn with
                           `context_menu_style(&previous, menu)`), which opens `TabRename` (the
                           transient `text: Option<String>` + `focused`), and `tab_ui` then draws
                           a `TextEdit` (`TAB_RENAME_ID`, whole name selected, `rename_tab_ui`)
                           instead of the title - every other tab goes through `StockTab` (the
                           stock `egui_tiles::Behavior::tab_ui` with this workspace's look).
                           `Enter` / focus lost commits, `Esc` or blank cancels; the committed
                           name is queued as `section name "<name>"` (`section_name_command`,
                           quotes dropped), the command makes it unique in the model.
                           Below a separator the same menu carries `Save section`
                           (`SECTION_SAVE_COMMAND`) and `Save to library`
                           (`SECTION_SAVE_LIBRARY_COMMAND`), enabled by `TilesBehavior::savable`
                           (`SectionView::savable()`); a pick sets `TilesBehavior::saved:
                           Option<&'static str>` (`TabMenu`), which `tiles_panel` queues on
                           `TabStrip::requests`.
                           **The editor tab's close cross**: `is_tab_closable` is true only for
                           `Pane::SectionEditor` while `editor_title` is `Some` (a draft is open;
                           the docked panels are hidden by their own commands, never deleted),
                           and `tab_ui` draws the editor's tab itself (`editor_tab_ui`: the same
                           `TAB_TITLE_SPACING` margins as the stock tab, the fill/title/cross in
                           `chrome::tab_fill` / `chrome::foregrounds`, `TAB_CLOSE_SIZE` 12 +
                           `TAB_CLOSE_PADDING` 4 room); a cross click (or a middle click on the
                           tab, or `on_tab_close`, which returns `false` and never lets
                           egui_tiles remove the tile) sets `TilesBehavior::closed`, and
                           `tiles_panel` queues `section discard` on `TabStrip::requests` - the
                           panes hide through `visible`, the tree never loses a pane.
                           `TabStrip` is the `SystemParam` bundling `TabRename` +
                           `MessageWriter<CommandRequest>` + `Res<MenuSettings>` (the system is
                           at Bevy's 16-parameter limit)
src/ui/eye_glyph.rs        the eye glyph drawn in more than one place: `paint_eye` - the mesh eye of
                           the `Tessellation` frame of the `sections` pane and both eyes of every row
                           of the `Beams` sheet (the member's line and its profile) are one drawing
src/ui/snap_glyph.rs       the snapping marks drawn in more than one place: `paint_tangent_glyph`
                           (a circle of `radius` with its 45-degree tangent line, touching it at the
                           upper-right diagonal point) - the status bar's `Tangent` icon and the
                           section canvas' tangent capture mark are the same drawing at two sizes
src/ui/status_bar.rs       bottom status strip (status_height = bar_height): the tool in hand on its left
                           edge (`Select` / `Creating Node` / `Creating Beam` / `Moving`,
                           active_tool_text), the selection count beside it (`3 nodes`, `2 beams`,
                           `5 multiple items`), then `Current Group: <name>` - the group a new member
                           joins - which opens the list of the model's groups on a click
                           (GroupPicker: anchor, rect, fresh) and queues `model group current <id>`;
                           the
                           project's display units on its right edge (`Unit: m | deg | kN`) and the
                           icon-only controls after that one, laid out from the right edge (so `ALL` is
                           the reverse of the row on screen: `Node`, `Middle`, `Beam`, `Tangent`, `Ortho`,
                           `Grid` from the left) - StatusIcon::NodeSnap queues `snap node toggle` and
                           opens the
                           radius popup on a right click (SnapPopup: position, value in flight, rect),
                           StatusIcon::MiddleSnap (a member with a triangle at its middle)
                           `snap middle toggle`, StatusIcon::BeamSnap (a member with an hourglass on it)
                           `snap beam toggle`, StatusIcon::TangentSnap (a circle with a line touching it
                           at 45 degrees, `snap_glyph::paint_tangent_glyph`) `snap tangent toggle`,
                           StatusIcon::Ortho (the perpendicular-lines glyph)
                           `snap ortho toggle`, StatusIcon::GridSnap (the lattice with its node ringed)
                           `snap grid toggle`; the **input-mode group** sits left of the snapping icons
                           behind a one-point derived divider (`group_divider`): `InputMode::ALL` laid
                           out in reverse (read left to right `Auto`, `Polar`, `Relative`, `Absolute`),
                           each an `icon_button` whose glyph `paint_input_glyph` paints (a circular
                           arrow around a dot, a ray with its swept arc, a displacement arrow with its
                           axis legs, an axis corner with a ringed point), the mode in session lit and
                           a click queueing `input <mode>` (`input_command`); every icon-only control
                           goes through `icon_button` (`status_icon` / `input_icon`), so the raised
                           tab look and the derived glyph colour have one owner. StatusBarData bundles
                           the resources it reads (including `input: Res<InputMode>`), because a Bevy
                           system holds at most sixteen parameters. `SectionFront` carries
                           the editor's tool, its mesh method (`Refining Mesh` / `Adding Mesh Node`)
                           and its warning for `tool_readout`; `StatusBarData::section_name` carries
                           the Custom section name dialog, whose `warning(t)` (`bar_warning`) wins
                           on the bar while the modal dialog is open
src/ui/console.rs          the console pane body: log, prompt, focus/history; `PaneSlot::Unmanaged`
                           keeps its old docked strip for the panel tests
src/ui/selection_overlay.rs the selection overlay: a filled ring around every selected node's marker
                           and an id for it, a highlight line and id for every selected beam - the
                           id pushed off the member along its **screen perpendicular**
                           (`Span::normal`) so it never sits on the line - plus its **local gizmo**
                           (`x` along the member, `y`/`z` turned by the orientation angle, each axis
                           `beams gizmo size` points long and drawn from a projected world tip), and
                           the ring of the node `snap node` captured, the **mid handle** - the
                           small triangle - of the middle `snap middle` captured and the **snap
                           handle** - the hourglass - of the point `snap beam` captured, in the node
                           hover colour, sized `beams middle size` / `beams snap size` (egui painter on
                           the background layer, projected with `OrbitCamera::project`, clipped to the
                           band the panels leave)
src/ui/tool_cursor.rs      the creation crosshair, and the gesture that places a point; `Stroke`/
                           `stroke_of` are the shared field vocabulary (and `mode_key_of` reads the
                           move's `!`/`@`/`#` keys as an `InputMode` from the layout's produced
                           character):
                           while a tool is
                           armed the pointer over the 3D view becomes a painted crosshair on the point
                           the tool published, with its name (`Node`/`Beam`) and three fields
                           `X`/`Y`/`Z` beside it (`+X`/`-Y`/… and one field while the ortho lock draws a
                           member, `From start` and one field while `snap beam` captured a member -
                           the distance along it, live; a validated one queues `model beam split`). `X`
                           takes the keystrokes (digits, `.`, `-`, numpad or
                           top row), `,` (or `Tab`, its twin at any time) locks a field and hands over
                           to the next, pinning the aim to the plane/line the locks leave (published
                           as `AimConstraint`), and on the last field (`Z`) it places the point like
                           `Enter` (`apply`, `Stroke::Next`); `Enter`
                           or a left click queues the `model … add` line a click used to; a finished member
                           hands its far end to the next one (`place`, members chain, `Esc` ends the
                           chain, and `preview_line` keeps the member just placed drawn until the
                           pointer leaves its far end); ToolCursor = the three axes (live / entering /
                           locked), the beam's first end, the member last placed (`placed`) and the ortho
                           direction (`pick_axis`, read on the screen every frame)
                           and the mode flags, and it also hides the OS pointer while it draws; a pointer
                           away from the view freezes it on its last point (`held`), never cancels it.
                           `Axis`, `Stroke`, `stroke_of`, `field_row`, `paint_crosshair` and the block
                           layout helpers are `pub(crate)`: the move block reuses them
src/ui/node_table.rs       the `Nodes` sheet of the properties panel: an egui_extras `TableBuilder`
                           (sticky header, stripes, hover band tracked by the panel) over the model's
                           nodes - id, coordinates, delete, add - over per-row NodeDraft copies; one
                           command per committed gesture, never per frame; no colour column (one colour
                           paints them all) and no body title (the panel's tab names the sheet)
src/ui/beam_table.rs       the `Beams` sheet of the properties panel: the same sheet idiom over the
                           model's beams - id, the two (read-only) ends (the three id columns are
                           sized for `ID_DIGITS` = 5 digits: `ID_WIDTH` = `DIGIT_WIDTH` 7.34375 x 5
                           + 1.3 = 38 pt, and `END_WIDTH`/`END_MIN` are that same width, so the ends
                           can only be widened; guard test `the_id_columns_hold_five_digits`), a
                           group combo box (colour
                           swatch + name, `model beam group <id> <group>`), an editable orientation,
                           two **eye** columns headed `Line` and `Sect.` (`beam_table_line_title` /
                           `beam_table_profile_title`, `EYE_WIDTH` 34 to hold the title; the
                           member's line and its profile: `eye_cell`, lit while that part is drawn,
                           dim while hidden, dimmed further and inert for a profile whose group names
                           no section; a click queues `model beam line|profile <id> toggle`), delete,
                           and a `+` row that joins
                           two typed node ids; a committed orientation, a picked group or an eye
                           click fills every beam selected in the 3D view when the edited row is one
                           of them; it carries no body title either
src/ui/group_table.rs      the `Groups` sheet of the properties panel: id, an editable name
                           (`model group rename`), the colour swatch (`model group color`, one command
                           per pick), the **section combo** (`model group section`, with `- None -`
                           for a group that has none), the **material combo** (`model group
                           material`, the same `- None -`), the read-only **member count**, delete,
                           and a
                           `+` row that creates a group from a typed name and a picked colour
                           (`model group add` - the command appends a number to a taken name); the
                           **id cell picks** the current group (`model group current <id>`, the row
                           of which is the chosen line); a right click on a row opens its menu -
                           `Select all objects` queues `select group <id>` (every member of the
                           group) - and the menu's open flag feeds `Modals` so `Esc` closes it, not
                           the selection; and `colour_of` is shared with the group cell of the beam
                           table
src/ui/section_table.rs    the `Sections` sheet of the properties panel: id, an editable name
                           (`section rename`), the profile family, the read-only measured values in
                           cm²/cm⁴ (A, Iy, Iz, J, ky, kz), delete, and a `+` row whose button opens
                           the **section-method menu** (`SectionMethod::ALL`: Parametric / Variable /
                           Library / User library / Custom, each queuing its `section …` line); the
                           same draft/commit idiom as the group sheet, and the menu's open flag
                           feeds `Modals` so `Esc` closes it. **A section row edits its section**:
                           a right click on the row opens `section_menu` (`Popup::context_menu`,
                           the group menu's look and `menu_open` mirror) whose first item
                           `Edit Section` (`section_menu_edit`) queues `section_edit_command(id)`
                           = `section edit <id>`, and a **double click** on the row queues the
                           same line; the read-out labels (id, profile, values) are
                           `.selectable(false)` so the row's cell response (the table's
                           `.sense(Sense::click())`) takes the right click and the double click -
                           the name `TextEdit` and the `×` button keep their own gestures. The row
                           **lights on hover** (`row.set_hovered`, one pass of lag like the other
                           sheets): `hovered` is ORed from the name field's, the `×` button's and
                           the whole `row.response().hovered()` (the union of the cell responses:
                           a hover-only label leaves the cell as the hovered widget)
src/ui/section_dialog.rs   the **Section** dialog (`section dialog`): shape combo, name, group
                           combo, the family's dimension fields in millimetres (always - a profile
                           is described in mm), a live
                           outline preview and the measured values; `OK` queues one
                           `section add parametric … [group <id>]` line
src/ui/section_name_dialog.rs  the **Custom section** name dialog (`section custom`): one name field
                           (empty on open; `OK` disabled while the name is invalid) and
                           `OK`/`Cancel`; `name_dialog_body` is the testable body - `Enter` in the
                           field is `OK` (`lost_focus()` read BEFORE the field re-requests focus:
                           read after, the key is swallowed), `name_warning` is the rule of
                           `section custom "<name>"` (blank -> `NameWarning::Empty`, a double
                           quote -> `Quoted`), `settle` accepts a valid name (queues
                           `section custom "<name>"`, the command that makes the name unique and
                           opens the editor), refuses an invalid one (dialog stays open, raises
                           `warning: Option<NameWarning>`) and clears the warning once a valid name
                           is typed, or on `Cancel`/`open`; `warning(t)` is what the status bar
                           prints (`section_warning_no_name`/`section_warning_no_quote`)
src/ui/section_unsaved_dialog.rs  the **Unsaved section** prompt (`section discard` on a draft
                           with work the project does not have): SectionUnsavedDialog (open /
                           close / is_open) drawn with `modal_frame` + `chrome::body`; `Save`
                           / `Discard` / `Cancel` queue `section unsaved save|discard|cancel`
                           (`Esc` and a backdrop click are Cancel) - the section twin of
                           `unsaved_dialog.rs`; the open flag is dispatcher-driven
                           (`Effect::SectionUnsavedPrompt`), the widget closes it when it queues
                           the answer; i18n `section_unsaved_title`/`section_unsaved_message`
                           (en/fr)
src/ui/section_user_dialog.rs  the **User library** dialog (`section user`): SectionUserDialog
                           (open/close, offset, grab) drawn with modal_frame like the other modals;
                           `user_dialog_body` lists the `LibraryEntry` rows of `UserSections` (name,
                           profile, `Delete` / `Add` buttons queueing `section user delete|add
                           "<name>"`) above `Close` and `Save draft` (`section user save`, enabled
                           while `SectionView::has_draft`) - no prose, nothing read from disk in the
                           pass; the system closes the dialog on `Close`, Esc/backdrop or any row
                           act; `DialogLook` SystemParam bundles `Language` + `GuiColors` (the
                           system would otherwise take 8 parameters)
src/ui/section_view.rs     the custom-section editor: SectionView (visible, the pane rect, the one
                           draft, View2d focus/zoom/roll, the tool in hand - `tool_kind:
                           Option<SectionTool>`, `None` being the selection mode - the LineTool
                           (line/node gestures), the `CircleTool` (method, points picked so far,
                           the `Radius` field, `pick: LineTool`), the `ArcTool` (the same with
                           the `Angle` field for `start-center-angle`), the `RectangleTool`
                           (`first: Option<DVec2>` + `pick: LineTool`, a ghost rectangle from
                           `rectangle_corners`, one `section rectangle …` line), the picked
                           `SectionSelection`,
                           the hover `SectionPick`, the
                           `SectionBand` (pressed/rectangle/lasso) and the `SectionMove` in
                           flight, the gizmo hover and the
                           RollFlight), the Y-Z canvas (background theme, 10 mm/100 mm grid in the
                           grid colours, Y green and Z blue axes, the draft drawn by `paint_draft`
                           in the user's `SectionDisplay` - every line (a construction object in
                           the construction stroke, `paint_curve` solid/dashed/dotted and
                           `paint_circle_curve`), every point's marker, and
                           the thin ring of every point that fewer than two lines meet - the
                           closed-loop highlight `paint_fill`/`closed_material` in `fill_color`
                           at `fill_opacity`, the preview and the rings of captured points) and its
                           gestures -
                           pan/zoom/in-plane turn through the 3D `view_drag` chords (the wheel
                           zooms in scrolling up, as the 3D camera does); a two-axis
                           orientation gizmo at `gizmo corner`/`gizmo size`
                           (`gizmo::paint_gizmo`/`DrawnAxis::on_plane`) whose click glides the
                           plane until `±Z`/`±Y` points up (`RollFlight`, `roll_for`) and whose
                           drag turns it; the crosshair with the `Y`/`Z` fields in mm
                           (`tool_cursor`'s `field_row`/`paint_crosshair`/`stroke_of`), `,`/`Tab`
                           field locks, `Enter`/click places, lines chain; the 3D locks -
                           `snap ortho` (one `+Y`/`-Z` distance field on an axis through the first
                           point), `snap middle` and `snap beam` (the `From start` distance field on
                           a captured line), `snap tangent` (the tangent point of the circle or arc
                           edge under the pointer, measured from the line's first point and marked by
                           `paint_tangent_capture` = `snap_glyph::paint_tangent_glyph`), `snap node`
                           (the nearest point of the draft) and `snap grid`; and the session's
                           `InputMode` on every creation tool's point picker (`LineTool::vector_origin`
                           / `mode_origin`): once a point stands as the next point's origin - the line
                           tool's first point, the rectangle's first corner, the last point of a
                           circle or arc - the next point reads `Dist`/`θ` (`!`), `ΔY`/`ΔZ` (`@`) or
                           `Y`/`Z` (`#`) from it (`LineFields`, `set_vector_mode`/`fields_mode`/
                           `reading`), while `Auto` keeps the aim geometry's layouts; the first
                           point, the point tool, the circle's `Radius` step and the arc's `Angle`
                           step keep their own fields, and `!`/`@`/`#` queue `input <mode>` from the
                           armed tool too; every line is one
                           `section line …` command, `Esc` drops the
                           line in hand (`cancel_line` via `escape_tool`); the right-click menu
                           (`section_menu`, the gizmo's context-menu style) offers `Move` ->
                           `section move` and `Delete` -> `delete` while something is picked, and
                           `Close contour` -> `section close` while nothing is; below a separator
                           every shape carries `Save section` -> `section save` and `Save to
                           library` -> `section user save` (SectionMenuState::savable =
                           `draft.loops().is_ok()`, both disabled otherwise), then another
                           separator and `Center on CoG` ->
                           `section center cog` (disabled while no closed contour encloses an
                           area) and `Zoom All` -> `section zoom all` (disabled on an empty draft) -
                           a double click of the middle mouse button on the canvas
                           (`middle_double_click_zooms`: `Response::double_clicked_by(Middle)`,
                           inert on an empty draft, on the gizmo and as the menu-dismissing click)
                           queues the same line;
                           the camera fit is `section_view`'s `draft_bounds`/`View2d::fit_to`/
                           `SectionView::zoom_all` -> `ZoomAll` (`Fitted { focus, zoom }`, `Empty`,
                           `NoPane`: the box of points, edges - arc extrema - and circles in mm,
                           centred in the pane's `PaneSlot::At(rect)` with `FIT_MARGIN` 8 % a
                           side, roll kept, zoom clamped, `FIT_MIN_EXTENT` 10 mm);
                           the menu's `Radius` item (over a circle, a circle's centre or an
                           arc edge - a fillet or a circle segment, `radius_target_at`) queues
                           `section radius circle|line <id>`; its open flag gates the pointer and
                           `Esc` (`menu_open`, with `menu_radius` keeping the target the opening
                           click landed on) - and the pointer gate also honours a chrome menu:
                           `menu_was_open = pointer_owned_by_menu(*menu_open, capture.menu_open())`
                           (the `Geometry` frame's method menus); the
                           **radius edit** (`radius: Option<RadiusEdit>`, armed by `arm_radius`,
                           `radius_anchor` = the circle's centre or the fillet's corner): the
                           crosshair shows one `Radius` field (`Fields::Radius`, live from the
                           anchor), `Enter`/`,`/`Tab`/click queues `section radius circle|line
                           <id> <radius>`, `paint_radius_ghost` previews the curve,
                           `escape_command` (`section radius off`) is what `Esc` queues, the
                           status bar reads `Editing Radius`, `refresh_outline` drops the edit and
                           `set_radius` applies it (`Effect::SectionRadius`, one undo entry);
                           the **origin pick** (`SectionOrigin`, armed by `arm_modifier(Move|Copy)` and
                           the other modifier gestures - see the modifiers bullet below): the
                           `Select Origin` crosshair with the live `Y`/`Z` fields, node/middle/beam/grid
                           captures and field locks, validated into `SectionMove::grab_origin`; the
                           move's `InputMode` (the session's `InputMode` resource, stamped on every
                           running move) picks `SectionFields` (polar `Dist`/`θ`, relative `ΔY`/`ΔZ`,
                           absolute `Y`/`Z` of the origin - the ortho axis aim keeps its one
                           `Dist`); the `!`/`@`/`#` keys are read from
                           `KeyboardInput` into a `FrameKey` buffer and queue `input polar|relative|
                           absolute`, so the choice outlives the gesture; `fill` is the
                           material the closed loops enclose (`SectionDraft::closed_material`,
                           refreshed by every edit) painted by `paint_fill` under the draft in the
                           user's fill colour/opacity;
                           `report()` is the pure read the `Section Properties` frame uses, and
                           `axes` (armed by `section axes`, cleared by `push_line`/`push_point`/
                           `push_circle`/`move_points`/`center_on_centroid`/`open`) paints
                           `paint_principal_axes` at the centroid along the principal axes;
                           `center_on_centroid()` (`section center cog`): the closed contour's
                           centroid within `CENTRED_TOLERANCE` -> `None`, else the whole draft
                           translated by `-centroid` (`SectionDraft::translate`), fill/mesh
                           refreshed, axes put away, and the offset answered so the dispatcher
                           logs it; `DraftState { draft, mesh }` with `draft_state()` and
                           `restore_draft(&state)` - the undo history's snapshot of the draft:
                           restoring puts the outline, the settings, the fill and the rebuilt
                           mesh back, drops the line in hand, hover, gestures, warning and axes
                           and prunes the pick (`SectionSelection::retain_within`); the **circle
                           tool** (`CircleTool`:
                           `center` = centre then the `Radius` field or a clicked radius aimed
                           with every lock, `diameter` = two points, `3points` = three points;
                           `ghost`/`typed_line`/`place` queue `section circle …` on the last step,
                           `paint_circle_ghost` + picked-point markers follow the crosshair at the
                           ghost opacity, `circle_method`/`set_circle_method`); the **arc tool**
                           (`ArcTool`: `3points` = start, a point on the arc, end, `start-center-end`
                           = start, centre, an end pick projected onto the circle along its ray
                           (counter-clockwise sweep), `start-center-angle` = start, centre, the one
                           `Angle` field in degrees - live counter-clockwise sweep from the start
                           ray to the crosshair, positive CCW / negative CW typed -
                           `ghost`/`typed_sweep`/`place` queue `section arc …` on the last step,
                           the ghost drawn by `paint_arc_ghost`/`arc_ghost_metres` on top of
                           `paint_edge` (which reads **metres**; the tool works in millimetres, so
                           ends and circle scale together - never one unit's ends on the other's
                           circle), pure helpers
                           `arc_through`/`arc_by_center_end`/`arc_by_center_angle` in `draft.rs`,
                           `arc_method`/`set_arc_method`, `push_arc` -> `push_edge(.., Some(arc))`),
                           the line in hand
                           drawn by `line_ghost_stroke` at the beams' ghost opacity, and
                           `remove`/`is_front` (`delete`, `SectionSnapshot::front`); the crosshair, its
                           fields and the capture rings only paint with a tool in hand (`cursor`
                           cleared in selection mode and by `set_tool`), and the move's release
                           queues `section move by` in **mm** (the block's unit, which
                           `section_move_command` takes). Tessellation: `tessellation:
                           Option<Tessellation>` + `mesh_shown` + `mesh_method`; the mesh is
                           **derived from the draft** - `refresh_outline` builds it the moment a
                           closed contour exists (`mesh_from_draft`, sites pruned to the material)
                           and rebuilds it on every outline edit, `None` while nothing is closed;
                           `rebuild_mesh` (leaves `mesh_shown` alone: the density edits),
                           `generate_mesh` (rebuild + show, the `section mesh generate` verb),
                           `set_mesh_size`/`refine_mesh_node`/`add_mesh_node`/`remove_mesh_node`
                           (the command bodies; `spade` stays inside `tessellation.rs`),
                           `DraftState` = the draft alone (the mesh is rebuilt by
                           `restore_draft`), `paint_mesh` under the outline (edges in
                           `mesh_color`, a square marker only on the user's `fixed` nodes), the
                           mesh tool (`SectionTool::Mesh`, `MeshMethod { Refine, Node }`:
                           grid-snapped crosshair, `Refine` snaps to the nearest mesh node and
                           rings it, a click queues `section mesh refine|add node`, armed from
                           the console), `draft_profile` -> `DraftProfile` (geometry, tessellation
                           with detached density, construction: the one payload `save_section` and
                           `section user save` both store), `save_section` (draft -> `Section::
                           new_custom` with its mesh), `source: Option<SectionId>` (the section
                           `open_section` loaded, so `section save` updates it in place; cleared by
                           `open`), `saved: Option<DraftState>` (the draft as the project holds it:
                           set by `open_section` and by `mark_saved()` after a successful
                           `section save`; `None` for a fresh draft), `unsaved()` (the draft
                           differs from `saved`, or - a fresh draft - is not empty; the open
                           cross asks first while true), `close()` (calls `open` with an empty
                           name, then drops the draft and sets `visible = false`, answering the
                           discarded name) and `open_section` (`section edit`: loops -> point/lines/arc
                           edges, a full circle -> `push_circle`, stored mesh + settings restored
                           or - a parametric profile - meshed at once, fill refreshed, opens in
                           selection mode). Local density along objects (`section mesh
                           density`): `SelectingFor::Density` (parks until `Enter` confirms a
                           pick), `DensityEdit { factor: Axis, distance: Option<Axis> }` - the
                           `Factor` field (default `DEFAULT_DENSITY_FACTOR`, drawn as
                           `Fields::Value(t.cursor_factor, ..)`), then the `Distance` field in
                           multiples of the mesh size (default `DEFAULT_DENSITY_DISTANCE`, drawn
                           as `Fields::Value(t.cursor_distance, ..)`): `Enter`/`,`/`Tab`/click
                           take the factor and open the distance, and apply on it -
                           `arm_density_selection`/`arm_density_factor`/`cancel_density`/
                           `densifying`, `densify_selection(factor, distance)` (picked points ->
                           sites, picked lines/arcs and circles -> `Edge`s, `densify`,
                           `rebuild_mesh`; one draft undo entry), `escape_command` -> `section
                           mesh density off`
src/ui/properties.rs       the properties panel: PropertiesPanel (the pane rect, the sheet body rect
                           the open tab hands down, the width a command asked for), the tab strip
                           (`Nodes`, `Beams`, `Groups`, `Sections`, `Materials` - chrome tab
                           colours, a click queues `properties tab …`; the five fit the default 320
                           pt pane) and properties_panel (draws the strip,
                           publishes the body, captures the pointer)
src/ui/sidebar.rs          the tool pane body: icon-only tab strip + content pane, vector glyphs,
                           GeometryFrame/GeometryFrames (the four collapsible frames of the geometry
                           pane, widget-owned), SectionFrame/SectionFrames (the `sections` pane's
                           `Geometry`/`Tessellation`/`Properties` frames, same), `section_tessellation_group`
                           (the `Tessellation` frame: two icon controls, both inert with no
                           mesh - the **mesh eye** (`section_mesh_eye_icon`/
                           `paint_mesh_eye_icon`, lit while `mesh_shown`) queueing `section mesh
                           show toggle`, then the **local-density** tool
                           (`section_mesh_density_icon`/`paint_density_icon`, lit while the
                           gesture is in hand, `SectionMeshPanel::density`) queueing `section
                           mesh density toggle`; the `Size:` field -> `section mesh size` from
                           `SectionMeshDrafts::mesh_size`, `Nodes`/`Triangles`/`Min angle`
                           read-out from SectionMeshPanel - no button builds or drops the mesh),
                           FrameIcon (the two mode icons of
                           the `Nodes` and `Beams` frames; the table icons queue `properties tab
                           nodes|beams` and are lit while that sheet is the open one) with their
                           marker/member size and colour swatches, `sections_frame` (the `Sections`
                           tab: `New Custom` queues `section custom` -> the name dialog;
                           `SECTIONS_HEADER_GAP` (12 pt) between every control on a
                           `horizontal_wrapped` row (the icons drop under
                           the button on a narrow pane, so the row never widens it) three
                           icon-only controls - `section_library_icon` (an up arrow out of a tray
                           -> `section user`, the library dialog, always enabled),
                           `section_save_icon` (a floppy disk -> `section save`) and
                           `section_save_library_icon` (a down arrow into a tray -> `section
                           user save`), painted by `paint_library_icon` / `paint_save_icon` /
                           `paint_save_library_icon`, the two saves enabled only while
                           `PaneData::section_active && PaneData::section_savable`
                           (`SectionView::savable`); the six
                           `section_tool_icon` buttons of `Geometry` queue `section tool
                           point|line|rectangle|circle|arc|fillet`, the construction toggle icon
                           (`section_construction_icon`/`paint_construction_icon`) closes the row
                           queueing `section construction toggle` (lit while the pick is
                           all-construction, `PaneData::section_construction`), the **circle**
                           and the **arc** icons opening the menus of their three methods and
                           the **fillet** icon the menu of the two corners
                           (`section_circle_icon`/`section_arc_icon`/`section_fillet_icon`,
                           `egui::Popup::menu`); **a method menu owns the pointer while it is up**:
                           the icon functions read `popup.is_open()` *before* `show` into
                           `PaneData::menu_open` -> `SidebarPanel::menu_open` (so the frame of the
                           click that closes the menu counts too), `sidebar_panel` publishes it as
                           `UiPointerCapture::capture_menu` and `Modals::ui_owns_keyboard`, and
                           **a click back on the canvas takes the menu's first method**
                           (`click_takes_first_method`: primary click inside `PaneData::section_pane`
                           - the editor pane while it is in front - and outside the menu rect; the
                           click is not chosen on another control, on the icon or on the menu), so
                           the tool starts straight from the view and the canvas places nothing on
                           that click (a hidden bar clears the mirror),
                           a second row holding the eight **modifiers** (`section_modifiers_row`/
                           `section_modifier_button`/`section_modifier_icon` + `paint_section_modifier_icon`,
                           `section_center_icon`/`paint_center_cog_icon`): Move `section move`,
                           Rotate `section rotate`, Delete `section erase`, Center on CoG
                           `section center cog`, Symmetry `section symmetry`, Scale `section scale`,
                           Copy `section copy`, Offset `section offset` - lit while the gesture it
                           arms is in hand (its *select items* step included), the seven enabled as
                           soon as the draft holds one object (`PaneData::section_has_objects`,
                           `SectionView::has_geometry`) and inert on an empty draft, CoG inert
                           without a closed contour - and nothing else: the `Geometry` frame is
                           its two rows of tools, the appearance settings of the draft living in
                           the `Section view` tab of `ui settings`
                           (`section_view_tab`/`sections_commands` in `ui_settings.rs`);
                           `section_properties_group` prints the read-only measurements with
                           `format_grouped` in tabulated label/number cells (`property_table`:
                           two columns when they fit, one column, or stacked), the
                           unclosed-contour warning in `chrome::warning` and the axes icon
                           (`section_axes_icon`/`paint_section_axes_icon`, the first control
                           under the frame title: icon-only, lit while the gizmo is shown)
                           queueing `section axes toggle`; `tab_content` wraps the body in one
                           vertical `ScrollArea` per tab, slider when needed),
                           PaneModes (the
                           SystemParam that
                           keeps the pane inside Bevy's 16-parameter limit), clear_of (the band the
                           console, the properties panel and the gizmo stay clear of); the
                           **`materials` pane** (`MaterialFrame::{Loading, Characteristics}`,
                           `MaterialFrames`, `MaterialDrafts`): the five loading icons
                           (`material library default|user`, `material custom`, `material save`,
                           `material user save` - the two saves inert with no draft; glyphs
                           `paint_load_default_icon`, `paint_library_icon`,
                           `paint_new_material_icon`, `paint_save_icon`,
                           `paint_save_library_icon`) and the characteristics fields (name and
                           standard `TextEdit`s, nine `DragValue`s in `MaterialField::unit()`,
                           one `material set|name|standard` line per edit); `PaneData::material`
                           borrows the draft (`Option<&Material>`, no clone per frame);
                           `reveal_loaded_material` compares `MaterialView::opened()` with
                           `SidebarPanel::material_seen` and **opens the `Material
                           Characteristics` frame** for a just-loaded material (once: the user
                           may collapse it again until the next one)
src/ui/material_view.rs    the material the `Materials` tab edits: `MaterialView` (Resource:
                           `draft: Option<MaterialDraft { material, source: Option<MaterialId>,
                           saved: Material }>` + `pending: Option<Effect>` + `opened: u64`) -
                           `open_new` (`New Material`, blank), `open_existing` (a project record),
                           `load` (a library entry) - the three bump `opened()`, the count the
                           pane's `reveal_loaded_material` watches - `set_field|set_name|set_standard`,
                           `mark_saved`, `unsaved()` (draft != saved),
                           `hold`/`take_pending`/`drop_pending`, `drop_draft`, `close` (file
                           new|open)
src/ui/material_library_dialog.rs  the **Material library** dialog (`material library
                           [default|user]`): a spreadsheet-like table of
                           `DefaultMaterials::records()`/`UserMaterials::records()` - one column
                           per characteristic (name, standard, the 9 fields with symbol+unit,
                           fy then fu first, `MaterialField::ALL` order,
                           `x` on the user library), a per-column **filter** `TextEdit` row
                           (contains, case-insensitive: `visible_rows`), a **sortable header**
                           (`toggled_sort`, `▲`/`▼`; numeric columns by value), hover band; a
                           **row click queues `material add default|user "<name>"`** (the entry
                           becomes a project record at once) and closes the dialog, `x` queues
                           `material user delete "<name>"`; `open()` resets filters/sort/hover;
                           width from `dialog_width(view_width)`
src/ui/material_unsaved_dialog.rs  the **Unsaved material** prompt (the dispatcher holds a
                           leaving effect back and opens it): `Save`/`Discard`/`Cancel` queue
                           `material unsaved save|discard|cancel`
src/ui/material_table.rs   the `Materials` sheet of the properties panel: six columns in this
                           order - name, standard, fy (MPa), fu (MPa), rho (kg/m3, the Greek
                           symbol) and E (GPa) - plus `x`; no id column; `short_symbol` (also
                           used by the library dialog headers) prints `ρ` for the density; the
                           row under the pointer lights (`set_hovered`, one pass of lag), a
                           click queues `material edit <id>` (opens the `Materials` tab of the
                           tool sidedock), `x` queues `material delete <id>`
src/ui/modal_drag.rs       title-bar dragging shared by the modals (placement/follow, modal_area,
                           drag_handle_id, drag_title) + modal_frame (the shared dialog frame)
src/ui/move_block.rs       the move block: two stages. The **origin pick** (`Select Origin`): the
                           crosshair on the aimed point with the live `X`/`Y`/`Z` fields, typable and
                           lockable (`Axis`/`Stroke`/`stroke_of` shared with the creation crosshair), the
                           locked fields published as `AimConstraint`, and the validated point handed to
                           `MoveTool::begin_origin`. Then the **move**: the crosshair on the point the
                           clicked node would take and the fields beside it - `Move` with `Dist`+`θ`
                           (free plane), `ΔX`/`ΔY`/`ΔZ` (a capture) or one `+ΔX`/`-ΔY`/… field (ortho) -
                           live and typable, publishing the displacement they describe into
                           `MoveTool::delta` and queueing one `model node move by <dx> <dy> <dz>` on
                           `Enter`, a click or `,`/`Tab` on the last field; the session's `InputMode`
                           (`MoveFields`: `Auto` follows the aim, polar `Dist`/`θ`, relative
                           `ΔX/ΔY/ΔZ`, absolute `X/Y/Z` of the origin) seeds every gesture and
                           `!`/`@`/`#` queue `input polar|relative|absolute` through the command bus,
                           so the choice sticks across gestures and tools
src/ui/beam_orientation_dialog.rs `Orientation…`: the modal that turns the selected beams to a typed
                           angle - one `model beam orientation` per beam the angle really turns
src/ui/native_file_dialog.rs `File ▸ Open… / Save / Save as…`, `File ▸ Import…` / `File ▸ Export…`
                           and the settings dialogs of `settings load|save as`: the **operating
                           system's** file dialog (`rfd` - IFileDialog / NSOpenPanel / XDG Desktop
                           Portal) - the `*.rfea` project filter, DXF and DWG filters (or `*.toml`
                           in the settings folder), the extension decides the format (no extension
                           on export -> `.dxf`, or the chosen format's; on a project -> `.rfea`),
                           the OS keeps the folder; it queues `file open "<file>"` /
                           `file save as "<file>"` (project, default name `project.rfea`), the
                           prompt's `SavePending` mode answering `file unsaved cancel` when its
                           dialog is dismissed, `file
                           import "<file>"` / `file export "<file>" <release>` / `settings load|save
                           as "<file>"` and never touches the disk. An export the menu chose gets
                           one filter named with the release (`DWG 2013 (*.dwg)`) and a
                           `drawing.dwg` default. Synchronous on the main thread, like every native
                           modal; `import_command` / `export_command` / `project_command` /
                           `settings_file_command` and the extension defaults are pure and tested
src/ui/selection_menu.rs   the selection context menu: right-clicking the 3D view while something is
                           selected - three shapes (nodes: `Move`/`Delete`; beams:
                           `Move`/`Delete`/`Orientation…`; mixed: `Move`/`Delete`) whose items only
                           queue commands; SelectionMenu (where it is open), drawn with the
                           contextual-menu look
src/ui/ui_settings.rs      `ui settings` dialog: nine tabs (`Colors`, `Fonts`, `Language`, `View control`,
                           `Gizmo`, `Context menu`, `Grid`, `Crosshair`, `Section view`), live
                           preview (draughts copied into the resources, `SectionDisplay` included),
                           per-tab cancel snapshot, title-bar move (UiSettingsDialog::offset); the
                           navigation table row and the gizmo preview are the selectors (no listbox,
                           no corner picker); `section_view_tab` holds the section editor's
                           appearance (seven `chrome::section` groups: `Point`, `Line`,
                           `Construction`, `Ring`, `Fill`, `Mesh`, `Handle`) and `OK` sends
                           `sections_commands` (fourteen `sections …` lines)
src/ui/units_dialog.rs     `Settings ▸ Units…` dialog: project length/angle/force units (UnitsDialog,
                           draggable via modal_drag; OK queues the `units …` lines)
src/ui/unsaved_dialog.rs   the **"Unsaved changes"** modal: heading, the warning sentence
                           ("You have unsaved changes. What would you like to do before
                           leaving?", translated) and `Save` / `Discard` / `Cancel`, each
                           queueing `file unsaved save|discard|cancel`; `Esc` and a backdrop
                           click are Cancel. The open flag is dispatcher-driven (it opens the
                           prompt with the action `ProjectState::pending` holds back), the widget
                           closes it when it queues the answer
src/ui/shortcuts_dialog.rs `Help ▸ Keyboard Shortcuts…` dialog: one row per shortcut action -
                           Action / Keys / Default / Commands - whose `Keys` cell captures the next
                           key press into a widget-owned draft; OK queues one `shortcut set` /
                           `shortcut reset` per changed row (changed_commands)
src/ui/help.rs             Command Reference modal (draws COMMAND_REFERENCE)
src/ui/gizmo.rs            orientation gizmo overlay + context-menu style; `DrawnAxis` (one axis
                           and the screen offset of its positive end), `paint_gizmo` (the balls,
                           spokes and disc - the one painter of the 3D overlay and of the section
                           editor's plane), `gizmo_hit`, `gizmo_rect` (`gizmo corner`/`size`),
                           `camera_axes` (the world axes the 3D camera projects) and
                           `DrawnAxis::on_plane` (the section plane's Y/Z); PanelBands::view_area
                           (the band the 3D view keeps, shared with the selection overlay)
src/ui/fonts.rs            apply_font_size: derives egui text styles from FontSettings
src/shortcut/mod.rs        ShortcutPlugin: the per-keystroke system (the chord the keyboard stands on
                           -> the typed action -> its `&'static` command lines queued as
                           CommandRequest, before dispatch_commands) + the startup report of the
                           user file's status
src/shortcut/action.rs     ShortcutAction (id, commands, default chord - one variant per action) and
                           ShortcutBindings (one chord per action in a fixed array, `with` refusing a
                           chord another action holds, `action_for` = the whole key lookup)
src/shortcut/chord.rs      ShortcutChord (KeyCode + Ctrl/Shift/Alt, `Copy`/`Ord`), the key-name
                           table both ways, `parse`/`to_text`, `pressed` (first just-pressed named
                           non-modifier key with the held modifiers)
src/shortcut/file.rs       ShortcutStore: the user file `shortcuts.toml` (load once / save on change,
                           unknown action, unreadable chord and a taken key skipped with one line),
                           `parse`/`to_text`, and the test that keeps `res/shortcuts/default.toml`
                           equal to the actions in code
src/i18n/mod.rs            Language + include!(translations.rs): compile-time strings only
src/viewport/mod.rs        ViewportPlugin: Z-up scene (camera + **studio light**), the WindowClear
                           `Camera2d` that paints the window behind the tiled workspace, the
                           EguiHost `Camera2d` that owns the egui context (rendered after the 3D
                           view), plugin chain, camera system order, `BeamVisibility` resource
                           init, re-exports `BeamPart`/`BeamVisibility`; the **studio light**:
                           `KeyLight` is a *child of the `ViewportCamera`* entity with the fixed
                           camera-space rotation `studio_light_transform()` (`looking_to` along
                           `STUDIO_LIGHT_DIRECTION` - from the upper left of the view, in front
                           of the viewer, so it follows the view like a CAD viewport's light), and
                           `GlobalAmbientLight` is raised to `AMBIENT_BRIGHTNESS` (2600 cd/m2, ~35 %
                           of the 10 000 lux key - Bevy's 80 would leave the dark side black)
src/viewport/orbit.rs      OrbitCamera, ViewAxis, ViewProjection, ViewTransition, drag_gesture,
                           `view_drag`/`ViewDrag` (the one chord table every view asks - the 3D
                           camera and the section editor's 2D canvas); `ViewAxis` and its
                           `opposite`/`label`/`direction`, `ViewTransition` (the flight a
                           `view axis` line starts);
                           project/project_radius (world -> screen points, from the pose itself)
src/viewport/background.rs BackgroundPlugin: fullscreen-triangle gradient
src/viewport/grid.rs       GridPlugin: infinite ground grid (GridUniform, GridMaterial)
src/viewport/nodes.rs      NodeMarkersPlugin: the scene derived from the Model (one unlit sphere per
                           node in the one `NodeDisplay` colour, rebuilt on change); each marker
                           carries the `NodeId` it stands for, so the graphical move can hide it while
                           the ghost stands in its place
src/viewport/beams.rs      BeamMarkersPlugin: the scene derived from the Model - a beam in up to **two
                           drawings**, each with an eye in the `Beams` sheet (`BeamVisibility`): its
                           **line** (one unlit cylinder between the positions of its two nodes, unit
                           glyph scaled to `BeamDisplay`) and its **profile** - `profiles_for` +
                           `profile_frame` + `profile_transform`: the section of its group, extruded
                           along the member, its origin on the start node, its frame the member's own
                           (`x` axis, `y` `reference_axis`, `z = x × y`, where the section's **Z**
                           stands), scaled to the length - when the group names one; both painted in
                           the colour of **its group** (`group_colour`, alpha included, the one answer
                           the ghosts share) and rebuilt on a change of model, display or eyes; each
                           entity carries the `BeamId` (`BeamMember`), for the same reason.
                           `BeamMaterials` keeps **two caches per colour** - `line` (flat, `unlit`)
                           and `profile` (`member_material(colour, false)`: matte, `metallic 0`,
                           `roughness 1`, `reflectance 0`), so the extruded shape is shaded by the
                           studio light while the line stays flat
src/viewport/profiles.rs   the extruded section of a beam's group: `Extrusion::of(&Profile)` - the
                           side walls of every ring (`(0, dz, −dy)` normals: an outline CCW, a hole
                           CW, so the bore faces its void) and a cap at each end (the cap mesh faces
                           `+x`, the near one is reversed), flat normals, **one metre long** along the
                           member's local `x` (the entity's `x` scale is the member's length);
                           `ProfileMeshes` = the `SectionId -> Handle<Mesh>` cache, cleared with a
                           model change
src/viewport/visibility.rs `BeamPart { Line, Profile }` and `BeamVisibility` (Resource): the beams
                           whose line / profile the user hid (`hidden_lines` / `hidden_profiles`
                           sets, `shown`/`set`, `retain_existing` pruned with the selection) - **view**
                           state: written only by `Effect::BeamShown`, never undoable, never in the
                           project document
src/viewport/move_tool.rs  MoveToolPlugin: the graphical move - the grab a press on a node **of the
                           selection** (`MoveTool::grab`), on a selected **member, by its middle**
                           (`MoveTool::grab_beam`), or the **origin pick** (`arm_origin` ->
                           `MoveOrigin`/`OriginCapture`, `begin_origin` with `MovePivot::Selection`)
                           writes (`MoveGrab`: the `MovePivot` - the node, the member or the selection,
                           origin, the
                           point the pointer gives, the picked ortho axis, the `MoveCapture` - a node or
                           a member's middle - and the mode, plus `fresh` for the press that started it),
                           `aim_move` (origin pick: node/middle/beam capture -> the locked `AimConstraint`
                           or free ground plane/grid, `aim_origin`; move: node/middle capture -> the ortho
                           axis -> the horizontal plane through the grabbed point, the axis picked every
                           frame so a capture that ends leaves the move on it, with the moved set and
                           their members excluded from the captures), the `MoveMode`/`Kind`/`Live`
                           vocabulary the block reads, the
                           ghost (a translucent marker per moved node - the selected ones and both ends
                           of every selected beam, `Selection::moved_nodes` - and a member per attached
                           or picked beam, in the colour of **its group**, spawned on its place,
                           rebuilt on a selection, model or display change, moved by
                           `MoveTool::delta`, in `nodes|beams ghost opacity`; `GhostAssets` holds the
                           two meshes and an RGBA-keyed material palette, so a group recolour repaints
                           the members of that group) and the **handle of the
                           member in hand** (`MoveTool::handle_point`: the middle of the ghost member,
                           drawn by `crate::ui::selection_overlay` as the node snapping's hover ring,
                           only for a `MovePivot::Beam`)
src/viewport/node_tool.rs  NodeToolPlugin: the node tool - ground-plane picking, grid snapping, the
                           `snap middle` capture of a member's midpoint (`middle_under_pointer` ->
                           `NodeTool::middle`, the point the next click would use while it is captured),
                           ghost preview, `AimConstraint` (what the creation crosshair has locked: the ground
                           plane, a vertical plane, a vertical line, the point, or one world axis through
                           a member's first end - the ortho lock) and `aim_point`, which cuts the
                           pointer's ray with it; `AxisDirection` (the six axis directions the ortho lock
                           picks: `+X`/`-X`/… , unit vector, label, offset, `towards` - the pick itself,
                           over any list of axes, so the section editor picks its two) and `pick_axis`,
                           which projects the three axes at the first end and takes the
                           line the pointer runs along, **in screen space** - plus the aim it publishes
                           in `NodeTool::cursor` (ground_point, snap_point and scale_of are shared with the
                           beam tool). It creates nothing: the creation crosshair queues the
                           `model node add` line
src/viewport/beam_tool.rs  BeamToolPlugin: the beam tool - the end under the pointer (a node captured by
                           `snap node`, at its exact position, the middle of a member captured by
                           `snap middle`, or the point `aim_point` gives), kept in `BeamTool` as `cursor`
                           (the live aim the creation crosshair reads), `snap` (the captured node the
                           overlay rings) and `middle` (the captured midpoint the overlay marks with its
                           triangle), the magnet that moves the OS cursor onto whichever capture - off
                           while the crosshair has an axis locked - and the
                           translucent `BeamGhost` cylinder that previews the member being drawn
                           (BeamTool::ghost -> ghost_transform, in the beam colour and thickness). It
                           creates nothing: the crosshair queues `model beam add`
src/viewport/selection.rs  NodeSelectPlugin: the select tool (the mode of "no tool armed") -
                           screen-space node and beam picking, the latched hover, the
                           `select node|beam` lines a click queues (a click on the **empty view**
                           arms `selection_window` instead) - a click on a node
                           **of the selection** starts the graphical move instead (`MoveTool::grab`),
                           and one on a selected **member** grabs it by its middle
                           (`MoveTool::grab_beam`) - the `snap_node` picker of the beam tool,
                           `snap_beam_middle` (the midpoint
                           capture of `snap middle`) and `snap_beam` (the point-along-a-member capture
                           of `snap beam`, recovered projectively so it sits under the pointer), each
                           with an `…_excluding` form the move uses to skip what travels with it;
                           Selection (the two selected sets, the two hovered ids, the Focus the
                           open sheet follows, and `moved_nodes` - the selected nodes plus both ends
                           of every selected member, the one set the gesture, the ghost and
                           `model node move by` all translate)
src/viewport/selection_window.rs  SelectionWindowPlugin: the selection window a press on the empty view
                           draws - click-then-move arms a dashed rectangle that follows the pointer
                           (moving left = crossing/green, any part inside; right = enclosing/blue,
                           wholly inside), press-and-drag draws a green lasso; the preview ids are
                           recomputed in screen space and highlighted live, the validating click (or
                           the release) queues the canonical `select …` line (`… add` with `Shift`,
                           `select clear` for an empty box), `Esc` or an armed tool cancels it; the
                           colours and fill live in `SelectionWindowDisplay` (`[selection-window]`)
build.rs                   $OUT_DIR/translations.rs from res/i18n/*.toml + Windows exe resources
```

Planned, no files yet: materials, supports, loads and joints (the rest of `model/` - their
**reserved tables** already travel in the project document), the rest of the section catalogue
(the remaining parametric families, variable sections, the library, the 2D editor and the
drawing import - see `docs/sections.md`), `solver/` assembly + solve + post-processing
(`[results]` is reserved the same way) and the `plugin/` script/module host.
`file new` is not implemented: a session starts with the empty model and `file open` replaces
it; `docs/project-file.md` documents the document format.

`docs/` is the user-facing reference; `commands.md` is the authoritative command list and is
embedded in the binary as `COMMAND_REFERENCE` (compared with the registry by a test).

## Core patterns

- **Plugin composition (Bevy)**: every subsystem exposes `fn plugin(app: &mut App)`.
  `main.rs` only composes plugins. Subsystems never reach into each other's internals;
  they communicate through resources and events.
- **Command bus is the spine**: every user action is a command line. Widgets and the console
  prompt both send a `CommandRequest` (`Message`) into `src/command`; `dispatch_commands` runs it
  and is the *only* place that writes resources, through `Effect` values
  (`Colors`, `Fonts`, `Language`, `Navigation`, `Gizmo`, `Menu`, `Grid`, `Snap`, `Tool`, `Units`,
  `Cursor`, `Nodes`, `Beams`,
  `Model { edit, label }`, `Undo`, `Redo`,
  `Projection`,
  `ViewAxis`, `Console`, `Sidebar`, `OpenUiSettingsDialog`, `OpenUnitsDialog`, `OpenHelpDialog`,
  `OpenShortcutsDialog`, `Shortcuts(ShortcutBindings)`,
  `OpenSectionDialog`,
  `FocusConsole`,
  `ClearLog`, `ResetCamera`, `SaveSettings`, `SaveSettingsAs(Option<PathBuf>)`,
  `LoadSettings(Option<PathBuf>)`, `OpenProject(Option<PathBuf>)`,
  `SaveProject(ProjectSaveRequest { path, mode })`, `NewProject`, `ClearRecent`,
  `SaveUnsaved`, `DiscardUnsaved`, `CancelUnsaved`, `Exit`).
  The resources it writes are grouped in the `CommandTargets` `SystemParam`, so the write sites stay
  in one auditable place. Consequences to preserve:
  - command handlers are plain functions over
    `CommandContext { colors, console, sidebar, fonts, language, navigation, gizmo, menu, grid,
    snap, units, projection, settings: SettingsPaths { folder, current, defaults }, registry }` and
    return `CommandOutcome { lines, effects }` - no `Res`/`ResMut`, no I/O, fully unit-testable;
  - `Effect` is **not `Copy`** (it carries paths); the test helpers take the single effect out of
    the vector instead of indexing it;
  - errors are data (`CommandError`: unknown/usage/invalid value/parse/unavailable) and are printed
    as log lines, never as panics;
  - GUI widgets emit the same strings the user can type, and `color_commands()`/`font_commands()`/
    `language_command()`/`navigation_command()`/`gizmo_commands()`/`menu_commands()`/`grid_commands()`/
    `projection_command()` produce the
    canonical lines that both the log and the UI settings dialog use;
  - the visible `CommandLog` is therefore an honest record; keep it that way when adding verbs.
- **Command-first workflow (STRICT, `.clinerules/40-command-first.md`)**: implement the action as a
  command *first*, bind the GUI *second*:
  1. `CommandSpec` + handler in `src/command/builtin.rs` (+ tests: happy path, bad arguments,
     unknown sub-command, effect payload);
  2. new `Effect` variants handled in `dispatch_commands`; the owning subsystem consumes the request
     through its own resource/`Message` (never let `src/command` poke another module);
  3. **update `docs/commands.md`** (usage, arguments, GUI binding) - `registry.rs` compares the doc's
     per-verb headings with `CommandRegistry`, and the same file is embedded as `COMMAND_REFERENCE`;
  4. only then bind the GUI control: it writes `CommandRequest::new("…")` and nothing else.
  Direct writes are limited to widget-owned transients (dialog draft/preview, prompt buffer/history/
  focus, hover flags) and continuous gestures (console resize drag, gizmo orbit drag).
- **Undo/redo is for changes (the model and the section draft), never for the view (STRICT,
  `projectbrief.md`)**: the history exists so a user can take back a *change to the geometry* - a
  node, member, material, section, support or load created/moved/edited/deleted from a `model …`
  command or a viewport gesture, **and** a step of the transient custom-section draft (a line,
  point, circle, fillet/chamfer, close, move, `delete`, `section center cog`, and the draft's mesh
  size and density edits - the tessellation itself is derived, so `section mesh generate` records
  nothing). The scene and the canvas are derived from the model and the
  draft, so one change is one stack entry and the redraw follows it. **Never recorded**: the camera
  (`view axis|reset|navigation`), the projection, the grid display
  (`grid show|hide|scale|subdivision|fade|color`), the orientation gizmo, the chrome (colours, fonts,
  language, menu look), the console and tool sidedock layout, the dialogs and their pickers, the
  settings files, `quit`, and in the section editor the selection (`section select …`), the tool in
  hand (`section tool …`), `section axes` and `section mesh show` - and `undo` / `redo` themselves.
  Reverting those would fight the user's own hands (dragging the console edge is not a change to
  the document) and a dragged slider would need one entry per frame. **Implemented** in
  `src/command/history.rs`: `History` owns the two stacks of `HistoryEntry { label, change }` where
  `RecordedChange` is a `ModelEdit` or a `Draft { before, after }` pair of `DraftState`s
  (`{ draft: SectionDraft }` - the fill and the mesh are derived and deterministic, so
  `SectionView::restore_draft` rebuilds both instead of the stacks storing them); `CommandSpec::scope`
  (`View`/`Model`) declares which verbs may change the model - `run_line` refuses an
  `Effect::Model` from a `View` verb - and `dispatch_commands` applies `Effect::Model { edit,
  label }` through `Model::apply`, records the same edit (dropping the redo side), runs every
  draft-mutating effect through `record_draft_change` (label = `printed_label`, the last output
  line the handler wrote; a snapshot pair that did not change records nothing) and prints
  `undid <label>` / `redid <label>` for `Effect::Undo` / `Effect::Redo`. `apply_undo`/`apply_redo`
  answer `Undone::{Nothing, Model, Draft}`: a model undo marks the document dirty and prunes the
  3D selection, a draft undo restores the snapshot (`restore_draft`: draft, fill and mesh, pick
  pruned by `SectionSelection::retain_within`, gestures/hover/axes dropped, view flags kept) and
  only requests a redraw. The stacks are capped (200), an undo applies its exact inverse (or the
  recorded state) instead of reconstructing by hand, and opening another draft calls
  `History::forget_draft` (the discarded draft's edits leave both stacks; model entries stay).
  **Opening a project document clears both stacks** (`History::clear`): a change of the previous
  model could not be undone against the new one, so the history starts empty at a file boundary.
  `undo` and `redo` are bound to `Edit ▸ Undo|Redo` (`src/ui/app_bar.rs`) and stay `Scope::View`:
  a history verb never records itself.
- **The project document is the whole session in one versioned file (STRICT, `docs/project-file.md`)**:
  `file open|save|save as` (`src/io/project.rs`, effects `OpenProject`/`SaveProject`) read and write
  a TOML `.rfea` file holding the groups, nodes and beams, the current group, the project units,
  the grid's project-level fields and the **reserved** sections of the features to come. Rules:
  - `version` (currently `1`) is the first key; a **newer** file is refused, never guessed at, and
    an open that fails changes nothing. `#[serde(default)]` on every other field is what makes a
    future key safe: an older file simply lacks it.
  - the reserved sections (`sections`, `materials`, `supports`, `loads`, `load-combos`, `joints`,
    `results`) are `toml::Value`, not typed records: this build carries them through, so a solver
    build's results survive an open/save here (`ProjectState::reserved`).
  - the document holds **project** state only - units and the grid's visibility/cell/subdivision
    (the fade and greys stay in `current.toml`), never view state or user settings.
  - the model is built through `Model::from_parts`, which runs the same rules `Model::apply`
    enforces; conversion and validation errors are `ProjectError` values, printed as
    `nothing opened: …` / `project not saved: …`.
  - opening replaces `Model`, units and grid, clears the selection and the history, and attaches
    `ProjectState` to the file; saving writes the current path (or a typed/dialogued one) with
    `persist::write_text`, the atomic `.tmp` + rename. A dirty flag and the held-back action are
    what the "Unsaved changes" prompt is built on (next bullets).
  - the last **seven** documents a user opened or saved are remembered in `current.toml`
    (`RecentProjects`, `recent = ["…"]`, newest first, absolute, no duplicate) - **user** state,
    never part of the document. `File ▸ Open recents` and `file recent [list|clear]` read it;
    the dispatcher records a path only after an open or save really succeeded, so a refused
    document does not enter the list.
  - `ProjectState.dirty` is set by the dispatcher when the model changes (a `Model` effect that
    applied, an import, an undo/redo) **or** a project value the document stores changes (units,
    the grid's visible/scale/subdivision, the current group), and cleared by `file open`,
    `file save` and `file new`. `file new` resets the model, units, the grid's project fields,
    the current group, the history, the selection and the session's file, keeping only the
    user's own settings; it also **closes the custom-section editor** (`close_section_editor`:
    the draft is not part of any project, the pane hides as `SectionView::visible` goes down,
    the console names the draft it dropped) so a new drawing starts with no editor open.
    `open_project_document` closes the editor the same way once the document loaded: the draft's
    `source` id names a section of the old model, so a `section save` from it could otherwise
    update a section of the newly opened project. Every `[[sections]]` record of the document is
    the project's own copy - a library `section user add` builds a fresh `Section` through
    `SectionFile::restore_section` under a new id, the library folder is never needed to open a
    project and is never written by saving/editing one. Pinned by
    `every_section_in_the_list_is_saved_in_the_project_and_comes_back_editable`
    (`targets_world()` + `SystemState<CommandTargets>` + `ConfigStore::in_memory()`),
    `every_section_source_round_trips_in_one_document` and
    `a_section_read_back_from_a_project_document_opens_editable`.
  - a `file new` / `file open` while dirty is **held back** (`ProjectState.pending:
    PendingProjectAction`, effect `NewProject` / `OpenProject`) and the dispatcher opens the
    `ui::unsaved_dialog` prompt: its buttons queue `file unsaved save|discard|cancel`, so the
    answer is a command. Save writes first (asking for a name through
    `ProjectDialogMode::SavePending` when the session has none) and the dispatcher performs the
    pending action after the write; Discard performs it at once; Cancel drops it. A save the
    prompt did not start never consumes a pending action, and a dismissed `SavePending` dialog
    queues `file unsaved cancel`.
- **UI pointer capture**: `Context::is_pointer_over_egui()` cannot see background-layer panels, so
  the egui panels publish their own hit test into `app::input::UiPointerCapture` each frame
  (`reset` first, panels OR-in their hover) and the camera ignores captured pointers plus
  `bevy_egui::input::EguiWantsInput::wants_pointer_input()` (covers the resize band, which
  straddles the panel edge). New panels must publish their rect the same way; the modals do it
  through `capture_modal_pointer` (`src/ui/mod.rs`), which captures while any dialog is open, so
  the camera also ignores the frame a dialog appears. **A tile separator is the one band that lies
  *inside* the 3D pane's rectangle** (its grab band straddles the pane edge), so `tiles_panel`
  claims the pointer whenever `TilesBehavior::resize_stroke` reports a separator hovered or dragged
  (`pointer_is_captured`) - without that case a press on the tool sidedock's edge armed the
  selection window and the dock was resized under a lasso.
- **Domain model is the single source of truth** (`src/model/`): the model lives in one resource
  (`Model`); the render scene is *derived* from it (`src/viewport/nodes.rs`, `run_if(resource_changed
  ::<Model>)`). Never treat ECS transforms as authoritative geometry - rebuild the derived scene on
  model-change events. The rules that keep it honest:
  - every change is a `ModelEdit` applied by `Model::apply` (the only mutation), and every variant
    carries the whole record it touches, so `inverted()` is exact and the undo history never
    reconstructs state;
  - ids are attributed by the model (`next_id`), **start at 1 and are never reused**: an undone
    addition leaves its number unused for good, and a replayed one keeps the id it was created with
    (`next_id = max(next_id, id + 1)`), so a future member/support can never point at a recycled node;
  - coordinates are SI **metres in `f64`** (`DVec3`, the solver's precision); the project unit is
    applied only at the boundaries, which is what `src/model/units.rs` is for - the command line, the
    node tool's queued line and the tool pane all convert through it, never by hand;
  - the node marker is a **unit** unlit sphere scaled to `NodeDisplay` (`nodes size`, a 2.5 cm diameter
    by default) and painted in its **one** colour (`nodes color`, soft red `#E15555` by default), rebuilt
    wholesale per change with the mesh and the material cached, and `NotShadowCaster`; a size of `0`
    scales the marker to nothing, which is how the user hides them. The derived
    scene is cheap because a change is rare, never because it is amortized over frames; the hover and
    selection highlights are **filled rings around the marker**, painted by `selection_overlay` (sand
    gold `#FAC882`, 4 points over the marker diameter; near-white `#FAFAFA`, 6 points; both settings), so
    the node stays visible inside them;
  - **a member is painted by its group** (`src/model/group.rs`): a group is a record with a unique
    user-defined name and a colour (`[u8; 3]` in the model, so the domain stays free of the GUI
    library), every beam names one, and the model refuses a beam whose group it does not hold. A fresh
    model holds one group, `Default` (id 1, RGB 250/250/250); a new member joins the **current**
    group (`model group current`, `Model::set_current_group` - project state written by
    `Effect::CurrentGroup`, never recorded on the history), and removing the current group falls back
    to `default_group` (the lowest id). The **last group can never be removed**, and one that still
    holds members is refused too - so no member is ever left without a colour. `model group
    add|rename` makes a taken name unique by appending a number (`Walls`, `Walls 2`, …) *in the
    command*, so a typed line and the `+` row of the group table behave alike, and the model's own
    `GroupNameTaken` check is the safety net. The one colour conversion (`group_colour` in
    `viewport/beams.rs`) is what the scene, the two ghosts and the crosshair's preview line all
    promise, and there is no user beam colour any more: `BeamDisplay` carries the thickness and the
    highlights only. A member whose **group names a section** is drawn in a second part as well -
    that section extruded along it (`viewport/profiles.rs`), the same group colour and alpha, its
    section Z on the member's local `z = x × y` so it turns with the ends and the orientation -
    and **shaded**: matte PBR under the view-fixed studio light (`viewport/mod.rs`), so the faces
    of the extrusion read in 3D, while the line stays flat and unlit. Each part has its own eye in
    the `Beams` sheet (`model beam line|profile`, `BeamVisibility`, session-only view state:
    `file save` never writes it and `undo` never touches it);
  - **a gesture is one command**: the node table keeps a `NodeDraft` per row and commits with
    `model node move` when the drag or the typed edit ends, and the node tool
    queues one `model node add` per click (press and release on the same spot), so one user action is
    one log line and one undo entry. `NodeDraft::source` is the **model state the row was taken from**,
    never "what the row now shows": the refresh follows the model only when the row is *clean* (it
    equals the model) and the model has moved on, and when the row equals the model it adopts it as the
    new source. A row that holds an edit of its own - the drag being typed, or a command still on its
    way to the dispatcher - is left alone, which is what makes a typed value survive the next frame and
    how an undo or a second command still reaches the row. A committed gesture that changed nothing is
    dropped: picking a cell or moving the focus is not a command. The beam table carries a `BeamDraft`
    per row the same way - its committed orientation is a `model beam orientation` line per member it
    really turns, and when the edited row is part of a **multiple selection** every selected beam takes
    the typed angle (a member already at it gets no line), so typing on any selected row turns them all.
  - the **node tool** (`src/viewport/node_tool.rs`) owns no behaviour: it turns the pointer into a
    point of the `z = 0` plane with `Camera::viewport_to_world` + a ray/plane intersection (a grazing
    view has no answer and places nothing), snaps it to `GridSettings::scale` when `SnapSettings::grid`
    is on, shows the point with a ghost marker at the transparency `nodes ghost opacity` sets
    (`NodeDisplay::ghost_alpha`), and queues the `model node add` line the user could have typed. It
    ignores a captured pointer (`UiPointerCapture`) and a dragged pointer.
  - the **beam tool** (`src/viewport/beam_tool.rs`) has two layers of snapping, and they answer two
    different questions: `SnapSettings::grid` rounds the *ground point* the pointer falls on (shared
    with the node tool: `ground_point`/`snap_point`/`scale_of`), while `SnapSettings::node` makes
    `selection::snap_node` capture an existing **node** whose marker lies within `snap.node_radius()`
    points of the pointer - so a member ends exactly on a node instead of creating a twin, and the
    ground point is not consulted at all. The tool keeps the captured position in `BeamTool::snap`, and
    the overlay marks it with its disc **from the moment the tool is armed** - the first end is marked before it is
    placed, so the magnet is visible and usable for the first click too. `transients` publishes
    `cursor`/`snap` from the aiming pass; the preview **line** is not the tool's - it belongs to the
    creation crosshair, which is what places the ends - while the **ghost cylinder** is (see the next
    bullet). With the mode off it always uses the ground point.
  - **the member being drawn is ghosted in the scene, translucent** (`BeamTool::ghost` and
    `preview_ghost` in `src/viewport/beam_tool.rs`): the creation crosshair publishes the two ends
    it is drawing - the first end the user placed and the point the crosshair stands on, the frozen
    one while the pointer is away - and the beam tool keeps one `BeamGhost` cylinder between them,
    turned from its own `+Y` and scaled to `BeamDisplay::radius()` and the member's length, painted
    in the colour of the **default group** the member will join (`default_member_colour`) at the
    transparency `beams ghost opacity` sets (`BeamDisplay::ghost_alpha`, `AlphaMode::Blend`, unlit).
    So the ghost is the member as it will look, and once it exists the opaque member stands in its
    place; the preview line beside the crosshair carries the same colour and alpha. The ghost writes
    its transform and material only when the published member, the display or the model changed
    (`run_if`) and only what differs, so the reactive shell sleeps; a member of no length - the frame
    that places an end - hides it instead of drawing a needle.
  - **A member chains, and the member just placed never blinks out** (`place`/`preview_line` in
    `src/ui/tool_cursor.rs`): a finished member hands its far end on as the next member's first end,
    so the chain restarts exactly where the click landed - which means the frame that places the far
    end would draw a preview line of no length, while the queued `model beam add` only reaches the
    model on the *next* frame (the click is handled in the egui pass, `dispatch_commands` runs in
    `Update`, and `rebuild_beam_markers` is unordered against it, so the scene follows one or two
    frames later). `ToolCursor::placed` therefore keeps the member that was just queued, and
    `preview_line` draws it while the chain preview is shorter than `PREVIEW_MIN` (1 pt) - the member
    is on screen from the click to the scene, with no gap, and the pointer leaving that far end hands
    the drawing back to the chain. The same rule covers the first member of a session, whose
    `StandardMaterial` pipeline may take another frame to be prepared.
  - **the ortho lock is a constraint, like a locked field** (`snap ortho`, `SnapSettings::ortho`, the
    status bar's `Ortho` icon): while a member is half drawn the crosshair publishes
    `AimConstraint::Ortho { origin, axis }`, where `axis` is **picked on the screen** (`pick_axis`):
    the three world axes are projected at the first end and the one the pointer runs along is taken,
    sign from the side the pointer is on - so "toward the top of the first end" reaches `+Z`, which a
    rule working on the ground point can never do (that plane turns vertical pointer motion into
    depth). `aim_point` then keeps the point of that axis nearest the ray, grid-snaps only the free
    ground coordinate, and clamps the end to the side the label names. `ToolCursor::ortho_point` places
    `origin + unit · value`, so the field, the label and the aiming agree by construction. **An object
    snap wins over the lock** (`AimConstraint::lets_object_snaps`): a node, a middle or a point along a
    member under the pointer takes the far end - reaching an object is what the user pointed at - so
    `beam_tool::point_under_pointer` captures while the constraint is `Ground` **or** `Ortho`; a **typed
    field** (`Plane`/`Line`/`Point`) still owns its coordinate and nothing captures then. The block
    follows the same precedence: `ToolCursor::captured` (a node or middle held by the tool in hand,
    published by `hand`) suspends `ortho_entry`, so the three coordinates of the captured point are
    shown - and a click or `Enter` places it - while `ortho_origin`/`constraint` stay `Ortho` (the axis
    is back the moment the pointer leaves the object, with no frame of ground aim in between). An axis
    aiming at the camera is drawn as a dot and is therefore unpickable (a plan view offers no `Z`), and
    a pick of nothing keeps the axis it had instead of blinking the label out.
  - **the magnet is the pointer, not only the mark**: `magnetize_cursor` (same file, last in the
    `preview_beam` chain and after `preview_node`) projects the capture back on screen - the node
    `BeamTool::snap` holds, or the middle either tool holds (`captured_point`: node first, then
    `BeamTool::middle`, then `NodeTool::middle`) - and warps the **OS cursor** onto it through
    `WINIT_WINDOWS` + `window.set_cursor_position(..)` (hence `NonSendMarker`), so the click lands on
    the point instead of a few points off it. Three guards keep it honest: an
    unarmed tool captures nothing, a **held button** suppresses the warp (press and release must land on
    one spot, or `CLICK_TOLERANCE` turns the click into a drag), and a pointer already within
    `MAGNET_REST` (1 pt) of the capture is left alone - that margin is what stops the platform's
    pixel rounding from re-triggering the warp every frame and keeping the reactive shell awake. The
    pure `magnet_target` is unit-tested; a Wayland session simply keeps the pointer (the error is
    dropped), and no redraw is written because the mark was already on that point.
  - **a member's middle is a snap target, and a node created there cuts the member in two**
    (`SnapSettings::middle`, `snap middle`, the status bar's `Middle` icon, `F4`): both creation tools
    capture the midpoint of a member (`selection::snap_beam_middle` -> `BeamTool::middle` /
    `NodeTool::middle`, and the node tool's published `cursor` **is** that midpoint) within the same
    `SnapSettings::node_radius()` the node snapping uses, the overlay draws the **mid handle** (a
    small outlined triangle) there in `NodeDisplay::hover_color()`, drawn with the thin
    `HANDLE_STROKE` (1.5 pt) line - thinner than a highlight - as large as `beams middle size` says,
    `16` pt by default - and the magnet carries
    the pointer onto it. A node captured by the
    node wins over a middle, and a **typed coordinate** keeps both off (`lets_object_snaps`: the ortho
    mode does not - an object snap wins over it). The cut itself
    is the command's, not the tool's: `model node add` and a free end of `model beam add`
    (`split_edits` in `src/command/builtin.rs`) replace every member the new node lands **inside**
    (`Beam::is_on_segment`, strictly between the ends, within `ON_BEAM_TOLERANCE` = 1 µm) by its two
    halves, in the same orientation - one batch with the node, so one undo entry puts the member back.
  - **the geometry is kept clean after every change** (`src/command/clean.rs`): `apply_model_edit`
    folds `clean` into the command's `ModelEdit` **before** applying it, so the action and its repairs
    are one `Batch` and one undo entry, and `undo`/`redo` replay a recorded batch verbatim (they never
    re-run the cleaner). A pass applies four rules in this order - merge two nodes on one point
    (`clean::merge_coincident`, the one implementation the move's `translate_edits` uses too), delete
    the higher id of two members on the same node pair (compared as a **set**, so `a -> b` duplicates
    `b -> a`), cut a member a node lies inside (`split_member`), and give two members that cross
    (`Beam::crossing`) a node at the meeting point and cut both there - and the passes repeat until one
    changes nothing, because a merge re-hangs members and can create a duplicate or a crossing. The
    loop is bounded twice (`MAX_PASSES` = 32, `MAX_FIXES_PER_PASS` = 1024), so it can never spin; a
    collinear overlap, a T-junction and a k-way crossing all fall out of the four rules (3+2, 3 and
    4-then-3). `model clean` runs the same cleaner by hand and answers `geometry is clean`.
  - **beam snapping is the same idea along the whole member** (`SnapSettings::beam`, `snap beam`, the
    status bar's `Beam` icon, `F5`): both creation tools capture the point of the member under the
    pointer (`selection::snap_beam` -> `BeamTool::beam_snap` / `NodeTool::beam_snap`, a `BeamSnap` with
    the member's id, its ends and the point) within that same radius, recovered from the projection
    itself (the screen fraction is turned back into the member's fraction with the two ends' depths,
    so the crosshair sits under the pointer at any angle), clamped to the ends. The crosshair slides
    **along** the member and writes one field, `From start` - the distance from the member's start,
    live - and a validated distance queues `model beam split <id> <distance>`: the node is created
    there and the member cut, by `split_member` - the middle snapping is the same cut at half the
    length, and `Beam::point_at` the one place a distance becomes a point. A distance outside the
    member places nothing, keeps the field open and the command prints the refusal; a distance on an
    end creates nothing and the line names the node (`beam 3 starts on node 1`), which is what the
    entry then chains from. The beam tool's far end instead queues its ordinary `model beam add`,
    whose landing on a member cuts it in the same change. The overlay marks the captured point with
    the **snap handle** (an outlined hourglass - two closed-line triangles - `beams snap size`, `16` pt
    by default, node hover colour, drawn with the same thin `HANDLE_STROKE` line); no
    magnet follows it, because the crosshair already slides, and the middle capture wins over it.
  - **tangent snapping is the section editor's line-tool lock** (`SnapSettings::tangent`,
    `snap tangent`, the status bar's `Tangent` icon, `F6`, `src/ui/section_view.rs`,
    `SectionDraft::nearest_tangent` + `tangent_points` in `src/model/section/draft.rs`): once the
    line tool holds its first point, a pointer within the snap radius of a **circle's circumference**
    or an **arc edge** captures the tangent point of that curve - the point where a line from the
    first point touches it (`CT = r`, `PT ⟂ CT`; two points from outside the circle, the point
    itself from on it, none from inside), the candidate nearest the pointer winning. An arc edge
    offers only tangent points on its own sweep (`closest_on_arc` within `ON_LINE_TOLERANCE`). The
    capture sits below `snap node` / `snap middle` and above `snap beam`; it is an object snap, so
    it suspends `snap ortho`, and a locked field keeps it off. The canvas marks it with
    `paint_tangent_capture` = `ui::snap_glyph::paint_tangent_glyph` at `CAPTURE_RING` in the cursor
    colour - the same glyph as the status bar icon. The flag is inert in the 3D view,
    the circle/arc/rectangle picks and the move blocks (`Modes::tangent` is cleared outside the line
    tool's gesture).
  - **the graphical move is a gesture of the select tool** (`src/viewport/move_tool.rs`,
    `src/ui/move_block.rs`): a **press** on a node **that is in the selection**, or on a beam **of
    the selection** (no `Shift`/`Ctrl`/`Alt`, so the click that toggles and the navigation styles' own
    chords are left alone) writes a `MoveTool` grab - the clicked node's position, or the **middle of
    the clicked member**, is its origin - and nothing is logged. The press is what starts it, so a
    click (press and release) and a drag are the same gesture; the block consumes `MoveGrab::fresh` on
    that frame, so the starting press is not also the click that ends the move. The context menu's
    **`Move`** (`model node move`) arms the same gesture from a picked **origin** instead: the
    `Select Origin` crosshair (`aim_origin`: node > middle > beam capture while no field is locked,
    else the `AimConstraint` the block published from its locked `X`/`Y`/`Z` fields, `snap ortho`
    ignored), then `begin_origin` starts the grab with origin there and `MovePivot::Selection` - the
    fields and ghost run exactly as a grabbed node. `Esc` drops the pending origin pick
    (`cancel_origin`, no command). During the move `!`/`@`/`#` set `MoveBlock`'s `VectorMode`
    (polar `Dist`/`θ`, relative `ΔX/ΔY/ΔZ`, absolute `X/Y/Z` of `grab.origin`), overriding the
    `MoveFields` the aim geometry picked; the fields reset in the new layout, the pointer aim and
    ghost keep following, and a new grab (`fresh`) resets the mode to automatic.
    **A selected member is its two nodes**: `Selection::moved_nodes` is the selected nodes plus both
    ends of every selected beam, and it is the one set the gesture aims from, the ghost previews, the
    hidden geometry comes from and the queued `model node move by` translates - so a member picked on
    its own travels exactly as if its ends had been picked, and a member grabbed by its middle moves as
    a whole.
    `aim_move` turns the pointer into the point that grabbed point would take in one of three
    geometries, in the same precedence the creation tools give their captures: a `snap node` /
    `snap middle` capture within the snap radius first (the moved set and the members it carries are
    excluded, they move too), then the ortho lock's axis (`pick_axis`, so a move can be a height -
    the mode never hides an object under the pointer), then the horizontal plane through
    the node - never a `z` change - grid-snapped while `snap grid` is on. **A member grab marks its
    middle** with the **node snapping's ring** (`MoveTool::handle_point` -> `draw_snap` in
    `selection_overlay`): the band a hover paints, in `nodes hover color` at `nodes hover diameter`,
    which **rides on the ghost** (`origin + delta`, so it follows the pointer with the member it
    belongs to) and appears only for a `MovePivot::Beam` - a node is grabbed where its own marker
    already is. The block asks for the aim in
    that geometry's language (`Dist`+`θ`, `ΔX`/`ΔY`/`ΔZ`, one `+ΔX`/`-ΔY`/… field for the ortho axis);
    a typed field wins over the live value for that field only, and the displacement the fields
    describe is published into `MoveTool::delta`, which the ghost follows: a translucent marker per
    selected node and a translucent member per beam attached to one **or picked itself**, spawned
    already where they belong (a deferred spawn at the default transform would flash at the world
    origin) and rebuilt only when the selection changes. The **real** markers and members of that
    set are hidden while the gesture runs - `hide_moved_geometry`, and the selection overlay holds
    back the rings, the ids and the local gizmos too - so the ghost *is* the geometry of the moment,
    in the user's ghost colours and opacity; when the move ends everything comes back in its normal
    appearance, and a validated move keeps the preview one more frame (`MoveTool::lingering`, ended
    by `settle_preview`) so the geometry never blinks back to the place it is leaving before the
    rebuilt scene takes over. The captured point is marked by
    `selection_overlay` with the creation tools' own handles - the hover ring for a node, the mid
    handle's triangle for a member's middle. `Enter`, a click or `,`/`Tab` on the last field queues the one
    `model node move by <dx> <dy> <dz>` line; a zero displacement ends the gesture without a line.
    The command plans the gesture on a **scratch copy** of the model, so a node landing on another
    node is merged (the lower id keeps the point, the other's members are re-hung, a member that
    would join the node to itself goes), a node landing inside a member is inserted into it, and two
    selected nodes that trade places do not merge - one `Batch`, one undo entry.
  - **every editing tool is escapable** (`.clinerules/20-bevy.md` -> *Editing Tools*): `Esc` puts the
    tool in hand down by queueing its own `… off` line (`escape_tool` in `src/ui/mod.rs`, one entry per
    armed tool), never by writing the armed flag - so the log records the escape like any other action.
    A **live move** is dropped there first: it is a gesture, not an armed tool, and it never changed
    the model, so there is no line to queue and the selection it was moving stays picked.
    The shortcut is inert while the UI owns the keyboard (`EguiWantsInput::wants_any_keyboard_input()`
    or an open dialog), where `Esc` means "close" or "release".
  - **Keyboard shortcuts are a typed table, not a text map** (`src/shortcut/`): `ShortcutAction` is an
    enum whose variants own the English id a file may name, the command line(s) they queue
    (`&'static [&'static str]`, so a shortcut can be a series) and the chord they start on.
    `ShortcutBindings` holds one chord per action in a fixed array, so the whole per-keystroke path is
    `ShortcutChord::pressed` (the first just-pressed named non-modifier key plus the held modifiers) ->
    `action_for` (one `Copy` comparison per action) -> the action's lines queued as `CommandRequest`s
    before `dispatch_commands`. No command text is parsed, no text map is searched, nothing is
    allocated. The files only say *which key* an action has: `res/shortcuts/default.toml` ships
    read-only (a unit test keeps it equal to the actions in code - the `docs/commands.md` pattern) and
    `shortcuts.toml` in the settings folder is the user's, written through `Effect::Shortcuts` the
    moment a binding changes. Keys are named by one table read both ways (`F8`, `Ctrl+Shift+P`;
    modifiers `Ctrl`/`Shift`/`Alt`), parsed once at load or in `shortcut set`. `Modals::ui_owns_keyboard`
    is the single answer to "may a key mean anything right now?" - shared by `escape_tool`,
    `capture_modal_pointer` and `apply_shortcuts`, so a new dialog is added once.
- **World is Z-up**: `+X`/`+Y` span the ground plane, `+Z` points up - the structural-engineering
  convention the model will use. `OrbitCamera` measures `yaw` around `+Z` from `+X` and pans against
  `OrbitCamera::up()`, which falls back to the analytic pole limit `-flat(yaw)` so an exact top/bottom
  view stays well defined where `look_at(focus, +Z)` would be degenerate. New scene geometry, lights
  and domain-to-screen helpers must assume Z-up, never Y-up.
- **Orientation gizmo = egui overlay, not 3D geometry** (`src/ui/gizmo.rs`): six axis balls plus three
  positive spokes are `Painter` primitives inside an `egui::Area` on the background layer, projected
  with `OrbitCamera::basis()` (the same basis `look_at` derives, pinned by a test) - no second camera,
  pass or picking. Clicking a ball only queues `view axis <name>`; dragging orbits by writing
  `OrbitCamera` directly (a gesture, like the console resize) and publishes `UiPointerCapture`.
  Blender 5.x look: spokes run from the hub to the ball's near edge, painted *under* their ball by the
  `paint_order` tie-break, with **no dark underlay and no rim** - asserted by a headless paint test.
  **One painter, two views**: `painter` is `paint_gizmo(ui, rect, &[DrawnAxis], hovered, disc)` and
  the hit test is `gizmo_hit`; the 3D overlay hands it `camera_axes` (the three world axes), the
  section editor `DrawnAxis::on_plane` (its Y/Z plane turned by the roll), so the two gizmos cannot
  look or behave differently. `gizmo_rect` is the one `gizmo corner`/`gizmo size` placement rule.
  A click on the section gizmo starts a `RollFlight` (smoothstep over the 3D `FLIGHT_DURATION`),
  so the plane glides onto the axis instead of jumping, exactly like the camera.
- **Contextual menus are commands too**: right-clicking the gizmo opens a `Response::context_menu`
  popup whose items only queue the command the user could have typed (`view projection …`).
  **A popup is drawn from `Context::global_style()`, not from the style of the widget that owns the
  response** - styling the gizmo area does nothing. So the appearance (`visuals.window_fill` =
  `MenuSettings::fill()`, `window_stroke = NONE`, flat items, `override_text_color` = `menu.text`,
  `override_font_id` = `menu.font_size()`) is built by the pure `context_menu_style()` and swapped
  in with `set_style_of(theme, …)` for the duration of the popup, then restored, so no other egui
  surface sees it. The popup is only built while it is open (or on the opening click) so the idle app
  sleeps, and a dismissing click does not snap the view.
- **The selection context menu is the same idea, hand-rolled** (`src/ui/selection_menu.rs`): it has no
  widget to own a `Response` (the 3D view is not an egui surface), so it opens on
  `pointer.secondary_clicked()` in the parts of the window the UI does not already own
  (`UiPointerCapture`, no modal - `selection_menu` runs last in the egui chain for exactly that reason),
  draws a `Frame::menu` in an `Area` on `Order::Foreground` with `context_menu_style`, and puts itself
  away on its own item, on `Esc`, on a click outside its rect, or when the selection empties. Its
  labels never wrap (`TextWrapMode::Extend`) and the inner ui's minimum width is the widest label plus
  its button padding, so `Orientation…` stays on one line even though the `Area` is reused with the
  width of a narrower menu (nodes -> beams). Its items
  are commands and nothing else: `Move` queues `model node move`, whose bare form arms the graphical
  move's origin pick (`Effect::ArmMoveOrigin`), and `Delete` queues the `delete` verb (which expands the
  selection, beams first, one change per object, so `undo` steps node by node). The open state is a
  widget-owned transient (`SelectionMenu`), and while it is open `Esc` closes the menu instead of
  clearing the selection (`escape_tool` treats it like a dialog), and a pointer on the menu is captured,
  so the camera and the select tool leave it alone.
- **Camera flights**: `view axis` does not jump the camera. `ViewTransition` (a `Resource` holding a
  `Copy` of the from/to poses) is advanced by `advance_view_transition`, eased with smoothstep over
  0.3 s, taking the short yaw arc; any gesture or `view reset` cancels it. `ViewProjection` is a
  separate resource the same sync system derives the `Projection` component from - `Projection` has no
  `PartialEq`, so it is written from change ticks only.
- **Reactive scheduling**: `UpdateMode::reactive_low_power(60s)` for both focus states; any system
  mutating camera, materials, geometry or UI writes `RequestRedraw`. Never redraw while idle.
  **The one exception is a running gesture**: a held mouse button (`ButtonInput::any_pressed([Left,
  Right, Middle])`) or `EguiWantsInput::is_using_pointer()` switches `focused_mode` to
  `UpdateMode::Continuous` for the duration of the drag and the release restores the low-power mode
  (`keep_awake_while_the_pointer_is_down`, `src/app/mod.rs`). That is what stops a dragged dialog or
  camera from being folded behind the pending present; `wants_pointer_input()` must not be used for
  it (it is false while a button is down off an area). The window itself runs `AutoVsync` with
  `desired_maximum_frame_latency: Some(1)`: the defaults (`Fifo`, latency 2) queue every frame two to
  three vsyncs deep, which is the bulk of the lag a dialog shows while being carried.
- **Thin egui systems**: UI closures only compute layout and emit commands/state flags.
  No solver steps, mesh generation or disk I/O inside a UI closure.
- **No explanatory text in GUI controls** (STRICT, `.clinerules/20-bevy.md` → *UI Copy*): a control
  shows its own name/value/unit and nothing else - no helper sentences, no description lines under a
  panel title, no placeholder prose in an empty pane. Interface prose is added only when the user asks
  for that exact text; explanations belong to `docs/`, the console log and `CommandError`. Hover text is
  a control's *name* at most (an icon-only tab). The tool sidedock's panes follow this: title only. So
  do the `ui settings` tabs - a tab is titles, field labels and values (`Colors` groups them in three
  titled sections), and the one hover text left is the *name* of the gizmo preview quadrant.
- **Five chrome surfaces, all user settings** (STRICT, `.clinerules/20-bevy.md` → *Colour scheme*):
  `GuiColors::background_frame` (`colors set frame`, default `#181818`) is what everything is drawn *on* -
  the app bar, the status bar along the bottom edge, the tool sidedock strip, every dialog frame and the
  inactive tabs; `GuiColors::background_dialog`
  (`colors set dialog`, default `#303030`) is the raised surface of the **open tab and the content it opens**
  (the tool sidedock pane, every dialog body via `chrome::body`). An open tab is square on the side that
  touches its content, so it runs into it; the others stay flat on the frame colour. Inside a body the
  **section** surface (`background_top`, `colors set top`, default `#242424`) fills a titled group
  (`chrome::section`) and every collapsible frame of a tool pane (`chrome::collapsible`), the
  **intermediate** surface (`background_intermediate`, `colors set intermediate`,
  default `#363636`) a recessed well inside it (`chrome::intermediate`, the `Fonts` preview) and the
  **highlighted** surface (`background_highlighted`, `colors set highlighted`, default `#656565`) a chosen
  line (the `View control` row, through `egui::Grid::with_row_color` so it sits *behind* the text).
  `src/ui/chrome.rs` owns the helpers (`tab_fill`, `tab_rounding`, `body`, `section`, `intermediate`,
  `foregrounds`, `is_dark` - foregrounds are *derived* from the surface, so light chrome stays readable).
  No widget hard-codes a chrome colour; the viewport background and the console palette are separate
  concepts. Each frame helper sets its own `override_text_color` (a light surface over a dark one is
  otherwise unreadable) and fills the width it is given, because `Frame::show` reports the rect of its
  content.
  The same section defines the **drag edge color**
  (`GuiColors::drag_edge`, `colors set edge`, default `#CCCCCC`): **every** user-draggable edge - the console
  panel edge and the tool sidedock edge - draws its hover/drag highlight with it, by setting
  `widgets.hovered/active.fg_stroke` on the panel's root `Ui` (the stroke `egui::Panel` paints a resizable
  edge with). A new draggable edge takes the same colour, never one of its own. A **tile separator** is
  the exception: it takes that colour only while it is dragged (`TilesBehavior::resize_stroke`), never on
  hover - a hover highlight is a bar the height of the workspace at the edge the pointer happens to rest
  on (it read as an orange line beside the console at launch).
- **Settings ownership + derived state**: `GuiColors` (`src/app/settings.rs`) is the single
  owner of user-editable colors. Everything visual (`ClearColor`, the background material
  uniform) is *derived* from it in a `run_if(resource_changed::<GuiColors>)` system, so a change
  has exactly one write site. `FontSettings` owns two text sizes: `menu`
  (egui `text_styles`, app bar height, command reference) and `console` (console log/prompt), both
  with `FONT_SIZE_MIN..=FONT_SIZE_MAX`; `ui::fonts::apply_font_size` derives the styles from
  `menu_scale()`. `NavigationStyle` owns the mouse bindings: `viewport::orbit::drag_gesture()` is the
  only mapping (the camera and the `View control` table are tested against the same three rows).
  `GizmoSettings` owns the gizmo corner and size the same way: the overlay draws itself from it and the
  `Gizmo` tab edits it. `MenuSettings` owns everything a contextual menu is painted with - background
  colour (alpha included), text colour and text size - and `ViewProjection` owns the
  projection (not persisted). `SidebarLayout` owns the docked tool bar's side, tab, width and
  visibility, and `GridSettings` owns the ground grid the viewport draws, with the split
  described above (colours persisted, geometry project-level). `SnapSettings` (`grid`, `node`,
  `middle`, `beam`, `ortho`, `radius`) owns the snapping modes of the editing tools: project state like
  `UnitSettings`, switched
  by `snap grid|node|middle|beam|ortho on|off|toggle`, with the beam tool's capture radius in points
  (`snap node radius <points>`, clamped `1 … 60` and rounded to a tenth, no `Eq`), read by the node tool
  (grid) and both creation tools (middle and beam) and the beam tool (node, ortho) and shown by the
  icons of the status bar. `InputMode` (`auto`, `polar`, `relative`, `absolute`) is the input mode of
  a move's vector fields - project state like `SnapSettings`, set only by `input auto|polar|relative|
  absolute` (`!`/`@`/`#` queue the same three lines while a move is in flight): the move block and the
  section editor seed every gesture from it, so the choice is the default until the user changes it,
  and the status bar's input-mode group shows it. `NodeTool` (`armed`)
  is project state too: `model node tool on|off|toggle` switches it, the node tool reads it and the
  `Nodes` frame's first icon shows it. `Model` owns the structure itself, and `PropertiesLayout`
  (`visible`, `tab`, `width`) is **view** state persisted with the other panel layouts. `NodeDisplay`
  (`size`, the marker diameter in centimetres, `0 … 10`, and `color`, the one colour every marker is
  painted with) is view state as well - **nothing about a node is per-node**: the markers are drawn
  from it, `nodes size` / `nodes color` set it and the size field and colour swatch of the `Nodes`
  frame queue those lines. The dialog keeps a
  `draft` (previewed live) plus an `applied` snapshot it restores on cancel, per tab.
- **Every transparency is the alpha factor of a colour**: no per-feature opacity setting exists. The
  view colours of `NodeDisplay`, `BeamDisplay`, `CursorDisplay`, `SectionDisplay`,
  `SelectionWindowDisplay`, `GridColors` and `MenuSettings` are `Color32` whose alpha is the
  transparency (menu background, both coordinate plates, the section highlight fill, each grid
  level, the two ghosts, the two selection-window fills), and a group's colour is `[u8; 4]`
  (`model::group`, the 3D member material blends when translucent). One syntax everywhere:
  `settings::parse_hex` accepts `#RRGGBB` or `#RRGGBBAA`, `format_hex` prints six digits while
  opaque and eight while translucent; `parser::parse_color` refuses an eight-digit colour (the RGB
  only settings: `colors`, the viewport background, the console palette) and `parse_color_alpha`
  accepts both. The colour dialog is `src/ui/color_dialog.rs` (Blender-style: hue/saturation wheel,
  value slider, `RGB`/`HSV`/`Hex` tabs); its hex field shows the
  *unmultiplied* channels (`Color32::to_srgba_unmultiplied`), because `Color32` stores premultiplied
  bytes - so a translucent colour can read back ±1 in a channel, the egui rounding. Files written
  before settings version 2 keep their old keys (`menu`/`cursor` `opacity`, `section-editor`
  `fill_opacity`, `selection-window` `fill-opacity`, `nodes`/`beams` `ghost_opacity`); each
  struct's hand-written `Deserialize` (`legacy_alpha`) folds it into the alpha of the six-digit
  colour beside it, and the grid's six-digit greys take the historical 0.35 / 0.6 alpha. The
  section editor's 2D ghosts keep the geometry's colours at the ghost colour's alpha
  (`ghost_alpha` in `section_view.rs`); the 3D node ghost is the ghost colour itself and the move
  ghost keeps the members' group colour at `beams ghost color`'s alpha.
- **Localization (`src/i18n`, compile-time only)**: the interface chrome is translated, commands are
  not. One flat `res/i18n/<code>.toml` per language; `build.rs` writes `$OUT_DIR/translations.rs` (a
  `Translations` struct of `&'static str` + one `static` per language + `all()`), which `src/i18n/mod.rs`
  `include!`s. `en.toml` is the canonical key set (a missing/extra key fails the build); at runtime a
  language is one `match` -> `&'static Translations` and a string is a field load - no I/O, no parsing.
  `Language` is persisted; `language <code>` and the `Language` tab switch it. Commands/args/usage/log
  stay English (`.clinerules/50-localization.md`).
- **Persisted settings (`src/app/persist.rs`) - the convention for every new setting**: one folder holds
  everything (`%APPDATA%\rFEA\user_settings`, `~/Library/Application Support/rFEA/user_settings`, XDG
  `rfea/user_settings`; `RFEA_CONFIG` replaces the **path of `current.toml`** and its folder holds the
  rest):
  - `current.toml` is the **live settings file**: the one `SettingsFile` schema (`version`, `window`,
    `colors`, `console`, `fonts`, `language`, `navigation`, `gizmo`, `menu`, `grid`; `[grid]` holds the
    fading distance and the two greys only). Created from the defaults on the first start, and every
    change is written here - always. There is no pointer/active-profile indirection any more;
  - `defaults.toml` holds `SettingsFile::default()` of the running build and is rewritten only when its
    text differs, so it documents the current key set. **Read-only**: `save as` refuses it in the
    command, in `ConfigStore::save_as` and in the picker. Loading it is the "reset to the defaults"
    path - the values are applied and written into `current.toml`, which stays the live file;
  - any other `*.toml` is a **snapshot**: `Effect::SaveSettingsAs(Some(path))` writes a copy of the live
    settings and never moves the write target; `Effect::LoadSettings(Some(path))` reads one, and
    `load_from` applies nothing itself - the dispatcher does (`apply_loaded_settings`) - but it *does*
    rewrite `current.toml` immediately, so a restart restores what was loaded. `None` on either effect
    opens the picker;
  - `ConfigStore` owns the folder, the live path, the dirty flag and the write policy (on exit, plus at
    most once per second, atomic `.tmp` + rename). Systems call
    `set_colors/set_console/set_fonts/set_language/set_navigation/set_gizmo/set_menu/set_grid/set_window`;
    the window geometry travels as `ApplyWindow(WindowState)` so the shell applies it in `Last`;
  - read in `AppShellPlugin::build` *before* the window exists, so the platform window applies the saved
    geometry; `Startup` clamps it (`fit_to_monitors`) and `capture_settings` (`Last`, `NonSendMarker`)
    samples moves/resizes/maximized;
  - **migration** (`open_current` + `legacy_settings`): when `current.toml` is missing, the profile an
    old pointer (`../settings.toml`) named, then `rfea.toml`, then a single-file `settings.toml` is
    imported instead of starting from the defaults; the consumed pointer is deleted, the old profile is
    left in place as a snapshot;
  - every reachable struct derives serde with `#[serde(default)]`, so a new field persists itself and an
    old file keeps defaults; the round-trip test builds its fixture without `..Default::default()`, so a
    new field breaks its *compilation* until covered. Never `#[serde(skip)]` a user setting;
  - a newer-schema file is never loaded or overwritten; an unparsable settings file is copied next to
    itself as `.bak` - a settings problem never stops the app, it produces one console line. Paths are
    compared through `persist::same_file` (lexical, then canonicalized).
- **egui layering (Bevy 0.20 / egui 0.36)**: systems run on `EguiPrimaryContextPass`; a panel is a root
  `Ui` (`Ui::new(ctx, id, UiBuilder::new().layer_id(LayerId::background()).max_rect(..))`). `tiles_panel`
  runs first and lays the tile tree out in the strip between the menu bar (`app_bar::bar_height`) and the
  status bar (`status_bar::status_height`), then each panel draws its body with the `max_rect` that
  layout published. Menus use
  `MenuBar`/`ui.menu_button` + `ui.close()`, dialogs `egui::Modal` (`Order::Foreground`). The chain ends
  with the orientation gizmo, drawn last on the background layer. Every UI system returns early when its
  panel is closed. `ui settings` has seven tabs (`Colors`, `Fonts`, `Language`, `View control`, `Gizmo`,
  `Context menu`, `Grid`); `DIALOG_WIDTH` (560 pt) is sized for that tab row. **Moving a modal**: an
  `egui::Modal` is anchored `CENTER_CENTER` and cannot be dragged, so the dialog's title row is the
  move handle - it senses only *drags* (so the sliders/pickers below keep their gestures) and sets the
  grab/grabbing cursor. The mechanism is shared by every movable dialog in `src/ui/modal_drag.rs`
  (`modal_area`, `drag_handle_id`, `drag_title`, `placement`, `follow`, `modal_frame`), so `ui settings`
  and the settings file picker behave identically. Every modal is drawn with `modal_frame(ctx)` - the
  popup frame (same fill, stroke, rounding, margins) with a shallow `MODAL_SHADOW` instead of egui's
  default `[6, 10]`/blur-8 halo, because the shadow is re-tessellated around the whole dialog on every
  pass; the dark backdrop stays, it is what makes a modal read as modal. The drag is **not** an accumulated delta: the handle has a
  *fixed* id per modal, `ctx.is_being_dragged(id)` and `pointer.latest_pos()` are read **before** the
  modal is laid out, and the placement is `pointer - grab` with `grab` = pointer minus dialog centre at
  the press. That is what makes the dialog keep up with the cursor in the same frame; accumulating a
  per-frame drag delta instead places it one frame late and looks rubber-banded on fast drags. After
  the pass `follow` stores `offset = achieved_centre - content_rect.center()` and re-anchors `grab` on
  the achieved centre, so egui's constrain-to-window leaves no dead zone at the edges. The offset/grab
  are widget-owned transients (never persisted, cleared by `open`, so a dialog always reopens centred),
  a repaint is requested only when the dialog moved or the gesture started/ended (never while the title
  bar is merely held), and a drag-only widget is marked dragged at the press. Egui hit-tests against
  the *previous* pass, so headless pointer tests need a warm-up frame.
- **Settings dialogs are the OS's file dialogs too** (`src/ui/native_file_dialog.rs`, `rfd`):
  `settings load` / `settings save as` with no path publish `OpenSettingsDialog(mode)`
  (`Effect::LoadSettings(None)` / `SaveSettingsAs(None)`), and the system opens `rfd` in the store's
  folder with a `*.toml` filter (the save dialog starting from `settings.toml`), then queues
  `settings load "<file>"` / `settings save as "<file>"` - so the command stays the only writer and
  the console records the load/save exactly as if the path had been typed. The command refuses the
  read-only `defaults.toml` on save and appends `.toml` to an extensionless name; a path holding `"`
  is not queued (it could not be replayed). Synchronous on the main thread, like the drawing
  dialogs; the OS remembers the folder, and no egui picker state is left.
- **Console panel look**: a 1 px outline (`Frame::NONE.fill(bg).stroke(1 px edge)`) plus a 10 px
  invisible grab band (`root.style_mut().interaction.resize_grab_radius_side`), never a thick bezel; the
  edge is `ConsolePalette::edge()` and panel ids are salted per dock side (egui persists the rect per id).
- **Tiled workspace between two fixed strips** (`src/ui/tiles.rs`, `egui_tiles` 0.17, `TilesFile`): the
  menu strip owns the top (`app_bar::bar_height`) and the status bar the bottom (`status_height`, which
  *is* `bar_height`); everything between them is one `egui_tiles::Tree`. The panes are `Viewport`,
  `Console`, `ToolSidedock`, `Properties` (the panel whose inner strip holds the two sheets), and
  `TilesBehavior::simplification_options` sets
  `all_panes_must_have_tabs`, so every pane has a tab to drag it by. The tree only paints its chrome:
  each panel system still draws its own body into the rect `tiles_panel` publishes as `PaneSlot::At`
  (`Hidden` while it is not laid out; `Unmanaged` is the panel's own dock math, used by the headless
  tests). `tiles_panel` runs first in the egui pass, so the panels, the overlays and the gizmo can read
  this frame's rectangles. The tree owns *where* a pane sits and the split shares; the layout resources
  keep *whether* it is shown and the requested size, mirrored back while a separator is dragged, so a
  command and the tree cannot disagree. Commands drive the tree through
  `LayoutRequest::{Dock,Extent,Width,Focus}`, queued by the dispatcher on `TilesState`: the queue is
  drained in order each pass (a command may resize *and* open a tab), an `Extent`/`Width` is kept while
  the pane has no rect (hidden or on an inactive tab), and `tiles_panel` mirrors the visibility **before**
  draining, so a `show` opens its tab in the same pass. `Extent` sizes along the pane's own split, while
  `Width` sizes the nearest **horizontal** split above it (the properties panel is stacked in a column).
  `Focus` opens a pane's tab in its `Tabs` group (and does nothing for a hidden pane - there is no tab).
  **The pointer over a tab is an arrow** (`TilesBehavior::tab_hover_cursor_icon`): a tab is a click
  target. The grab cursor is the *empty room beside the tabs*, which drags the whole group -
  egui_tiles sets that itself on the tab-bar background, so only that area advertises the move.
  A pane has **no close button**: closing would delete it from the tree, so `console hide` and friends
  own hiding.
- **The 3D pane is the render camera's viewport**: `TilesView` (`app/input.rs`) carries the 3D pane's
  body rect; `apply_viewport_to_camera` writes `Camera.viewport` in physical pixels (and `is_active =
  false` when the pane has no rect - a zero-size viewport panics `Projection::update`). When the viewport
  changes (or the camera is activated) it also re-derives the `Projection` for the pane's logical size
  and writes `Camera.computed.clip_from_view`, so the frame rendered right after a resize already has
  the pane's aspect instead of waiting for the next `camera_system`. That write has to land **before**
  Bevy's light systems: `prepare_lights` unwraps the shadow-cascade entry of every extracted view while
  `build_directional_light_cascades` records one only for an active camera, so `UiPlugin` orders
  `EguiPostUpdateSet::EndPass.before(SimulationLightSystems::UpdateDirectionalLightCascades)`
  (`techContext.md`). `OrbitCamera`
  projections, the selection picking and the magnet read the pane rect and add its origin; picking still
  hands `Camera::viewport_to_world` window points, which already subtracts the viewport min. A `Camera2d`
  ordered `-1` (`WindowClear`) clears the whole window with `GuiColors::background_frame`, because the 3D
  camera only writes its own viewport and the gaps between panes would otherwise keep older frames. The
  egui context lives on a third, full-window `Camera2d` ordered `+1` (`EguiHost`,
  `PrimaryEguiContext`, `ClearColorConfig::None`): with auto-create turned off it never attaches to the
  clearing camera (which would draw the UI before the 3D scene) nor to the 3D camera (which would clip
  it to the 3D pane).
- **Status bar** (`src/ui/status_bar.rs`, `status_height = bar_height`, the frame surface): the bottom
  strip of the shell.
  The status bar's **left edge** is the read-out of the tool in hand (`active_tool_text`: `Select` while
  none is armed, `Creating Node` while the node tool is). Its **right edge** carries the display units
  of the project (`units_text`: `Unit: m | deg | kN`, read from `UnitSettings`; the symbols are SI, only
  the word in front is translated) drawn as a plate that lights up like a tab under the pointer, and a
  left click on it queues `units dialog` - so the section and `Settings ▸ Units…` are one action. The
  icon-only controls follow it (`Layout::right_to_left`) as buttons painted with primitives: a control
  whose mode is on is filled with the dialog colour (the open tab look), a hovered one takes it too, and
  its translated name is the hover text. `StatusIcon::ALL` is the placement order **from the right
  edge**, so it is the reverse of the row on screen: `Node`, `Middle`, `Beam`, `Tangent`, `Ortho`,
  `Grid`, then
  the units plate. Left of the snapping icons, behind a thin divider (`group_divider`), a separate
  **input-mode group** lists `InputMode::ALL` (read left to right `Auto`, `Polar`, `Relative`,
  `Absolute`), painted by `paint_input_glyph` through the shared `icon_button`: the mode in session is
  lit and a click queues `input <mode>` (`input_command`), the default of every move until changed.
  `draw_status_bar` returns the *lines* a gesture queued - a
  `StatusIcon`'s command (`snap node toggle`, `snap middle toggle`, `snap beam toggle`,
  `snap tangent toggle`, `snap ortho toggle`, `snap grid toggle`), an input-mode `input auto` /
  `input polar` / `input relative` / `input absolute`, `units dialog`, or a
  `snap node radius <points>` released by the popup - never a behaviour, and the bar publishes
  `UiPointerCapture` like every other panel (the popup's own rect included), so the camera ignores the
  pointer over it. `status_icon` reports an `IconAction` (`None`/`Command`/`Settings(at)`): a **right
  click** on the node-snap icon opens `SnapPopup` - its own `Area` in the contextual style, one
  `Radius:` field in points, `Esc` or a click outside closes it, and the value becomes a command only
  when the gesture ends. egui reports an area's rect (and paints it) from the **second pass** on, so a
  headless test checks it one pass after the click.
- **Tool sidedock = icon strip + content pane** (`src/ui/sidebar.rs`, `SidebarLayout`): a pane of the
  tiled workspace (a Blender-style column of icon-only tabs on a vertical edge, `right` by default).
  The strip sits on the **viewport side** of the bar and the pane runs out to the pane edge; the panel
  frame is `Frame::NONE` filled with
  `TAB_FILL` and no margin, because the bar paints its own surfaces: **the strip is `STRIP_FILL`
  (`#181818`), the tabs and the pane are `TAB_FILL` (`#303030`), the selected tab is filled with that same
  colour and reaches the pane (square corners on that side), the inactive icons are `FOREGROUND_IDLE`
  (`#868686`) and the resize edge lights up to the **drag edge colour** (`GuiColors::drag_edge`)** - and so
  the open tab reads as
  part of the pane instead of as a highlighted button. The glyphs are **egui painter primitives**, not
  textures: `res/icons/gui/*.png` are
  large isometric illustrations with a light background and have no `sections`/`joints`/`transform`
  entry, so a texture strip would need new art *and* an asset pipeline inside the UI pass. Each tab is
  identified by its glyph; the translated name is the tooltip, `sidebar tab <name>` is the command a
  click queues, and the pane is the placeholder the `model/` editors will fill. The strip is narrow
  (`icon_size = max(menu * 1.7, 20)`, width = icon + 2·3), scales with `FontSettings::menu`, the bar width
  is mirrored back only while the pointer is down (the console's `default_size` gotcha), and `[sidebar]`
  in `current.toml` stores visible/side/tab/width. **The panel fills itself first**
  (`ui.set_min_size(ui.available_size())`): `Frame::show` reports the *content* rect, so without it the
  bar measured 160 pt (its minimum) while it was visibly 300, and every edge drag shrank it instead of
  resizing it - the drag test in the module pins the grow/shrink/release behaviour headlessly.
  **The `geometry` pane is a column of collapsible frames** (`chrome::collapsible`): `Nodes`, `Beams`,
  `Helpers`, `Settings`, a vertical scroll area around them, each frame on the top-level surface with an
  **open chevron** painted on its left as a stroked polyline (`Shape::line`, no fill) and the *whole
  header row* as the click target. A frame is deliberately **tighter than a dialog section** - it builds
  its box through `surface_frame(colors, margin)` with `COLLAPSIBLE_MARGIN_X/Y` (6/3) while
  `section_frame` keeps `SECTION_MARGIN` (8) - because a tool pane stacks several of them (`FRAME_GAP = 0`
  between frames, `FRAMES_TOP_GAP = 6` under the title). The chevron lives in a **square slot** and its box
  is squashed to `CHEVRON_WIDTH` across the *opening* (`0.62s x s` for `>`, `s x 0.62s` for `v`), so
  turning the frame a quarter turn keeps the angle identical; squashing the vertical one the other way is
  what makes a `v` look pinched. Which frames are open is **widget-owned transient state**
  (`SidebarPanel::frames`, `.clinerules/40-command-first.md` → *allowed direct writes*): there is no
  command for it and it is not persisted, unlike the tab and the width. The frame helper only reports the
  click; the panel toggles its own flag and writes `RequestRedraw`. Bodies are empty until the `model/`
  editors land, and an open body reserves a minimum height so an empty frame still reads as open. The
  `Nodes` body is the first one filled - two icon buttons, the node tool and the node table, each a
  mode read-out like the status bar's (`NodeFrameIcon::command()` is what a click queues), plus one
  titled `Style` group on a single row: the marker-size field (a `DragValue` over `NodeDisplay`,
  `0 … 10` cm, kept in `SidebarPanel::node_size` while the gesture runs, and queuing `nodes size <cm>`
  when it ends) and the colour swatch (the `NodeDisplay` colour, kept in `SidebarPanel::node_color` and
  queuing one `nodes color <#rrggbb>` on the release - the only colour control of the nodes). The row is
  **measured** (`style_row_width`, from the font in use) before it is drawn, and a bar too narrow to hold
  both controls stacks the swatch under the field instead of clipping it - `horizontal_wrapped` cannot do
  that for a group of widgets, because it does not measure a nested `ui.horizontal`. The `Beams`,
  `Helpers` and `Settings` frames are still empty.
  **The `sections` pane has its own three frames** (`SectionFrame`/`SectionFrames`, the same
  widget-owned transient): `Geometry`, `Tessellation` and `Properties`. `Geometry` is a row of
  seven icon-only tool
  buttons - the **select** cursor and the six tools in `SectionTool::ALL` order: point, line,
  rectangle, circle, arc, fillet - each drawn by `section_tool_icon`/`paint_section_tool_icon`
  like the `Nodes` mode icons, its translated name as hover text and its click queueing
  `section tool <name> toggle`; the
  **circle** and the **arc** icons open a menu of their three methods instead and the **fillet**
  icon (an `L` corner with a rounded turn) a menu of its two corners (`Fillet`, `Chamfer`), each
  item queueing its `section tool circle|arc|fillet <word>` line; the icon of the tool in the
  editor's hand reads as lit (`PaneData::section_tool`), a second click puts it down, and every tool
  down is the canvas' selection mode. The **construction** toggle closes the row - a **dotted**
  segment (`section_construction_icon`/`paint_construction_icon`) that is an action on the pick
  (`section construction toggle`, lit while every picked line and circle is construction or while
  its select items step is armed, `PaneData::section_construction`), not a tool in hand. The row below the tools holds the eight **modifiers**
  (`section_modifiers_row`: Move, Rotate, Delete, Center on CoG, Symmetry, Scale, Copy, Offset;
  `section_modifier_button`/`section_modifier_icon`/`paint_section_modifier_icon` and
  `section_center_icon`/`paint_center_cog_icon`: an origin cross with the CoG ringed on its
  crossing, hover text `section_center_cog`), each queueing its `section <modifier>` line
  (`section center cog` for CoG), lit while the gesture it arms is in hand
  (`PaneData::section_modifier`), the seven enabled as soon as the draft holds one object
  (`PaneData::section_has_objects`) - with nothing picked they ask for the items first - CoG
  inert while no closed contour encloses an area, the whole row inert on the 3D view. Every
  glyph is monochrome - the button's one `color` (the `Offset` glyph is a dotted L contour with
  its offset copy solid inside it). `Tessellation` is
  `section_tessellation_group`.
  `Properties` is `section_properties_group`: the closed contour's numbers from
  `SectionView::report()` (`format_grouped` - two decimals, `,` thousands, mm- or cm-family by
  section size) tabulated by `property_table`/`property_rows` as **label/number cells**
  (`property_cell`: label flush left, number flush right, painted text so every column lines up
  exactly) - `PropertyTable::Pairs { cell, gap }` (two columns, each as wide as the widest label +
  `PROPERTY_LABEL_GAP` + the widest number, `PROPERTY_COLUMN_GAP` between them), `Rows { cell }`
  (one column of the same cells) or `Stacked` (`property_stacked`: number under its label when the
  pane is narrower than a cell) - the pairs being `Perimeter/Area`, `CoG y/CoG z`, `Iy/Iz`,
  `Iyz/α`, `Iu/Iv`, `rGu/rGv`, `Wel.u/Wel.v`; the unclosed-contour warning painted in
  `chrome::warning` (derived from the surface like `foregrounds`), and the **axes icon** - the
  first control under the frame title, icon-only (`section_axes_icon`/`paint_section_axes_icon`
  through `section_frame_icon`, two perpendicular arrows like the canvas gizmo, hover text
  `section_properties_axes`), lit while the gizmo is on, inert without a closed contour and while
  the 3D view is in front.
  **Every tab's body scrolls** through one vertical `ScrollArea` in `tab_content` (id salt per tab
  name, `auto_shrink([false, false])`, egui's default `VisibleWhenNeeded` slider and mouse wheel);
  the title stays fixed above it. The
  frames are **usable only while the section editor is the view in front**
  (`matches!(SectionView::pane, PaneSlot::At(_))`, published by `tiles_panel` before the panel
  draws): `chrome::collapsible` takes an `enabled` flag that dims the title
  (`DISABLED_FRACTION`), refuses the header click and hands the body a **disabled** `Ui`, so
  `section_tool_icon` reads `Ui::is_enabled()` and paints no fill - on the 3D view the pane keeps
  its shape and the tools simply do not act. The pane reads its four modes (node tool, beam tool,
  properties sheet, section view) through `PaneModes`, a `SystemParam`, so the system stays inside
  Bevy's sixteen-parameter limit.
- **The node table is a sheet of the properties panel** (`src/ui/node_table.rs`, `PropertiesLayout`,
  `properties tab nodes`): a
  pane of the tiled workspace (left band by default) on the dialog surface, its sheet an `egui_extras`
  **`TableBuilder`** in a
  `chrome::intermediate` well - a centred, sticky header row (`#`, `x`, `y`, `z`, one unlabelled action
  column), striped rows, one row per node (the model's id, read-only, three `DragValue`s in the project
  unit and a `×` that deletes it) and, as the **sheet's last row**, the `+` row whose
  `Add` button creates a node at the coordinates typed beside it. The id and action columns are
  fixed, the three coordinate columns are **resizable by their separators** (`range(COORDINATE_MIN ..
  COORDINATE_MAX)`, `clip(true)`), and a sheet wider than the panel pans inside the well. It reads
  `Model` and `UnitSettings` and queues `model node …` lines; the row drafts, the seed coordinates, the
  requested width and the **picked cells** (`Vec<Cell { node, axis }>`, a widget-owned selection) are
  `NodeTablePanel` state. **A committed value fills two ways** (`filled_column`, which writes each node
  **once**): every **picked cell** takes the value in its own column - a click picks one cell,
  `Ctrl`/`Shift` adds or drops one - and, when the edited row is one of the nodes **selected in the 3D
  view**, every selected node takes the value of the edited column, keeping its own other coordinates.
  Each node it really moves gets one `model node move` line (the model decides: a node already at that
  value is skipped), so one edit is one log line per node and one undo entry per node; the typed cell is
  included, since its model still holds the old value. Where a target starts is `start_of`: its row's
  draft **while that row holds an edit the model has not taken**, and the model's own position otherwise
  (a row scrolled out of view holds a draft of any age). A click *anywhere* in a cell starts its edit
  (`request_focus` on the drag value when the cell itself was clicked, because a `DragValue` only covers
  its own text), a click that changes nothing is not a command, and the row's draft is refreshed only
  when it is clean and the model moved on - a row that treated its own edit as a change of the model
  dropped every typed value one frame later. **A picked cell lights its own field**, never the cell
  rectangle: the field hugs its number and the cell ui is dressed with the scheme's **highlighted**
  surface as the rounded plate, ringed and lettered with the foregrounds derived from *that* surface
  (`picked_cell_style`). The **row** flag is the other half: `row.set_selected(selection.contains(id))` makes
  the row of every node selected in the 3D view the chosen line of the sheet - `egui_extras` fills each cell
  of that row with `visuals.selection.bg_fill` (`colors.background_highlighted`) and forces the cell text to
  `selection.stroke.color`, which the table sets to `chrome::foregrounds(background_highlighted).strong` so
  a chosen row stays readable. A picked cell is still lit by `picked_cell_style` instead of the row flag: a
  flat rectangle over the whole cell would hide the field it is about. The panel reads `Res<NodeSelection>`
  for it, so a click in the viewport is visible in the table with no command in between. The **id cell is
  the handle in the other direction**: `Label::new(id).selectable(false).sense(Sense::click())` queues
  `select node <id>`, and with `Shift` (`RowContext::shift`, the 3D view's modifier - cell picking keeps its
  own `Ctrl`/`Shift`) `select node <id> toggle`, so a pick made in the sheet and one made in the view are the
  same command and the same row. It is opened from the
  `Nodes` frame of the tool sidedock (its second icon) or with `nodetable show`, its width is persisted
  as `[node-table]` (view state, like the console), and the console and the orientation gizmo clear its
  band with `sidebar::clear_of(SidebarSide::Left, …)`.
  **Its edge follows the pointer** and the released width is the one it keeps; the drag reaches almost
  to the window edge and **a drag that gets there queues `nodetable hide`** (`width_update` decides:
  keep / resize / collapse), so the panel is put down through the command bus instead of lingering as
  a sliver and the `Nodes` frame's icon goes dark with it. Four mechanics are load-bearing: the *panel*
  frame carries no inner margin (the padding is an inner frame), so the rect `show` reports is the
  panel's own and the mirrored width is right; a horizontal `ScrollArea` shields the sheet (with
  `min_scrolled_width(0)`, or its 64 pt default would stop the panel before the collapse threshold);
  no `Column` may remember a width it cannot shrink from (`clip(true)`); and nothing is a `Column::
  remainder` (a column sharing "what is left" cannot be sized against the infinitely wide content ui of
  that shield).
- **A beam keeps two ends, and the model enforces it** (`src/model/beam.rs`, `Model::apply`): a
  `Beam` carries its id, the two `NodeId`s it spans and its **orientation** (a rotation about its
  own axis in radians, measured from the horizontal, positive from start to end), and
  `AddBeam`/`UpdateBeam` refuse a missing end, a self-loop and a taken id. A node that is the end
  of a beam may not be removed alone (`NodeInUse`), so `model node delete` sends one
  `ModelEdit::Batch` - the beams first, the node last - which is one log line and one undo entry;
  a beam created from two points travels the same way (the nodes it needs, then the beam), and the
  command resolves each end to the node already at that position. `Batch` is applied in order and
  rolled back as a whole, and `inverted()` reverses it, so the history stays exact. **A node created
  inside a member cuts it in two**: `split_edits` (`src/command/builtin.rs`) removes the member the
  new node lands on (`Beam::is_on_segment`, strictly between its ends, within `ON_BEAM_TOLERANCE`)
  and adds the two halves in the same orientation - one batch with the node, one undo entry.
- **Two modelling tools, one hand** (`NodeTool`, `BeamTool`): `model node tool` and `model beam
  tool` each switch their own flag, the dispatcher clears the other one in the same write, and
  arming the beam tool also opens the beam table (`Effect::BeamTable`). The select tool is the
  mode of "no tool armed", so it stays inert while either flag is set (`select_tool`,
  `escape_tool` has one `… off` line per tool).
- **A member chains** (`place` in `src/ui/tool_cursor.rs`): a finished member hands its far end on as
  the next member's first end, so a run of members is a run of placements and the preview line never
  waits for a fresh click. The chained end is the *raw* placed point, and `add_beam`'s coordinate form
  resolves it to the node the previous command created there (`Model::node_at`, exact position, both
  sides through the same format/parse round-trip), so chaining never duplicates a node. A click on the
  end just placed hits the `from == point` guard and queues nothing - the model refuses a member with
  no length. `Esc` is the whole cancel: `model beam tool off` puts the tool down and
  `ToolCursor::abandon` drops the pending end with it (single-stage, no separate "end chain" verb). A
  pointer that leaves the 3D view is a **pause**, not a cancel: the frame with no pointer on the view
  only drains its own keystrokes and keeps drawing the ghost on the point the pointer left
  (`ToolCursor::held`, `pointer_away` in `src/viewport/node_tool.rs`), so the first end, the fields and
  the ortho axis are still in hand when the pointer returns - `hand` (a change of tool) is the only
  caller of `abandon`.
- **The properties panel holds the two sheets** (`PropertiesLayout` in `src/app/settings.rs`,
  `src/ui/properties.rs`): the node table and the beam table are the two **tabs of one pane** - the
  inner strip of the panel, not two panes of the tree - so `properties show|hide` is the only switch;
  the sheets have none. `properties tab <nodes|beams>` (the strip, the `Nodes`/`Beams` frame icons,
  arming the beam tool and the `select` follow) writes the tab, shows the panel and queues
  `LayoutRequest::Focus`; a `Selection` pick only switches the tab while the panel is shown - a click
  never pops a panel the user put down. `Effect::Properties` also queues `LayoutRequest::Width`, which
  sizes the **nearest horizontal split** (the panel is stacked in a column, so its own split is
  vertical). The panel is **stacked under the tool sidedock** by default, persisted in `[properties]`
  (visible, tab, width) with the arrangement in `[tiles]`. Its tab strip is drawn like the workspace's
  own (`chrome::tab_fill`/`tab_rounding`, the open tab running into the body), the sheet draws into the
  body rect the strip publishes (`PropertiesPanel::sheet`, `PaneSlot`), and the **body of each sheet
  carries no title**: the tab names it (`Nodes` / `Beams`). The strip is a **tab bar on the frame
  colour** - `background_frame` across the pane, like the workspace's own tab bar above it - and each
  label is lettered in the colour of the tab it sits on (`chrome::foregrounds(fill).strong`, so a light
  dialog tab letters itself dark). The sheet body itself is the dialog surface, its spreadsheet a
  recessed well. A pane drawn without a tree (`PaneSlot::Unmanaged`, the headless
  sheet tests) has no strip - the sheet keeps its old dock math, and only then does its edge mirror a
  dragged width back into `[properties]`.
- **The context menu has three shapes** (`src/ui/selection_menu.rs`): `MenuKind::of(&Selection)`
  picks nodes (`Move`, `Delete`), beams (`Move`, `Delete`, `Orientation…`) or mixed (`Move`,
  `Delete`) - a mixed selection is the multiple-selection menu, and its `Delete` queues the `delete`
  verb while `Move` arms the origin pick (`model node move`). That
  verb is the **one** owner of the expansion - beams first, one `Effect::Model` per object, and the
  beams it deletes itself are left out of a node's batch so nothing names a beam that is gone - which
  is why the menu item, the `Del` key (`delete-selection`) and the typed line are one action.
- **Selection is view state, and hovering is not a command** (`src/viewport/selection.rs`,
  `.clinerules/40-command-first.md` -> *allowed direct writes*): `Selection` holds the two `selected`
  sets (`nodes`, `beams`) and the two hovered ids, and they have different owners. The sets are
  application state - the overlay draws them, the console records them - so only the command bus
  writes them, through `select [node <id>…] [beam <id>…] [group <id>…] [add|remove|toggle] | clear` and
  `Effect::Selection(Selection)`; the dispatcher also **prunes** both after every model change, undo
  and redo, so no id outlives its object. The hovers are pointer transients written by
  `select_tool` every frame, like a widget's hover flag: they are **latched** while
  `UiPointerCapture` holds the pointer, because reaching a panel means leaving the viewport and the
  highlight the user just made is what the panel is about. A tool in hand owns the viewport (the
  select tool is exactly the mode of "no tool armed"), and a held button is a drag, not a hover. The
  tool owns no behaviour: a click queues the line the user could have typed (`select node <id>`,
  `select beam <id>`, `Shift`+click the `toggle` form, while a click on the empty view arms the
  selection window instead - see below), a **node wins over the beam it belongs to**, and a press/release
  pair further apart than `CLICK_TOLERANCE` is the camera's when it started on an object. Beams are picked in screen space too: the distance from the pointer to the projected
  segment, within the on-screen width of the member.
- **`select group <id>` and the group table's row menu**: the `select` verb expands a group to its
  **members** - the beams whose `group` is that id; a node is not grouped - so `select group 2`
  prints `select beam …` and `add`/`remove`/`toggle` apply to that expansion like to any named
  object. The group sheet binds it: a right click on a row opens a `Popup::context_menu` whose one
  item (`Select all objects`) queues `select group <id>`. The popup wears the 3D view's menu look
  (`context_menu_style` + `Frame::menu`), and `GroupTablePanel::menu_open` mirrors its open state
  into `Modals`, so `Esc` closes that menu instead of clearing the selection.

- **Picking a node is screen-space** (`select_tool`, no `bevy_picking` and no ray against a sphere): every
  node is projected with `OrbitCamera::project` / `project_radius`, and the node nearest the pointer wins
  among those whose marker covers it - or `PICK_RADIUS` (8 pt) for a marker smaller than that, so a
  marker hidden by `nodes size 0` stays reachable. Two overlapping markers resolve to the nearest to the
  camera, which is the one the user can see. `project` builds its matrix from the *pose*
  (`view_from_world` + `write_projection`), not from the camera's propagated `GlobalTransform`, for the
  same reason the grid does: the render of this frame uses that pose, so a ring lands on its marker
  instead of trailing it by a frame. It also gives the picker and the overlay one implementation, and
  both are pure and pinned by tests (behind the camera, minimised viewport, perspective vs parallel).
- **The selection overlay is an egui layer, not geometry** (`src/ui/selection_overlay.rs`): a **filled
  band around** each selected node's marker (6 pt of extra diameter by default, near-white) and around
  the hovered one (4 pt, sand gold `#FAC882`), plus the **id** of each selected node above it - `bevy_text`/`bevy_ui`
  are not enabled, so 3D text is impossible and an overlay is the only cheap way to print the number.
  The band is a thick `circle_stroke`: its **inner edge is the marker's own screen radius**, its outer
  edge half the extra diameter beyond, so the node is never hidden by its own highlight. Every ring
  reads its own **extra diameter and colour** from `NodeDisplay` (`nodes hover|selection
  diameter|color`), so it keeps its distance from the node at any zoom; a `0` diameter paints no band.
  The id has **no plate behind it** - it is lettered
  in the selection colour, so the viewport shows through. It paints into a `LayerId` on
  `Order::Background` with a clip rect of the band `PanelBands::view_area` leaves free (the same band the
  gizmo anchors in), so no ring or id can be painted over the console, the tool bar or the table; a
  node behind the camera or its centre outside that band is skipped. It is drawn after the panels and
  before the dialogs, carries no response, queues no command and asks for no redraw - the hover does
  (`select_tool` requests one when the hovered id changes). The same pass marks the node the beam tool
  is **snapped to** with the hover ring (`BeamTool::snap`, the hover colour and diameter) - a transient
  of the tool, not of `Selection`, because the pointer owns it and it is not a pick; the member being
  drawn is previewed by the creation crosshair instead (`src/ui/tool_cursor.rs`).
- **A selected beam carries its local gizmo** (`Beam::local_axes`, `local_gizmo` in the overlay):
  three arrows whose origin is the projected **start** node - `x` = the member's axis, `y` =
  `reference_axis` (the line the orientation angle turns) and `z = x × y`, so the gizmo stands
  upright at zero orientation and the angle rotates it **about x**. Each axis is `beams gizmo size`
  points long (`BeamDisplay::gizmo_size`, `8 … 120`, default 34), so the gizmo is a fixed **screen**
  size at any zoom: its world length is the one the camera draws that many points long at the
  origin, and each **tip is projected** from that world point instead of being dotted against
  `camera.basis()`. That is what keeps `x` exactly on the drawn member under a perspective view -
  the basis dot is the perspective tangent at the screen centre only, so a gizmo built from it left
  the member as soon as the view was turned and the member was off-centre. An axis pointing at the
  camera still collapses instead of lying about the depth. The axes take `gizmo::frame_color(0..2)`
  - the corner gizmo's fixed red/green/blue - a dot in the selection colour marks the origin, and a
  hovered beam gets no gizmo. It is drawn **after** the node rings so a selected start node never
  covers it. This replaced the old orientation "tick", which drew the same reference axis across
  the member's middle.
- **The selection window is a gesture that queues one `select` line** (`src/viewport/selection_window.rs`,
  `docs/commands.md` -> `select`): a left press on the **empty** view starts it (the same picker the
  click uses decides "empty"; a tool in hand, a move, a panel under the pointer and a `Ctrl`/`Alt`
  chord keep it out). A press released in place arms a **rectangle** anchored at the click; the pointer
  updates it every frame and the direction from the anchor picks the mode - pointer **left** =
  **crossing** (light green, any part inside), pointer **right** = **enclosing** (light blue, only
  wholly inside) - and the next left click validates it. A press that travels past `CLICK_TOLERANCE`
  becomes a free-form **lasso** (crossing, light green) that the release validates. While it runs
  `select_tool` stands down (it folds `SelectionWindow::is_active()` into its "something owns the
  viewport" guard), so the validating click cannot also select the object under it. The preview ids are
  rebuilt in screen space every frame (projected node centre / beam segment) and only *painted*: the
  real `Selection` changes when the validating click queues the canonical `select node … beam …` line
  (`… add` with `Shift`; `select clear` for an empty box, nothing at all without something to clear or
  under `Shift`). `SelectionWindow` is the whole state (gesture, reused lasso buffer, preview ids);
  `Esc` cancels it in `escape_tool`, and arming a tool cancels it in the system. The overlay draws the
  translucent fill under the highlights, the previews with `Emphasis/Line::Preview` (the **hover**
  look, so only validation turns a candidate into a selection), and a dashed perimeter above them
  (`Shape::dashed_line_many`); the lasso fill is **ear-clipped** by `model::triangulate` - one
  clipper, shared with the section mesh - because egui only fills convex paths; a path that crosses
  itself falls back to a fan from its first vertex. `SelectionWindowDisplay` (`[selection-window]`:
  `crossing-color`, `window-color`, `fill-opacity`) is a user setting changed by `select window …`.

- **The section editor's geometry is points and the lines between them** (`SectionDraft`,
  `SectionDisplay`): every line resolves its two ends to **points of the draft**, a point the draft
  already holds within a nanometre is reused, and a point no line uses is still a point of the
  draft - so a line always starts and ends at a point and two lines that meet share one. The degree
  of a point (`degrees`) is what the canvas reads: a point that **fewer than two lines meet** is
  drawn with a thin ring in `SectionDisplay::ring_color`, `ring_diameter` points **beyond** its
  marker, and the ring is gone as soon as a second line joins the point - it marks what the geometry
  still lacks, and `section save` refuses a lone point (`DraftError::LoosePoint`) so no ring is
  left when the section is stored. The point marker is a **world** size (`point_size`, millimetres,
  scaled by the zoom), the line and the ring are **screen** sizes (`line_width`, `ring_diameter`, in
  points), all fourteen values are user settings (`[section-editor]` in `current.toml`, `sections
  point|line|construction|ring|fill|mesh|handle …`), and the `Section view` tab of the `UI Settings`
  dialog edits them and queues their lines on `OK`. A **closed contour is highlighted**: its material
  is filled under the outline with
  `fill_color` (default `#4CF050`, RGB 76 240 80) at `fill_opacity` (default `0.40`) as soon as a
  loop closes, refreshed by every edit. The tessellation is painted in `mesh_color` (default the
  same green): every edge, plus a small square on each user (`fixed`) node only.
- **The section editor works like the 3D view** (`src/ui/section_view.rs`, `src/command`):
  one creation tool in the hand (`tool_kind: Option<SectionTool>`; a fresh draft opens with the
  line tool, `section tool <name> [on|off|toggle]` puts one down or arms the other) and **no tool =
  the selection mode**, where the canvas picks, boxes and moves. The **point tool** (`SectionTool::Point`,
  `section tool point` - never "node": that word is the 3D view's) places one point per click
  (`section point`) with a ghost marker at `NodeDisplay::ghost_opacity()`; its locks are
  `drawing_modes(snap, radius, axis_lock)`: `snap node`, `snap middle`, `snap beam` and `snap grid`
  for **every** tool that places a point (point, line, circle - the 3D point tool's own set), and
  `snap ortho` (`SectionView::axis_lock`) wherever the gesture **holds a point** - the axis runs
  through the point the step measures from. `LineTool::ortho_origin` reads `mode_origin()`
  (`vector_origin.or(first)`), so the line chain, the circle diameter/3-point picks, the arc
  3-point/centre picks, the circle radius step and the arc end/angle step all lock;
  `SectionOrigin { axis_origin, direction }` locks the symmetry's 2nd axis point. The bare
  crosshair of rotate (centre), scale (base), the offset (no origin), the fillet size (corner)
  and the radius edit (curve centre) is a `Crosshair { node, middle, curve, direction }`:
  `Crosshair::capture` reads the same object snaps a creation tool's block does, `Crosshair::aim`
  stands on the captured point (the node, then the middle, then the point along the edge) and,
  with nothing under the pointer, on `aim_axis` - the object snap wins over the ortho axis as
  everywhere else. `paint_captures` rings every capture (modifier picks, bare crosshairs, a
  move's `SectionMove::capture`). No point in hand = no lock: the point tool, the mesh tools, the
  offset's distance, an erase, an origin pick, and the rectangle's 2nd corner (`axis_lock` false -
  an axis through the first corner would collapse it). The **fillet tool** (`SectionTool::Fillet`,
  `section tool fillet fillet|chamfer`,
  `FilletTool { method: FilletMethod, first, second, size: Axis, direction }`) is a three-step
  gesture: the crosshair stands on the raw pointer and the block is one row; steps
  `FirstLine`/`SecondLine` show a `prompt_row` (`Select 1st line` / `Select 2nd line`) and a click
  picks the line under the crosshair through `pick_line` (arc-aware, 8 pt); a second line with no
  `shared_point` raises `SectionWarning::NoIntersection` on the status bar (`SectionView::warning`,
  `SectionFront::warning`) and stays on the step; step `Size` shows `Radius` (fillet) or `Distance`
  (chamfer) with the **live distance from the corner point to the crosshair**, `Enter`/click/`,`/
  `Tab`-after-typing validate with `SectionDraft::corner`, queue `section_fillet_command`
  (`section fillet <l1> <l2> <r>`) and restart at step 1, while a refused corner raises its
  `SectionWarning` and keeps the corner in hand; the ghost (`paint_corner_ghost`) draws the two
  lines cut back and the arc/stright cut. `set_tool(Some(tool))` **clears the pick** - a creation
  tool draws new geometry without a selection - after **seeding from the selection**: two
  selected lines with a shared point open the fillet at the size step (`seed_fillet`), and
  `set_fillet_method` keeps that corner in hand across a fillet/chamfer swap (`FilletTool::corner`)
  because the pick it came from is gone. `set_tool(None)` (tool down, `arm_modifier`) keeps the
  pick.
  `SectionView::round_corner` applies `Effect::SectionFillet { method, first, second, size }`
  (`section fillet`/`section chamfer`, ids 1-based), clearing pick, hover, the gesture and the
  warning and refreshing fill/axes; a refusal is a `! ` console line. `paint_draft_edge`/`paint_edge`
  draw an arc edge as a sampled polyline (`arc_points`). The line tool keeps its chain, and the
  **line in hand
  is drawn as a ghost** (`line_ghost_stroke`: the draft line's width and colour at
  `BeamDisplay::ghost_opacity()`, like the 3D beam tool's ghost member; the circle ghost uses the
  same opacity, its picked-point markers `NodeDisplay::ghost_opacity()`). The selection mode is
  the 2D twin of `select`: `pick_draft` gives the point, arc handle, line or **circle** under the
  pointer (a point wins, then a handle, then the nearer of a line and a circle - a circle is picked
  on its **circumference**, `pick_circle_at`, its centre staying a point),
  `paint_picks` draws the pick in the `NodeDisplay`/`BeamDisplay` hover/selection colours (a
  circle's circumference in the line colour at its extra width), a click
  queues `section select point|line|circle <id>` (`Shift` toggles), an empty-canvas click arms a
  `SectionBand::Rectangle` (leftwards crossing, rightwards enclosing - the `SelectionWindowDisplay`
  colours and fill) and a travelling press a `SectionBand::Lasso`, both committed as one
  `section select …` line built by `band_command` from `covered` - which reuses
  `viewport::selection_window`'s `point_in_rect`/`segment_meets_rect`/`point_in_polygon`/
  `segment_meets_polygon`, now `pub(crate)`; an arc edge is sampled with
  `arc_steps`/`arc_points` and a circle with `circle_curve` (`circle_steps`, the sagitta rule over
  a full turn), covered on the **curve**, never on its chord or bounding box. The line tool's captures follow the 3D precedence -
  **typed field > object snap > ortho mode > free plane**: `LineTool::capture` stops only at a
  locked field (`is_free`), never at the ortho lock, and `ortho_origin` answers `None` while
  `LineTool::captured` (an end, a middle or an edge held), so the aim, the block and the placed
  point are the captured object; `SectionOrigin::aim` reads the same order (captures, then the
  ortho axis - `snap grid` rounds the distance along it - then the locked fields). A **click**
  on a **picked** object starts a `SectionMove` - the press grabs it, the pointer carries it with
  the button up, and the next **press** lands it (`move_lands(pressed, fresh)`: a release never
  does; `Enter`/last `,` too) - the 3D move block's gesture:
  `aim_move` reads the object snap first (`move_capture`: node over middle over a point along an
  edge - `snap beam` - with **no exclusion**: the draft is snapped at the positions it holds, the
  geometry the move carries included, and a capture on the grabbed point itself is dropped so the
  gesture never pins at its origin), and the snap **wins over the ortho lock** as everywhere else;
  with nothing under the pointer `snap ortho` confines the move to the Y/Z axis through the
  grabbed point (`SectionView::axis_lock` is true while `grab` is in flight, `snap grid` rounds
  the distance) and the free plane (`snap grid`) otherwise; the move paints its crosshair at the
  landing point (`paint_crosshair`) and the capture ring; `SectionFields::of` gives the ortho aim
  the **one axis `Dist` whatever the input mode**; a **pointer away from the canvas is a pause**
  for every section gesture (the 3D rule): keys and clicks need `over && !on_gizmo &&
  !menu_was_open` (`here.is_some()`), a press or a lasso released away is dropped, and nothing
  validates off the canvas; the
  block asks `Dist`/`θ` (free), `ΔY`/`ΔZ` (captured) or one axis `Dist` (ortho), the geometry is
  previewed at the ghost transparency (`paint_move_ghost` draws `SectionDraft::move_plan`, the
  very plan the move applies - an arc end moved refits its arc through the old midpoint). A press
  on an **arc handle** grabs it at once (`SectionPivot::{ArcMiddle, ArcCenter}`, no selection
  first; its hover ring is the feedback): a press on a **picked circle** grabs it at its centre
  (`SectionPivot::Circle(id)` - the moved set carries the centre, so the circle travels with it);
  `paint_move_ghost` draws `arc_handle_plan` and the
  handle at its target, the landing queues `section_arc_handle_command` (`section arc line <id>
  middle|center <y> <z>`), `move_exclusions` keeps the gesture's own points and handles off the
  `snap node` captures (`nearest_node_excluding`), and `paint_draft` draws the handles
  (`paint_handle`: a diamond at the arc middle, a cross at the circle centre, in the user's
  `sections handle size|color`); `LineTool::capture` / `SectionOrigin::capture` use
  `SectionDraft::nearest_node`, so `snap node` takes a handle like a draft point. The landing click
  queues one `section move by <dy>
  <dz>`. The canvas context menu offers `Move` (`section move`, arming the `SectionOrigin` pick:
  `Select Origin` with live `Y`/`Z` fields, node/middle/beam/grid captures and typed locks, then
  `SectionMove::grab_origin` starts the move with `SectionPivot::Origin`) and `Delete` (`delete`)
  while something is picked, and `Close contour` while nothing is; below a separator both shapes
  carry `Save section` / `Save to library` (disabled while the draft cannot be saved), then a
  separator and `Center on CoG` (`section center cog`), enabled while a closed contour
  encloses an area (`SectionReport::of(draft).measurements.is_some()`), then `Zoom All`
  (`section zoom all`), enabled while the draft holds anything (`SectionMenuState::fittable`);
  a **double click of the middle mouse button** on the canvas queues the same line
  (`middle_double_click_zooms`, `Response::double_clicked_by(PointerButton::Middle)`).
  `section close` closes the
  chain of the **last** line by connecting its two degree-1 open ends (`closing_line`,
  `chain_walk`), so a line deleted from a closed contour is put back between the points it left
  open. During the
  move `!`/`@`/`#` queue `input polar|relative|absolute` - the session's `InputMode`, stamped on
  the running move (`SectionFields`: polar `Dist`/`θ`, relative `ΔY`/`ΔZ`, absolute `Y`/`Z` of
  the origin), overriding the aim geometry's layout - except under `snap ortho`, whose axis aim
  keeps the one `Dist` (the keys still set the session's mode, and `set_vector_mode` only
  restarts the fields when the layout really changes) - and the same keys queue the mode while a
  creation tool is armed, where it reads the **next point of every point picker** (`LineFields`:
  `Dist`/`θ`, `ΔY`/`ΔZ` or `Y`/`Z` from the point just placed - the line's far end, the
  rectangle's second corner, the later points of a circle or an arc, the centre and end picks of
  the start-centre arcs; `Auto` keeps the ortho field, `From start` or `Y`/`Z`; the circle's
  `Radius` step and the arc's `Angle` step keep their own fields); the system drains
  `KeyboardInput` into a `FrameKey` buffer so the modes read the layout's produced character and
  the other blocks read the same strokes.
  `SectionSelection { points, lines, circles }` names **indices into the draft** and `moved` adds
  both ends of every picked line **and the centre of every picked circle** - so every modifier
  (move, rotate, scale, symmetry, copy, offset, delete) acts on a picked circle through the same
  moved set, its radius kept by a move or turn, scaled by a scale, copied at `radius + d` by an
  offset; the command line spells the ids 1-based (`section_select_command`, points then lines
  then circles). Nothing of it is
  undoable: the draft is transient. `Esc` cancels an origin pick, a move or a box
  (`SectionView::cancel_gesture`, no command) and otherwise queues the line the front view's
  `SectionView::escape_command` names (`escape_tool`): the radius edit, modifier or creation tool
  in hand goes down through its `… off` line and, with **nothing in hand**, a non-empty pick is
  cleared with `section select clear` (`SECTION_CLEAR_SELECTION`) - a first `Esc` leaves the tool,
  a second empties the selection, the 3D view's `select clear` twin.
  `Delete` queues the global `delete` (`delete-selection`), which `SectionSnapshot::front`
  (`SectionView::is_front`, the tile gave the editor a pane) routes to the draft: it removes the
  pick as `Effect::SectionRemove { points, lines, circles }` → `SectionView::remove` →
  `SectionDraft::remove` (a removed point takes the lines through it and the circles centred on
  it, a picked circle goes **without its centre point** like a picked line without its ends;
  survivors renumber, the pick is cleared, the fill refreshed, the axes put away) and prints
  `N points and M lines removed` / `1 point, 1 line and 2 circles removed`
  (`section_removal_text`); nothing picked prints `NO_SECTION_SELECTED`. `section erase` names a
  third group, `circle <id>…`, and `section select` a third group `circle <id>…`.
  Every outline edit - `push_line` (`section line`, `section close`), `push_point`, `push_circle`
  (`section circle …`), `move_points`, `round_corner` - ends with
  `SectionView::resolve_intersections` → `SectionDraft::resolve_intersections` (`Vec<Split>`): a
  point on an edge (line or arc) splits it (`line split at (…)`), two crossing edges (line/arc
  pairs, both crossings of two arcs) get a point and are split there (`lines cross at (…): point
  added, both lines split`), an edge crossing a circle is cut at its circumference (`circle
  crossed at (…): point added, line split`), two crossing circles are cut into arcs (`circles
  cross at (…) and (…): points added, both circles cut into arcs`) - printed by
  `command/mod.rs::split_lines`; a split renumbers lines, so the pick/hover/move origin go; the
  view methods return `Vec<Split>` (`round_corner` `Result<Vec<Split>, CornerError>`), while
  `restore_draft`, `open_section`, `remove` and `center_on_centroid` never resolve. `as_circle`
  only recognises the canonical two half-turns of `circle_loop` (vertices `centre ± (r, 0)`), so a
  cut circle reloads as arcs.
- **The section editor's modifiers act on the pick, each as a command first**
  (`SectionModifier { Move, Rotate, Scale, Symmetry, Copy, Offset, Erase }` in
  `src/command/mod.rs`, `section <modifier>` bare = arm, `section rotate <cy> <cz> <angle>`,
  `section scale <by> <bz> <factor>`, `section symmetry <y1> <z1> <y2> <z2>`, `section copy by
  <dy> <dz>`, `section offset <distance>` (mm, signed: negative inner / positive outer),
  `section erase [point|line <id>…]`, `section <modifier> off` - `Effect::SectionArm(SectionModifier)`,
  `SectionModifierOff`, `SectionRotate`, `SectionScale`, `SectionSymmetry`, `SectionCopy`,
  `SectionOffset`; `section erase` with a pick is `delete_section_selection`'s own
  `SectionRemove`). A bare form is refused on an **empty draft** (`NO_SECTION_GEOMETRY`); with
  nothing picked it prints `select the items to move|rotate|scale|mirror|copy|offset|erase`
  (`section_arm`) and `arm_modifier` parks the gesture in its ***select items* step**
  (`SectionView::selecting_for: Option<SelectingFor>`): the canvas keeps its pick mode (click selects or un-picks a
  picked object, `Shift` toggles, box/lasso) with the crosshair and the `Select items` prompt
  (`Fields::Prompt`, `cursor_select_items`), the press never grabs a move, and `Enter`
  (`FrameKey::Stroke(Stroke::Place)`) confirms the pick - `hand_over_modifier` then starts the
  gesture's own first step, or answers `delete` for the erase gesture (the canvas writes the
  command). `SelectingFor::Construction(ConstructionAction)` is the same step for the
  construction toggle (`section construction on|off|toggle` with nothing picked,
  `Effect::SectionConstructionSelect`): `arm_construction` parks it, `confirms_selecting` needs a
  picked **line or circle** (points confirm a modifier only), `Enter` queues
  `action.command()` (`section construction on|off|toggle`) again with the pick in place, and
  `Esc` queues `section construction cancel` (`Effect::SectionConstructionCancel`,
  `cancel_construction`). The canvas holds one gesture at a time (`SectionView::arm_modifier` /
  `cancel_modifier` / `modifier()`, `ModifierEdit { Rotate(RotateEdit), Scale(ScaleEdit),
  Symmetry(SymmetryEdit), Offset(OffsetEdit) }`, the move and the copy on `SectionMove` +
  `SectionMoveKind::{Move, Copy}` with `copy_origin`): the point a modifier asks for is the
  `SectionOrigin` pick (`Y`/`Z` fields, snaps, typed locks), `Angle`/`Factor`/`Dist` read the raw
  pointer (`Fields::Pick`/`Fields::Value`, `modifier_fields`), the ghosts come from the model
  plans (`paint_transform_ghost`, `paint_copy_ghost` - the offset's ghost is its `CopyPlan` too -
  `paint_ghost_axis` for the dashed symmetry axis and rotate reference ray, `paint_modifier_ghost`).
  Rotate's angle is the signed sweep from the ray *centre → first picked point* to the crosshair
  wrapped to (−180, 180°]; scale's live factor is `|crosshair − base| / R` with `R` the furthest
  picked point from the base (`scale_reference`); symmetry mirrors a **copy**; the offset's `Dist`
  is `draft.offset_distance` at the pointer (`offset_distance` in `section_view.rs`, mm): the
  signed distance from the nearest picked line, arc edge or circle, so the side of the pointer
  flips inner and outer at once. Every edit goes through
  `record_draft_change` (undoable, splits resolved, axes put away; an `OffsetError` is printed as
  a `LogKind::Error` line and records nothing) and the status bar names the gesture
  (`SectionFront::modifier` → `status_moving|rotating|scaling|symmetry|copying|offsetting|deleting`;
  `SectionFront::construction` → `status_construction` for the toggle's select step, which is no
  modifier; `SectionFront::density` → `status_local_density` for the local-density gesture - its
  select step and its `Factor`/`Distance` fields).
  `Esc`: the *select items* step queues any modifier's own `off` line - or
  `section construction cancel` for the construction toggle - as do rotate/scale/
  symmetry/offset; a move or a copy in flight is dropped without a command like the 3D move; with
  nothing in hand the next `Esc` clears the pick (`section select clear`).
- **The section properties are derived from the closed loops, never stored**
  (`model::section::report`, `SectionDraft::closed_loops`): the draft peels its free ends (a line
  whose point meets one line) and its junctions away, so a closed loop with a dangling line still
  measures while a chain being drawn is left out; a short second loop (a hole) updates the numbers
  as soon as it closes. `SectionReport { measurements, open }` is recomputed on demand
  (`SectionView::report`, the sidebar's `PaneData::section_report`) - a pure read, no cache. Units
  follow the section's largest extent (50 mm switches to cm), the centroid stays in mm, and
  `format_grouped` gives two decimals with a `,` thousand separator. `section axes [on|off|toggle]`
  (view effect `SectionAxes(bool)`, `SectionSnapshot::axes`) arms the canvas' local gizmo
  (`paint_principal_axes`: `u` in `frame_color(0)`, `v` in `frame_color(1)`, fixed screen length
  at the centroid, each lettered `u`/`v` `AXES_LABEL_GAP` past its tip in the axis colour);
  every real draft edit clears `SectionView::axes`, so the gizmo never outlives
  the outline it describes. `section center cog` (`Effect::SectionCenter`) calls
  `SectionView::center_on_centroid()`: the centroid within `CENTRED_TOLERANCE` (1 nm) is the
  "already centred" no-op, otherwise `SectionDraft::translate(-centroid)` moves every point (arc
  and circle centres included) and `TessellationSettings::translate` the sites and forced
  vertices, `refresh_outline` rebuilds the mesh, the axes go away, and the dispatcher prints
  `centred on its centroid - moved by (…)` in mm. Nothing turns, so area, moments and `α` are
  unchanged and the `CoG y`/`CoG z` read-out becomes `0.00 mm`. `section zoom all` (view effect
  `SectionZoomAll`, `SectionSnapshot` non-empty) calls `SectionView::zoom_all()`, which fits the
  camera with `View2d::fit_to` to `draft_bounds` (points, straight/arc edges, circles and
  construction objects, millimetres; `arc_bounds` adds the cardinal points of an arc's circle on
  its sweep) in the pane's rect - `FIT_MARGIN` 8 % of the pane a side, roll kept, `FIT_MIN_EXTENT`
  10 mm for a degenerate box - and `report_zoom_all` prints `fitted the section view - zoom … pt/mm,
  centred on (…)` or `! the section view is not shown - bring its tab to the front` (`NoPane`);
  never on the undo history.
- **The status bar names the tool of the view in front** (`tool_readout`, `SectionFront`): the
  section editor's point/line/circle/fillet tools and its selection mode read `Creating Point`/
  `Creating Line`/`Creating Circle`/`Creating Fillet`/`Select`, a move `Moving` (the 3D tools keep
  `Creating Node`/`Creating Beam`); behind the 3D view the editor says
  nothing. `SectionFront::warning: Option<SectionWarning>` (from `SectionView::warning`) is shown
  right after the tool read-out in `chrome::warning(background_frame)` while the editor is in
  front - `NoIntersection`/`NotStraight`/`NoCorner`/`NotPositive`/`TooLarge`, translated by
  `Translations::section_warning`. `bar_warning` puts the **name dialog's** warning ahead of it
  while the dialog raised one: `SectionNameDialog::warning(t)` (`The section needs a name` / `A
  section name cannot contain a double quote`) is shown whatever view is in front, because the
  dialog is modal and drawn over the bar's frame (the dialog system runs after `status_bar` in the
  pass and writes `RequestRedraw` when the warning changes). The `Geometry` icons read the armed
  tool (`PaneData::section_tool`) and queue its `section tool <name> toggle`.
- **A section's inside is decided by containment, and its mesh is derived**
  (`model::section::region`, `model::section::mesh`, `model::triangulate`): the loops of a drawn
  contour nest by the **even-odd
  depth** of one of their own corners, so a hole is found whichever way it was drawn and an island
  inside a hole is a second solid part; the stored loops are normalised (outlines counter-clockwise,
  holes clockwise) for the closing-form property integrals. Holes are cut by **bridges** - a segment
  that touches neither the outline nor another hole, spliced with copies of its two ends - and the
  merged ring is ear-clipped. `SectionMesh` is never stored: `closed_material` derives the
  highlight from the closed loops on every edit (`paint_fill`), and
  `boundary_edges` (single-use edges minus the coincident bridge pairs) is the boundary the stress
  phase will impose `φ = 0` on.

- **The FEA mesh is the tessellation, not the fill's ear-clip** (`src/model/section/tessellation.rs`,
  `spade` 2.15.1 - MIT/Apache-2.0, the only new dependency, `robust` its one new transitive crate):
  `Tessellation::of(&Regions, &TessellationSettings)` meshes each solid part into a constrained
  Delaunay triangulation refined to a 25° minimum angle (25, not 28: a higher target makes spade's
  refinement cascade - a denser input came out with fewer nodes - `RefinementParameters::
  exclude_outer_faces` drops the outside **and the holes** when there is no construction curve, no
  `keep_constraint_edges`, so long boundary segments are split; `with_min_required_area`
  `0.001·smallest²` (tiny, so refinement can fix slivers), `with_max_additional_vertices` the
  remaining budget and **no** `with_max_allowed_area`; `refinement_complete == false` is `TooDense`,
  never a partial mesh). The mesh is **unstructured (RDM7 look)**: the boundary is **marched**
  along each edge at the **local** target length of the size field where it stands (`sample_edge`
  steps by `size_at(point)` along the line / by `size_at(point)/radius` capped by the sagitta
  `MESH_CHORD` on an arc, `MAX_EDGE_STEPS` 4096), so a densified line is fine along its whole
  length, while the lines meeting a densified point are fine only near it and grade back to the
  global length - an earlier version sampled a whole edge at the min of the field at its ends
  and midpoint, which made a densified corner refine its adjacent lines end to end; interior seeds
  are **sparse**
  (`SEED_SPACING = 1.5`, a cell of 1.5·h across, `SEED_INSET = 0.3·h` off the boundary) and
  **lightly jittered** (`SEED_JITTER = 0.2`, splitmix64 hash of the cell's bits - no
  `RandomState`, deterministic; gentle enough to read a little more regular), user `fixed` vertices
  are forced, and `triangulate_region` loops up
  to `MAX_REFINE_PASSES = 16`: spade `refine` (angle only) → `area_candidates` (one point per kept
  face with `area > (√3/4)·h(centroid)²`: circumcentre when inside the material, boundary and
  construction-chain clear >0.5·h and no vertex within 0.35·h, else centroid with a 0.2·h margin;
  candidates deduped at 0.25·h) → `cdt.insert` (splits a constraint only if it lands on it, which
  the margin avoids) → repeat while anything was inserted; pass cap hit → `Invalid`;
  `cdt.num_vertices()` against the budget → `TooDense`. **Construction curves are constraints of
  the refinement**: the sampled chains go in right after `try_bulk_load_cdt` (before the loop),
  routed through every existing vertex within `VERTEX_WELD` = 1 nm (a crossing on a boundary vertex
  would otherwise differ by 1 ulp and leave a zero-area triangle), and seeds/candidates keep
  `CONSTRAINT_INSET = 0.35·h` off them - the curve is a fixed edge to the refinement (an
  encroaching circumcentre is not inserted, the segment is split instead), so no triangle crosses
  it and no flat sliver is left along it (a sliver's circumcentre lies across the constraint, so
  post-hoc refinement could never remove it). With a chain present spade runs with
  `exclude_outer_faces(false)` - its peeling counts constraint crossings, so an internal slit or
  closed loop flips parity and marks material faces outer; outer/hole faces are then refined too
  and dropped by the `rings_contain` face selection, costing vertices a hollow section would
  otherwise keep free. Every kept triangle is checked to lie in the material (`rings_contain`) and
  to sum to the region's exact area (`perimeter·MESH_CHORD·2` allowance, factor 4 in `validate`).
  `spade` never leaks out of the module. The size field
  `h(p) = min(H, site.size + (H - site.size)·clamp(d/radius, 0, 1))` - the same ramp over the
  distance to a **density curve** (`SizeCurve`, `polyline_distance`; `densify` adds a site per
  picked point and a curve per picked line/arc/circle-half at `size/factor`),
  `radius = distance · the **global** size` - the distance the gesture asks for after the factor
  (`Distance` field, `DENSITY_DISTANCE` = 6 by default: a 30 mm zone at the default 5 mm whatever
  the factor; `section mesh density <factor> <distance>` sets it on the line; a local-length
  radius shrank to 2 mm at x10);
  `refine_node`/`add_node` halve the local length (or take a typed one, floor
  `MIN_SIZE` 0.1 mm) and force the vertex; `remove_node` drops the nearest edit (a curve too);
  `prune` drops the **unattached** edits outside the material after an outline edit (an attached
  edit is never pruned). **A density edit stays attached to the draft object it was placed on**
  (`DensityTarget`: `Point(id)` / `Line(id)` / `Circle { id, half }`, transient - never in the
  project file; `section save` calls `detach_density` on the stored mesh): `SectionView::
  mesh_from_draft` calls `SectionDraft::reattach_density` before every build, so a moved/dragged/
  rotated/scaled/mirrored point, line, arc edge, circle or a re-radiused one carries its density
  along; `SectionDraft::remove` remaps targets, `split_line_at` -> `TessellationSettings::
  split_line` (both halves keep the edit, later line ids +1), `cut_circle_through` -> `cut_circle`
  (the edit goes onto every arc, later circle ids -1), an edit whose object is gone is dropped
  (`DensityShape` answers `None`), copies/offsets start without density. The mesh is **derived from the draft's closed
  loops** while it belongs to the draft (`SectionView`: built by `refresh_outline` the moment a
  contour closes and rebuilt by every edit, `None` while nothing is closed, painted by `paint_mesh`
  unless the mesh eye hid it), and **stored** once `section save` turns
  the draft into a `Section` (`shape = "custom"`, `Section::new_custom`, `[sections.mesh]` and
  `construction` in `PROJECT_VERSION = 4`); `section edit <id>` rebuilds the draft from the
  section's loops (arc edges via `push_edge`, a circle loop via `push_circle`), its construction
  curves via `push_construction_edge|circle` (a two-half-turn arc pair folds back into a circle)
  and restores mesh + settings. The draft's construction objects are the tessellation constraints
  (`section construction [on|off|toggle|cancel]`, `Effect::SectionConstruction`, one draft undo
  entry; nothing picked parks in the select items step);
  the contour never reads them. A stored
  mesh is validated on load (`Tessellation::validate`); a custom section's `J`/`ky`/`kz` are
  `Method::Pending` until the torsion FEM on the mesh lands.

- **Fullscreen background material**: one clip-space triangle (`z = 0` = far plane in reverse-Z) with
  `cull_mode = None`, `NoFrustumCulling` and `NotShadowCaster`; four linear corner colours cover solid
  and gradient modes in a single draw call.
- **Infinite ground grid** (`src/viewport/grid.rs`, same fullscreen-triangle pattern): the matrix the
  grid unprojects with is **the camera's own `clip_from_view`** (`grid_matrix`, uploaded by `sync_grid`
  in `PostUpdate` after `CameraUpdateSystems` and `EguiPostUpdateSet::EndPass`), never one rebuilt from
  the window: the beams render with the camera's pane-aspect matrix, and a window-aspect grid visibly
  broke the parallelism of a parallel view. The fragment stage unprojects its own pixel with the *inverse* clip-from-world matrix, intersects the `z = 0`
  plane and shades the grid in world space, writing the plane's real `@builtin(frag_depth)` so opaque
  geometry occludes it correctly. Do not replace it with a big quad: a finite plane shows its edge and
  the fade must be per pixel. **A parallel camera starts its rays on the plane through the camera**:
  the unprojected point is moved back along `forward` by `dot(point - camera, forward)`, which removes
  only the depth the projection's near plane inserts. Never stand the ray on the camera's `z`
  (`vec3(point.xy, camera.z)`): that removes the vertical part of the offset and leaves the rest, so the
  plane is **sheared** - cells become parallelograms and the axis lines leave the world axes - the moment
  the view is grazing (`view projection parallel` in a tilted view). A top view hides it (its view
  direction has no x/y), so any test of the pixel-to-plane mapping must tilt the camera. Line width and
  the level fade are driven by `fwidth` of the cell
  coordinate - one pixel in cell units - so lines stay ~1 px and a level dissolves only where its cells
  do; that is why a top/parallel view is crisp to the screen edge while a grazing view fades at the
  horizon. All derivatives are taken before the "missed the plane" case is turned into a transparent
  fragment (never `discard` before a `fwidth`). **Each level replaces the fainter one** (`replaces()` in
  the shader): a major line hides the minor line it sits on and an axis line hides both greys, so the
  colour the user picked for a level is the colour actually drawn instead of a blend with the level
  below. **One fade drives every level**: `screen_fade()` uses the density of the *minor* cells (so the
  major lines dissolve with them, not later) and the uniform's `cells.z` is the user's fading distance,
  measured along the view (`hit.w`), so a top view has a constant depth and never fades while a grazing
  view dissolves at the configured distance. `GridUniform`'s field order is mirrored by the WGSL
  struct and compared by a unit test, like the background's bind-group check.
- **Grid settings are split by owner**: `GridSettings` (`visible`, `scale`, `subdivision`, `fade`,
  `colors`) is the one resource the renderer draws from, but only `fade` and `colors` (`GridLook`: the
  fading distance and the two greys) are *user* settings in `[grid]`; the visibility, cell size and
  subdivision count describe the model's ground plane, so they are **project** state - session-only
  today, to be written by `io/` with the project file. Never move them into `settings.toml`. The axis
  lines are not settings at all: `X` stays red and `Y` stays green (constants in `viewport::grid`), so
  no command or tab exposes them.
- **Units are project state, not user settings** (`UnitSettings` in `src/app/settings.rs`): it owns the
  model's length (`m`/`cm`/`mm`), angle (`deg`/`rad`) and force (`N`/`daN`/`kN`) display units, defaulting
  to `m`/`deg`/`kN`. Like the grid's project fields it is **session-only** and never written to
  `current.toml` - `io/` will persist it with the project file. The `units` command edits it (bare form
  prints the three canonical lines; `units length|angle|force <unit>` sets one family; `units dialog`
  opens the dialog) and the `Settings ▸ Units…` dialog (`src/ui/units_dialog.rs`, draggable via
  `modal_drag`) queues those same lines on `OK`. The status bar reads them back on its right edge
  (`Unit: m | rad | kN`) and a click there queues `units dialog`, so the read-out is also the shortcut to
  the dialog. The SI symbols are the command tokens, so they are
  **not** translated (only the dialog's field labels and the status bar's `Unit:` word are).
- **Error strategy**: subsystem/lib code returns `Result<T, E>` with `thiserror` enums and
  `?`; only the binary/application boundary uses `anyhow`. No `.unwrap()`/`.expect()`
  outside tests.
- **Frame discipline**: pre-allocate buffers at startup, reuse via `.clear()`; no heap
  allocation in per-frame update/render paths; every motion scaled by `dt`.
- **Type-driven domain**: enums / type-state for units, load kinds, boundary conditions
  and solver stages so invalid states cannot be represented.
- **Plugin interface (planned)**: versioned, documented trait + boilerplate + example.
  Python scripts first, native dylib modules later. Plugin API is `pub`; internals stay
  `pub(crate)`.

## Critical paths

1. Input (egui widget / console prompt) -> `CommandRequest` -> `dispatch_commands` ->
   `Effect` -> resource write + `CommandLog` lines -> derived state refresh -> `RequestRedraw`.
2. Model change -> solver request (state) -> assembly -> solve -> results resource ->
   UI/viewport read the results.
3. Startup: App builder -> minimal plugin set -> window + camera + grid -> egui context
   -> settle into idle sleep.

## Resource layout (`res/`)

- **One root only**: `AssetPlugin { file_path: asset_root() }` (`ASSET_ROOT` in `src/app/mod.rs`).
  Runtime paths are relative to it (`icons/gui/mesh.png`). Never introduce a second `assets/`
  folder; packaged builds ship `res/` next to the executable.
  `asset_root()` returns an **absolute** folder - `res/` beside the executable when it exists,
  otherwise (debug builds) the workspace `res/`. A *relative* `file_path` looks for `res/` beside the
  executable when the process was not started by `cargo run`, which is why a directly launched dev
  binary used to fail every shader load (`Path not found: target/<profile>/res/shaders/…`).
- `res/icons/app/png/rfea_<size>.png` is the master PNG set; `rfea.ico` and `rfea.icns` are
  **generated** by `src/bin/gen_app_icons.rs` (`cargo run --bin gen_app_icons`) - never hand-edit.
- Windows: `build.rs` (`winresource`) embeds `rfea.ico` + version info into the exe (Explorer,
  taskbar, Alt+Tab); the title-bar icon is applied at runtime by `src/app/icon.rs` from an
  `include_bytes!` PNG (works from any CWD, `ICON_SMALL` only).
- Linux: X11 uses the runtime `_NET_WM_ICON`; Wayland resolves it through
  `res/packaging/linux/rfea.desktop` and the app id `rfea` (`WINDOW_APP_ID`). macOS: `.app` bundle only.
- `res/i18n/<code>.toml`: translations, **compile-time only**; `en.toml` is the canonical key set.
- `res/shortcuts/default.toml`: the **default keyboard shortcuts** of the build. Read-only (the
  application never writes it) and compiled in with `include_str!` by the test that compares it with
  `ShortcutAction` - the user's own file is `shortcuts.toml` in the settings folder.
- Install/regeneration details live in `res/README.md`, `res/i18n/README.md` and `res/packaging/README.md`.

## Conventions

- Visibility: `pub(crate)` by default; `pub` only for documented public/plugin API.
- Units: SI internally; conversion only at IO/UI boundaries.
- No `unsafe` without a `// SAFETY:` justification comment.
- Doc comments (`///`) with `# Errors` / `# Panics` on all public items.
- Scans start in `src/`, `res/`, `docs/` or `memory-bank/`; `target/` and `Cargo.lock` are never read
  or searched (`.clinerules/00-ignore-folder.md`). Dependency facts from `Cargo.toml`, resolved
  versions from `cargo tree`.
