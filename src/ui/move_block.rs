//! The move block: the fields of the graphical move, beside the point the selection would land on.
//!
//! The gesture has **two stages**. The context menu's `Move` arms the **origin pick** first: the
//! pointer is replaced by the creation crosshair and the block asks for the one point the move
//! measures from - `Select Origin`, with the live `X`, `Y` and `Z` fields of the point the
//! crosshair stands on, typable and lockable exactly like the creation crosshair's fields. The
//! origin is taken from the `snap node`, `snap middle`, `snap beam` and `snap grid` locks, or from
//! whatever the user types. Once it is picked, the second stage runs:
//!
//! While a node of the selection - or a selected member, grabbed by its middle - is in the gesture
//! (`crate::viewport::move_tool`) the pointer is replaced by the creation crosshair standing on the
//! point the **grabbed point** would take, and the block beside it names the gesture (`Move`) and
//! asks for it in the language of the geometry that aimed it:
//!
//! - **free** (`Plane`): `Dist`, the distance from the grabbed point, and `θ`, its angle from the
//!   `+X` axis in the horizontal plane. `Dist` takes the keystrokes first; `,` (or `Tab`) locks it
//!   and hands over to `θ`, so a typed `2 , 45` puts the node two metres away at forty-five degrees
//!   while the pointer keeps turning the angle it has not locked.
//! - **snapped** (`Snapped`): `ΔX`, `ΔY`, `ΔZ`, the vector from the grabbed point to the node or
//!   member middle the pointer captured.
//! - **ortho** (`Axis`): one field named after the sign and the axis the pointer runs along -
//!   `+ΔX`, `-ΔY`, `+ΔZ`, … (the sign is the side of the grabbed point, the letter the axis) -
//!   holding the signed distance along that world axis, so the other side of it is a negative
//!   number.
//!
//! The fields are **live and typable**, exactly like the creation crosshair's: a value overtyped
//! wins over the pointer for that field only, `Backspace` erases, and `Enter`, a left click or `,`
//! on the last field validates the move. Validating queues **one**
//! `model node move by <dx> <dy> <dz>` - the very line the user could type - and ends the gesture;
//! a displacement of zero queues nothing, because there is nothing to move.
//!
//! The block never changes the model: it publishes the displacement it read into
//! [`MoveTool::delta`], which is what the ghost (`crate::viewport::move_tool`) previews, and the
//! command bus is what moves the nodes.

use bevy::ecs::system::SystemParam;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::MouseButton;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::PanelBands;
use super::tool_cursor::{
    Axis, BLOCK_GAP, BLOCK_WIDTH, CROSSHAIR_GAP, ROW_GAP, Stroke, anchor, block_size, field_row,
    fresh, mode_key_of, paint_crosshair, pointer_in_window, screen_point, stroke_of, types,
};
use crate::app::input::UiPointerCapture;
use crate::app::settings::{CursorDisplay, FontSettings, GuiColors, InputMode, UnitSettings};
use crate::command::{CommandRequest, input_command, node_move_by_command};
use crate::i18n::Language;
use crate::model::units::{format_angle, format_length, parse_angle, parse_length};
use crate::viewport::{
    AimConstraint, AxisDirection, Kind, Live, MoveMode, MoveTool, OrbitCamera, ViewProjection,
};

/// Id of the egui layer the crosshair of the move is painted in.
const LAYER_ID: &str = "rfea_move_crosshair";

/// Id of the area the block of fields is laid out in.
const AREA_ID: &str = "rfea_move_block";

/// Id of the area the origin pick's block of fields is laid out in.
const ORIGIN_AREA_ID: &str = "rfea_move_origin_block";

/// How many rows the origin pick's block has: `Select Origin` and the three coordinates.
const ORIGIN_ROWS: f32 = 4.0;

/// The letters the coordinate fields are labelled with - the origin pick's point and the `#`
/// absolute mode's position.
///
/// Axis letters are not translated: `X`, `Y` and `Z` are the same in every language.
const ORIGIN_AXES: [&str; 3] = ["X", "Y", "Z"];

/// The letter the angle of the free plane is named with.
///
/// A geometry symbol, not a word: `θ` is the same in every language, like the axis letters of the
/// crosshair and the SI symbols of the units.
const THETA: &str = "θ";

/// The letters the snapped mode's three fields are named with.
///
/// `Δ` is the Greek capital delta - "the change of" - so the fields read as the vector the selection
/// travels, not as a position. Symbols, so they are not translated.
const DELTAS: [&str; 3] = ["ΔX", "ΔY", "ΔZ"];

/// How many rows the block has while the selection is on the free plane: the name and two fields.
const PLANE_ROWS: f32 = 3.0;

/// How many rows the block has while it asks for the three deltas: the name and three fields.
const SNAPPED_ROWS: f32 = 4.0;

/// How many rows the block has while the ortho lock aims it: the name and one field.
const AXIS_ROWS: f32 = 2.0;

/// Which fields the move block shows, and how they are read back into a displacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveFields {
    /// `Dist` + `θ`: the horizontal plane through the move origin - the free plane, or `!` polar.
    Plane,
    /// `ΔX`, `ΔY`, `ΔZ`: the vector relative to the origin - a capture, or `@`.
    Relative,
    /// `X`, `Y`, `Z`: the absolute position of the origin after the move - `#`.
    Absolute,
    /// One signed distance along the ortho axis (`snap ortho`).
    Axis,
}

impl MoveFields {
    /// The fields `input` asks for over the geometry that aimed the move (`aim`).
    ///
    /// `Auto` follows the aim; a manual mode (`!`, `@`, `#`) overrides the aim's own
    /// presentation, so the fields stay what the user chose whatever snapping mode is on.
    fn of(input: InputMode, aim: MoveMode) -> Self {
        match input {
            InputMode::Polar => Self::Plane,
            InputMode::Relative => Self::Relative,
            InputMode::Absolute => Self::Absolute,
            InputMode::Auto => match aim {
                MoveMode::Plane => Self::Plane,
                MoveMode::Snapped => Self::Relative,
                MoveMode::Axis => Self::Axis,
            },
        }
    }

    /// How many fields the layout uses.
    fn field_count(self) -> usize {
        match self {
            Self::Plane => 2,
            Self::Relative | Self::Absolute => 3,
            Self::Axis => 1,
        }
    }

    /// What field `index` holds.
    fn kind(self, index: usize) -> Kind {
        match (self, index) {
            (Self::Plane, 1) => Kind::Angle,
            _ => Kind::Length,
        }
    }

    /// The live number field `index` reads while the user has not typed over it.
    fn live(self, index: usize, live: &Live, origin: DVec3) -> f64 {
        match self {
            Self::Plane if index == 0 => live.distance,
            Self::Plane => live.angle,
            Self::Relative => origin_coordinate(live.offset, index),
            Self::Absolute => {
                origin_coordinate(origin, index) + origin_coordinate(live.offset, index)
            }
            Self::Axis => live.along,
        }
    }
}

/// Which gesture the block's fields belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockMode {
    /// The move's origin pick: the `X`, `Y` and `Z` coordinates of the point the crosshair stands
    /// on.
    Origin,
    /// The move itself, in the layout the vector mode and the aim geometry ask for.
    Move(MoveFields),
}

/// The fields of the move block: the values typed into them, and the gesture they were seeded for.
///
/// Widget-owned transient state like the creation crosshair's entry: nothing here is persisted,
/// undoable or a setting, and the move it describes leaves as one queued command.
#[derive(Resource, Debug)]
pub(crate) struct MoveBlock {
    /// The gesture the fields belong to. A change restarts them, because they mean something else -
    /// the origin's three coordinates, two polar values, three deltas, three positions or one
    /// distance.
    mode: Option<BlockMode>,
    /// The fields, left to right.
    fields: [Axis; 3],
    /// How many of them the mode uses.
    len: usize,
}

impl Default for MoveBlock {
    /// No gesture, so no fields: the origin pick or the first grabbed node seeds them.
    fn default() -> Self {
        Self {
            mode: None,
            fields: fresh(),
            len: 0,
        }
    }
}

impl MoveBlock {
    /// Seeds the three coordinate fields of the origin pick; a change of gesture throws the typed
    /// values away.
    fn seed_origin(&mut self) {
        if self.mode == Some(BlockMode::Origin) {
            return;
        }
        self.mode = Some(BlockMode::Origin);
        self.fields = fresh();
        self.len = 3;
    }

    /// Seeds the fields for the move aimed by `aim` - in the layout the session's input `mode`
    /// asks for; a change of layout throws the typed values away.
    ///
    /// The input mode is a session setting, not part of the gesture, so a new gesture keeps the
    /// layout the user chose: only the fields themselves are fresh.
    fn seed_move(&mut self, aim: MoveMode, input: InputMode) {
        let fields = MoveFields::of(input, aim);
        if self.mode == Some(BlockMode::Move(fields)) {
            return;
        }
        self.mode = Some(BlockMode::Move(fields));
        self.fields = fresh();
        self.len = fields.field_count();
    }

    /// Forgets the entry: the next gesture starts from a fresh set of fields, in the session's
    /// input mode.
    fn forget(&mut self) {
        self.mode = None;
        self.fields = fresh();
        self.len = 0;
    }

    /// The index of the field taking the keystrokes: the first one that is not locked.
    fn entering(&self) -> Option<usize> {
        self.fields[..self.len]
            .iter()
            .position(|axis| !matches!(axis, Axis::Locked(_)))
    }

    /// What field `index` holds.
    fn kind(&self, index: usize) -> Kind {
        match self.mode {
            Some(BlockMode::Move(fields)) => fields.kind(index),
            _ => Kind::Length,
        }
    }
}

/// One coordinate of `point`, by field index.
fn origin_coordinate(point: DVec3, axis: usize) -> f64 {
    match axis {
        0 => point.x,
        1 => point.y,
        _ => point.z,
    }
}

/// The live number field `index` reads while the user has not typed over it.
///
/// The origin pick's fields read the coordinates of the point the crosshair stands on (`origin`);
/// the move's read the quantities of its aim (`live`).
fn live_value(mode: BlockMode, index: usize, live: &Live, origin: DVec3) -> f64 {
    match mode {
        BlockMode::Origin => origin_coordinate(origin, index),
        BlockMode::Move(fields) => fields.live(index, live, origin),
    }
}

/// Parses `text` as `kind` in the project units.
fn parse(kind: Kind, units: UnitSettings, text: &str) -> Option<f64> {
    match kind {
        Kind::Length => parse_length(units.length, text),
        Kind::Angle => parse_angle(units.angle, text),
    }
}

/// Formats `value` as `kind` in the project units.
fn format(kind: Kind, units: UnitSettings, value: f64) -> String {
    match kind {
        Kind::Length => format_length(units.length, value),
        Kind::Angle => format_angle(units.angle, value),
    }
}

/// The translation the fields describe, in metres; `None` while one of them is not a number of its
/// unit.
///
/// A field that was never typed into reads the live value the aim published, so a click with
/// nothing typed moves the selection exactly where the crosshair stands. The free plane never
/// changes a height, which is why its vector has no `z`.
fn displacement(
    block: &MoveBlock,
    live: &Live,
    origin: DVec3,
    units: UnitSettings,
    axis: AxisDirection,
) -> Option<DVec3> {
    let Some(BlockMode::Move(fields)) = block.mode else {
        return None;
    };
    let value = |index: usize| {
        let kind = fields.kind(index);
        block.fields[index].parsed(fields.live(index, live, origin), |text| {
            parse(kind, units, text)
        })
    };
    match fields {
        MoveFields::Plane => {
            let distance = value(0)?;
            let angle = value(1)?;
            Some(DVec3::new(
                distance * angle.cos(),
                distance * angle.sin(),
                0.0,
            ))
        }
        MoveFields::Relative => Some(DVec3::new(value(0)?, value(1)?, value(2)?)),
        MoveFields::Absolute => {
            let position = DVec3::new(value(0)?, value(1)?, value(2)?);
            Some(position - origin)
        }
        MoveFields::Axis => Some(axis.unit() * value(0)?),
    }
}

/// The origin the three fields describe, in metres; `None` while the block is not picking an
/// origin or one of its fields is not a length.
///
/// A field that was never typed into reads the coordinate the crosshair stands on (`origin`), so
/// a click with nothing typed takes the snapped point the crosshair shows.
fn origin_of(block: &MoveBlock, origin: DVec3, units: UnitSettings) -> Option<DVec3> {
    if block.mode != Some(BlockMode::Origin) {
        return None;
    }
    let value = |index: usize| {
        block.fields[index].parsed(origin_coordinate(origin, index), |text| {
            parse(Kind::Length, units, text)
        })
    };
    Some(DVec3::new(value(0)?, value(1)?, value(2)?))
}

/// What the locked fields of the origin pick pin the aim to - the move block's half of the aiming.
///
/// The fields lock left to right, so the four cases are the only ones that can happen: nothing
/// locked leaves the pointer the ground plane, one lock a vertical plane, two a vertical line and
/// three a point of their own.
fn origin_constraint(block: &MoveBlock) -> AimConstraint {
    let locked = |index: usize| match block.fields.get(index) {
        Some(Axis::Locked(value)) => Some(*value),
        _ => None,
    };
    match (locked(0), locked(1), locked(2)) {
        (None, _, _) => AimConstraint::Ground,
        (Some(x), None, _) => AimConstraint::Plane(x),
        (Some(x), Some(y), None) => AimConstraint::Line { x, y },
        (Some(x), Some(y), Some(z)) => AimConstraint::Point(DVec3::new(x, y, z)),
    }
}

/// Applies one stroke to the fields, and reports whether it asked for the gesture to be applied.
///
/// `,` (or `Tab`, its twin) locks the field at the value it shows and hands the keystrokes to the
/// next one - so a typed `Dist` keeps the crosshair on the circle it names while `θ` keeps following
/// the pointer - and on the **last** field it applies the gesture, exactly like `Enter`: a typed
/// `2 , 45 ,` needs no separate key. A value that is not a number of its unit is not locked, so the
/// field stays open for the user to fix.
fn apply(
    block: &mut MoveBlock,
    stroke: Stroke,
    live: &Live,
    origin: DVec3,
    units: UnitSettings,
) -> bool {
    // Applying is never refused by the fields: what the gesture is worth is decided when it is
    // read back, so a value that was locked cannot be unapplied by a later stroke.
    if stroke == Stroke::Place {
        return true;
    }
    let Some(index) = block.entering() else {
        // Every field is locked: `,` applies exactly like `Enter`, while a keystroke is dropped.
        return stroke == Stroke::Next;
    };
    match stroke {
        Stroke::Type(character) => {
            let Axis::Entering(text) = &mut block.fields[index] else {
                return false;
            };
            let mut typed = text.take().unwrap_or_default();
            if types(character, &typed) {
                typed.push(character);
            }
            *text = (!typed.is_empty()).then_some(typed);
            false
        }
        Stroke::Erase => {
            if let Axis::Entering(Some(text)) = &mut block.fields[index] {
                text.pop();
                if text.is_empty() {
                    block.fields[index] = Axis::Entering(None);
                }
            }
            false
        }
        Stroke::Next => {
            let live_value = block
                .mode
                .map_or(0.0, |mode| live_value(mode, index, live, origin));
            let kind = block.kind(index);
            let Some(value) =
                block.fields[index].parsed(live_value, |text| parse(kind, units, text))
            else {
                return false;
            };
            block.fields[index] = Axis::Locked(value);
            if block.len > index + 1 {
                block.fields[index + 1] = Axis::Entering(None);
                false
            } else {
                true
            }
        }
        Stroke::Place => true,
    }
}

/// What one pass of the block draws.
struct Block<'a> {
    /// The name of the gesture, already translated (`Move`).
    title: &'static str,
    /// Where the crosshair stands, in points.
    centre: egui::Pos2,
    /// The band the 3D view keeps: the block never leaves it.
    area: egui::Rect,
    /// The span, colour, text and plate settings of the crosshair.
    display: CursorDisplay,
    /// The colour scheme, for the plate of a field that was never reached.
    colors: GuiColors,
    /// The units the fields are shown and typed in.
    units: UnitSettings,
    /// The fields, left to right.
    fields: &'a [Axis; 3],
    /// The live numbers they read while they are not typed over.
    live: &'a Live,
    /// Where the move is measured from, in metres (the `#` absolute fields read it).
    origin: DVec3,
    /// Which fields the block shows, and how they are read back.
    mode: MoveFields,
    /// The name of the distance field, already translated (`Dist`).
    dist_label: &'static str,
    /// The name of the ortho field: the sign and the axis the node is locked to (`+ΔX`, `-Y`…).
    axis_label: &'static str,
}

/// Draws the gesture's name and its fields beside the crosshair.
///
/// Split from the system so a headless pass can lay the block out and read its text back: it takes
/// no pointer and no keyboard - the system owns those - and every value it shows comes from the
/// fields and the aim it is handed.
fn draw_block(ctx: &egui::Context, block: Block<'_>) {
    let Block {
        title,
        centre,
        area,
        display,
        colors,
        units,
        fields,
        live,
        origin,
        mode,
        dist_label,
        axis_label,
    } = block;
    let rows = match mode {
        MoveFields::Plane => PLANE_ROWS,
        MoveFields::Relative | MoveFields::Absolute => SNAPPED_ROWS,
        MoveFields::Axis => AXIS_ROWS,
    };
    let gap = display.half_span().max(CROSSHAIR_GAP) + BLOCK_GAP;
    let position = anchor(centre, block_size(display, rows), area, gap);
    let font = egui::FontId::proportional(display.text_size());
    let row = |ui: &mut egui::Ui, label: &str, index: usize| {
        let kind = mode.kind(index);
        let text = fields[index].display(mode.live(index, live, origin), |value| {
            format(kind, units, value)
        });
        field_row(ui, label, &fields[index], text, display, colors);
    };

    egui::Area::new(egui::Id::new(AREA_ID))
        .order(egui::Order::Middle)
        .fixed_pos(position)
        .constrain_to(area)
        .interactable(false)
        // No fade-in: the block is a read-out that has to be legible the frame the crosshair
        // appears, and a fade would multiply the transparency the user chose - and keep the
        // reactive shell repainting while it runs.
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_width(BLOCK_WIDTH);
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .font(font.clone())
                        .color(display.text_color()),
                )
                .selectable(false),
            );
            match mode {
                MoveFields::Plane => {
                    row(ui, dist_label, 0);
                    row(ui, THETA, 1);
                }
                MoveFields::Relative => {
                    for (index, letter) in DELTAS.into_iter().enumerate() {
                        row(ui, letter, index);
                    }
                }
                MoveFields::Absolute => {
                    for (index, letter) in ORIGIN_AXES.into_iter().enumerate() {
                        row(ui, letter, index);
                    }
                }
                MoveFields::Axis => row(ui, axis_label, 0),
            }
        });
}

/// What one pass of the origin pick's block draws.
struct OriginBlock<'a> {
    /// The name of the stage, already translated (`Select Origin`).
    title: &'static str,
    /// Where the crosshair stands, in points.
    centre: egui::Pos2,
    /// The band the 3D view keeps: the block never leaves it.
    area: egui::Rect,
    /// The span, colour, text and plate settings of the crosshair.
    display: CursorDisplay,
    /// The colour scheme, for the plate of a field that was never reached.
    colors: GuiColors,
    /// The units the coordinates are shown and typed in.
    units: UnitSettings,
    /// The three fields, left to right.
    fields: &'a [Axis; 3],
    /// The point the crosshair stands on, in metres: what the untouched fields read.
    point: DVec3,
}

/// Draws the origin pick's stage name and its `X`, `Y`, `Z` fields beside the crosshair.
///
/// Split from the system so a headless pass can lay the block out and read its text back, like
/// [`draw_block`].
fn draw_origin_block(ctx: &egui::Context, block: OriginBlock<'_>) {
    let OriginBlock {
        title,
        centre,
        area,
        display,
        colors,
        units,
        fields,
        point,
    } = block;
    let gap = display.half_span().max(CROSSHAIR_GAP) + BLOCK_GAP;
    let position = anchor(centre, block_size(display, ORIGIN_ROWS), area, gap);
    let font = egui::FontId::proportional(display.text_size());

    egui::Area::new(egui::Id::new(ORIGIN_AREA_ID))
        .order(egui::Order::Middle)
        .fixed_pos(position)
        .constrain_to(area)
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_width(BLOCK_WIDTH);
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .font(font.clone())
                        .color(display.text_color()),
                )
                .selectable(false),
            );
            for (axis, letter) in ORIGIN_AXES.into_iter().enumerate() {
                let text = fields[axis].display(origin_coordinate(point, axis), |value| {
                    format(Kind::Length, units, value)
                });
                field_row(ui, letter, &fields[axis], text, display, colors);
            }
        });
}

/// What the move block reads and draws with.
///
/// Grouped into one [`SystemParam`] so the system keeps a handful of parameters, and so the set of
/// resources the overlay is allowed to look at stays in one auditable place - the same shape
/// `crate::ui::tool_cursor::CursorScene` has.
#[derive(SystemParam)]
pub(crate) struct MoveScene<'w> {
    /// The values typed into the fields.
    block: ResMut<'w, MoveBlock>,
    /// The grab in flight: the block publishes the displacement it reads into it.
    tool: ResMut<'w, MoveTool>,
    /// Span, colour, text and plates of the crosshair.
    display: Res<'w, CursorDisplay>,
    /// The colour scheme: the plate of a field that was never reached.
    colors: Res<'w, GuiColors>,
    /// The units the fields are shown and typed in.
    units: Res<'w, UnitSettings>,
    /// The menu font size the band the 3D view keeps is measured from.
    fonts: Res<'w, FontSettings>,
    /// The translated names of the gesture and of the distance field.
    language: Res<'w, Language>,
    /// The band the docked panels leave to the 3D view.
    bands: PanelBands<'w>,
    /// The panels' hit test: a panel under the pointer owns it, not the block.
    capture: Res<'w, UiPointerCapture>,
    /// The input mode of the move's vector fields (`auto` follows the aim); the choice is the
    /// session's, so it survives the end of a gesture and a change of tool.
    input: Res<'w, InputMode>,
}

/// Draws the move's crosshair and block, and turns the keys and the click into the command the
/// move is made of.
///
/// The model is never written from here: a validated displacement becomes one
/// `model node move by <dx> <dy> <dz>` line, queued like any other command, so aiming and typing
/// are the same action and the same history entry. The displacement the fields describe is
/// published into [`MoveTool`] every frame, which is what the ghost previews.
///
/// The origin pick comes first: while `MoveTool` holds one, the block asks for the point the move
/// measures from, publishes the locked fields as the aim constraint and hands the validated point
/// over with `MoveTool::begin_origin` - from there the move itself runs exactly as a grabbed node.
#[allow(clippy::too_many_arguments)]
pub(crate) fn move_block(
    mut contexts: EguiContexts,
    mut scene: MoveScene,
    mut constraint: ResMut<AimConstraint>,
    egui_wants: Res<EguiWantsInput>,
    mut keyboard: MessageReader<KeyboardInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    cameras: Query<&OrbitCamera>,
    windows: Query<&Window, With<PrimaryWindow>>,
    projection: Res<ViewProjection>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // ---- the origin pick ---------------------------------------------------------------
    if scene.tool.is_origin() {
        scene.block.seed_origin();
        let Ok(ctx) = contexts.ctx_mut() else {
            return;
        };
        let ctx = ctx.clone();
        let area = scene.bands.view_area(ctx.viewport_rect(), *scene.fonts);
        // A pointer away from the 3D view is a pause, exactly as for the move itself.
        let away = !pointer_in_window(&windows) || scene.capture.over_ui();
        let live = scene.tool.origin().and_then(|origin| origin.cursor);
        let live_or_zero = live.unwrap_or(DVec3::ZERO);
        let mut apply_now = false;
        if away || egui_wants.wants_any_keyboard_input() {
            keyboard.clear();
        } else {
            for key in keyboard.read() {
                if !key.state.is_pressed() || key.repeat {
                    continue;
                }
                // A mode key belongs to the move's vector, not to the origin's coordinate
                // fields: it queues the line that makes the choice the default of the move
                // that follows, and types nothing into a coordinate.
                if let Some(mode) = mode_key_of(key) {
                    requests.write(CommandRequest::new(input_command(mode)));
                    redraw.write(RequestRedraw);
                    continue;
                }
                if let Some(stroke) = stroke_of(key.key_code) {
                    apply_now |= apply(
                        &mut scene.block,
                        stroke,
                        &Live::default(),
                        live_or_zero,
                        *scene.units,
                    );
                }
            }
        }
        if !away && !egui_wants.wants_pointer_input() {
            let clicked = buttons.just_pressed(MouseButton::Left)
                && ctx
                    .input(|input| input.pointer.hover_pos())
                    .is_some_and(|pos| area.contains(pos));
            apply_now |= clicked;
        }
        if apply_now
            && let Some(point) = live.and_then(|live| origin_of(&scene.block, live, *scene.units))
        {
            scene.tool.begin_origin(point);
            scene.block.forget();
            redraw.write(RequestRedraw);
            return;
        }
        // What the locked fields leave free is what the viewport aims inside - published after
        // the keys, so a `,` constrains the aim from the next frame on.
        let wanted = origin_constraint(&scene.block);
        if *constraint != wanted {
            *constraint = wanted;
            redraw.write(RequestRedraw);
        }
        let Some(camera) = cameras.single().ok() else {
            return;
        };
        let Some(point) = live else {
            return;
        };
        let Some(centre) =
            screen_point(camera, area, *projection, point).filter(|centre| area.contains(*centre))
        else {
            return;
        };
        let display = scene.display.clamped();
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::new(LAYER_ID),
            ))
            .with_clip_rect(area);
        paint_crosshair(&painter, centre, display);
        draw_origin_block(
            &ctx,
            OriginBlock {
                title: scene.language.translations().cursor_select_origin,
                centre,
                area,
                display,
                colors: *scene.colors,
                units: *scene.units,
                fields: &scene.block.fields,
                point,
            },
        );
        return;
    }
    // Leaving the origin pick: the fields it held go with it (the creation crosshair publishes
    // the ground-plane constraint again on the next pass).
    if scene.block.mode == Some(BlockMode::Origin) {
        scene.block.forget();
    }

    let Some(grab) = scene.tool.grab_ref() else {
        // Nothing is being moved: the entry goes with the gesture, and the keys are drained so a
        // keystroke typed between two moves is never replayed into the next one.
        if scene.block.mode.is_some() {
            scene.block.forget();
        }
        keyboard.clear();
        return;
    };
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let area = scene.bands.view_area(ctx.viewport_rect(), *scene.fonts);
    let unit = scene.units.length;
    // A pointer away from the 3D view - over a panel, over another window, outside the window
    // altogether - turns the block into a pause: it keeps the values it shows and takes nothing.
    let away = !pointer_in_window(&windows) || scene.capture.over_ui();
    // The press that started the gesture is not the click that ends it: the flag is consumed on
    // the frame the grab appears, so a click starts the move and lets go without validating it.
    // A new gesture starts from fresh fields, in the input mode the session is in.
    let fresh = grab.fresh;
    if fresh {
        scene.tool.settle();
        scene.block.forget();
    }
    scene.block.seed_move(grab.mode, *scene.input);
    let live = Live::of(&grab);

    // The keys belong to the block unless the UI owns the keyboard - a dialog, a popup or the
    // console prompt - and they are drained either way, so a keystroke typed into the prompt is
    // never replayed into a field once the prompt is gone. `!`, `@` and `#` choose how the move's
    // vector is read - as the session's input mode, so the choice outlives the gesture and every
    // tool - whatever geometry is aiming the pointer.
    let mut apply_now = false;
    if away || egui_wants.wants_any_keyboard_input() {
        keyboard.clear();
    } else {
        for key in keyboard.read() {
            if !key.state.is_pressed() || key.repeat {
                continue;
            }
            if let Some(mode) = mode_key_of(key) {
                requests.write(CommandRequest::new(input_command(mode)));
                redraw.write(RequestRedraw);
                continue;
            }
            if let Some(stroke) = stroke_of(key.key_code) {
                apply_now |= apply(&mut scene.block, stroke, &live, grab.origin, *scene.units);
            }
        }
    }
    if !away {
        let clicked = !fresh
            && buttons.just_pressed(MouseButton::Left)
            && !egui_wants.wants_pointer_input()
            && ctx
                .input(|input| input.pointer.hover_pos())
                .is_some_and(|pos| area.contains(pos));
        apply_now |= clicked;
    }
    if apply_now {
        // One line, the one the user could type. A displacement of zero is nothing to move, so it
        // only ends the gesture.
        if let Some(delta) = displacement(&scene.block, &live, grab.origin, *scene.units, grab.axis)
            && delta != DVec3::ZERO
        {
            requests.write(CommandRequest::new(node_move_by_command(delta, unit)));
        }
        scene.tool.end();
        scene.block.forget();
        redraw.write(RequestRedraw);
        return;
    }
    // What the fields describe is what the ghost previews; a value that is not a number of its unit
    // keeps the last valid displacement instead of snapping the preview back to the node.
    if let Some(delta) = displacement(&scene.block, &live, grab.origin, *scene.units, grab.axis)
        && scene.tool.publish_delta(delta)
    {
        redraw.write(RequestRedraw);
    }

    let Some(camera) = cameras.single().ok() else {
        return;
    };
    // The crosshair stands on the point the clicked node would take - the very point the ghost
    // marker is drawn on - never on the pointer, which aims it.
    let standing = grab.origin + scene.tool.delta().unwrap_or(DVec3::ZERO);
    let Some(centre) =
        screen_point(camera, area, *projection, standing).filter(|centre| area.contains(*centre))
    else {
        return;
    };
    let display = scene.display.clamped();
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new(LAYER_ID),
        ))
        .with_clip_rect(area);
    paint_crosshair(&painter, centre, display);
    draw_block(
        &ctx,
        Block {
            title: scene.language.translations().cursor_move,
            centre,
            area,
            display,
            colors: *scene.colors,
            units: *scene.units,
            fields: &scene.block.fields,
            live: &live,
            origin: grab.origin,
            mode: match scene.block.mode {
                Some(BlockMode::Move(fields)) => fields,
                _ => MoveFields::Plane,
            },
            dist_label: scene.language.translations().cursor_dist,
            axis_label: grab.axis.delta_label(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The block a mode starts with, its fields seeded and none typed in.
    fn block_of(mode: MoveMode) -> MoveBlock {
        let mut block = MoveBlock::default();
        block.seed_move(mode, InputMode::Auto);
        block
    }

    /// Types `text` into the field taking the keystrokes.
    fn type_text(block: &mut MoveBlock, text: &str, live: &Live) {
        for character in text.chars() {
            apply(
                block,
                Stroke::Type(character),
                live,
                DVec3::ZERO,
                UnitSettings::default(),
            );
        }
    }

    #[test]
    fn the_free_plane_reads_a_distance_and_an_angle() {
        let units = UnitSettings::default();
        let live = Live {
            distance: 5.0,
            angle: 0.5,
            ..Live::default()
        };
        let delta = displacement(
            &block_of(MoveMode::Plane),
            &live,
            DVec3::ZERO,
            units,
            AxisDirection::PlusX,
        )
        .expect("both fields are live");
        assert!((delta - DVec3::new(5.0 * 0.5f64.cos(), 5.0 * 0.5f64.sin(), 0.0)).length() < 1e-12);
        // The free plane never changes a height.
        assert_eq!(delta.z, 0.0);
    }

    #[test]
    fn the_snapped_mode_reads_the_captured_vector() {
        let live = Live {
            offset: DVec3::new(1.0, -2.0, 3.0),
            ..Live::default()
        };
        assert_eq!(
            displacement(
                &block_of(MoveMode::Snapped),
                &live,
                DVec3::ZERO,
                UnitSettings::default(),
                AxisDirection::PlusX
            ),
            Some(DVec3::new(1.0, -2.0, 3.0))
        );
    }

    #[test]
    fn the_ortho_mode_reads_a_signed_distance_along_the_axis() {
        let live = Live {
            along: -2.0,
            ..Live::default()
        };
        // The other side of the node is the negative distance the field allows.
        assert_eq!(
            displacement(
                &block_of(MoveMode::Axis),
                &live,
                DVec3::ZERO,
                UnitSettings::default(),
                AxisDirection::PlusZ
            ),
            Some(DVec3::new(0.0, 0.0, -2.0))
        );
    }

    #[test]
    fn a_typed_value_wins_over_the_pointer_for_that_field_only() {
        let units = UnitSettings::default();
        let live = Live {
            distance: 5.0,
            angle: 0.0,
            ..Live::default()
        };
        let mut block = block_of(MoveMode::Plane);
        type_text(&mut block, "2", &live);
        // `,` locks the distance it shows and hands the keystrokes to the angle ...
        assert!(!apply(&mut block, Stroke::Next, &live, DVec3::ZERO, units));
        assert!(matches!(block.fields[0], Axis::Locked(_)));
        assert!(matches!(block.fields[1], Axis::Entering(None)));
        // ... which keeps reading the pointer, so the node stays two metres away on its heading.
        let delta = displacement(&block, &live, DVec3::ZERO, units, AxisDirection::PlusX)
            .expect("a displacement");
        assert!(
            (delta - DVec3::new(2.0, 0.0, 0.0)).length() < 1e-12,
            "{delta:?}"
        );
    }

    #[test]
    fn a_value_that_is_not_a_number_is_not_locked() {
        let units = UnitSettings::default();
        let live = Live::default();
        let mut block = block_of(MoveMode::Axis);
        type_text(&mut block, "x", &live);
        assert!(displacement(&block, &live, DVec3::ZERO, units, AxisDirection::PlusX).is_none());
        // `,` cannot lock it either: the field stays open for the user to fix.
        assert!(!apply(&mut block, Stroke::Next, &live, DVec3::ZERO, units));
        assert!(matches!(block.fields[0], Axis::Entering(Some(_))));
    }

    #[test]
    fn the_last_field_applies_the_move_like_enter() {
        let units = UnitSettings::default();
        let live = Live {
            along: 1.0,
            ..Live::default()
        };
        // A single field: `,` is the last field, so it applies.
        let mut axis = block_of(MoveMode::Axis);
        assert!(apply(&mut axis, Stroke::Next, &live, DVec3::ZERO, units));
        // Two fields: the first `,` only moves on, the second applies.
        let mut plane = block_of(MoveMode::Plane);
        assert!(!apply(&mut plane, Stroke::Next, &live, DVec3::ZERO, units));
        assert!(apply(&mut plane, Stroke::Next, &live, DVec3::ZERO, units));
        // Enter applies from anywhere.
        assert!(apply(&mut plane, Stroke::Place, &live, DVec3::ZERO, units));
    }

    #[test]
    fn a_change_of_mode_restarts_the_fields_and_forgetting_clears_them() {
        let live = Live::default();
        let mut block = block_of(MoveMode::Plane);
        assert_eq!(block.len, 2);
        type_text(&mut block, "3", &live);
        // Seeding the same mode keeps what was typed ...
        block.seed_move(MoveMode::Plane, InputMode::Auto);
        assert!(matches!(block.fields[0], Axis::Entering(Some(_))));
        // ... and another mode means another question, so the fields start over.
        block.seed_move(MoveMode::Snapped, InputMode::Auto);
        assert_eq!(block.len, 3);
        assert_eq!(block.fields[0], Axis::Entering(None));
        block.forget();
        assert_eq!(block.len, 0);
        assert!(block.mode.is_none());
        assert!(
            displacement(
                &block,
                &live,
                DVec3::ZERO,
                UnitSettings::default(),
                AxisDirection::PlusX
            )
            .is_none()
        );
    }

    /// The block a forced input mode starts with over `aim`, its fields seeded.
    fn block_with(input: InputMode, aim: MoveMode) -> MoveBlock {
        let mut block = MoveBlock::default();
        block.seed_move(aim, input);
        block
    }

    #[test]
    fn the_mode_keys_pick_the_three_manual_layouts() {
        assert_eq!(InputMode::from_key('!'), Some(InputMode::Polar));
        assert_eq!(InputMode::from_key('@'), Some(InputMode::Relative));
        assert_eq!(InputMode::from_key('#'), Some(InputMode::Absolute));
        assert_eq!(InputMode::from_key('1'), None);
        assert_eq!(InputMode::from_key(','), None);

        // A manual mode overrides the layout the snapping mode would have chosen ...
        for aim in [MoveMode::Plane, MoveMode::Snapped, MoveMode::Axis] {
            assert_eq!(MoveFields::of(InputMode::Polar, aim), MoveFields::Plane);
            assert_eq!(
                MoveFields::of(InputMode::Relative, aim),
                MoveFields::Relative
            );
            assert_eq!(
                MoveFields::of(InputMode::Absolute, aim),
                MoveFields::Absolute
            );
        }
        // ... while the automatic one follows the aim geometry.
        assert_eq!(
            MoveFields::of(InputMode::Auto, MoveMode::Plane),
            MoveFields::Plane
        );
        assert_eq!(
            MoveFields::of(InputMode::Auto, MoveMode::Snapped),
            MoveFields::Relative
        );
        assert_eq!(
            MoveFields::of(InputMode::Auto, MoveMode::Axis),
            MoveFields::Axis
        );
    }

    #[test]
    fn the_polar_relative_and_absolute_modes_read_their_fields() {
        let units = UnitSettings::default();
        let origin = DVec3::new(10.0, 20.0, 3.0);
        let offset = DVec3::new(1.0, -2.0, 3.0);
        let live = Live {
            distance: 5.0,
            angle: 0.5,
            offset,
            along: 0.0,
        };

        // `!` polar: distance and angle from the origin, in the horizontal plane.
        assert_eq!(MoveFields::Relative.live(2, &live, origin), 3.0);
        assert_eq!(MoveFields::Absolute.live(0, &live, origin), 11.0);
        assert_eq!(MoveFields::Absolute.live(2, &live, origin), 6.0);
        let polar = block_with(InputMode::Polar, MoveMode::Snapped);
        assert_eq!(polar.len, 2);
        let delta = displacement(&polar, &live, origin, units, AxisDirection::PlusX)
            .expect("both fields are live");
        assert!(delta.z.abs() < 1e-12);
        assert!((delta - DVec3::new(5.0 * 0.5f64.cos(), 5.0 * 0.5f64.sin(), 0.0)).length() < 1e-12);

        // `@` relative: the three deltas read from the live offset.
        let relative = block_with(InputMode::Relative, MoveMode::Plane);
        assert_eq!(relative.len, 3);
        assert_eq!(
            displacement(&relative, &live, origin, units, AxisDirection::PlusX),
            Some(offset)
        );

        // `#` absolute: the fields show the origin moved by the offset and the delta is the
        // difference from the origin.
        let mut absolute = block_with(InputMode::Absolute, MoveMode::Axis);
        assert_eq!(absolute.len, 3);
        assert_eq!(
            displacement(&absolute, &live, origin, units, AxisDirection::PlusX),
            Some(offset)
        );
        // Typing an absolute coordinate wins for that field only.
        type_text(&mut absolute, "20", &live);
        assert!(!apply(&mut absolute, Stroke::Next, &live, origin, units));
        assert_eq!(
            displacement(&absolute, &live, origin, units, AxisDirection::PlusX),
            Some(DVec3::new(10.0, -2.0, 3.0))
        );
        let wrong = block_with(InputMode::Absolute, MoveMode::Plane);
        assert_eq!(
            displacement(&wrong, &live, origin, units, AxisDirection::PlusX),
            Some(offset)
        );
    }

    #[test]
    fn the_input_mode_is_the_session_default_for_every_gesture() {
        let live = Live::default();
        let mut block = block_with(InputMode::Absolute, MoveMode::Plane);
        type_text(&mut block, "3", &live);
        // The aim geometry changing does not throw the chosen layout away ...
        block.seed_move(MoveMode::Snapped, InputMode::Absolute);
        assert_eq!(block.len, 3);
        assert!(matches!(block.fields[0], Axis::Entering(Some(_))));
        // ... another input mode starts the fields over ...
        block.seed_move(MoveMode::Snapped, InputMode::Polar);
        assert_eq!(block.len, 2);
        assert_eq!(block.fields[0], Axis::Entering(None));
        // ... and forgetting the gesture keeps the session's mode, so the next gesture reads
        // the same layout with fresh fields.
        block.forget();
        block.seed_move(MoveMode::Snapped, InputMode::Polar);
        assert_eq!(block.len, 2);
        assert_eq!(block.mode, Some(BlockMode::Move(MoveFields::Plane)));
        // Only `Auto` follows the aim geometry again.
        block.seed_move(MoveMode::Snapped, InputMode::Auto);
        assert_eq!(block.len, 3);
        assert_eq!(block.mode, Some(BlockMode::Move(MoveFields::Relative)));
    }

    #[test]
    fn the_origin_pick_reads_and_locks_its_three_coordinates() {
        let units = UnitSettings::default();
        let mut block = MoveBlock::default();
        block.seed_origin();
        assert_eq!(block.len, 3);
        let live = DVec3::new(1.5, -2.0, 0.5);
        // Nothing typed: the fields read the point the crosshair stands on.
        assert_eq!(origin_of(&block, live, units), Some(live));
        assert_eq!(origin_constraint(&block), AimConstraint::Ground);
        // A typed `X` is locked with `,` and pins the aim to its vertical plane ...
        type_text(&mut block, "4", &Live::default());
        assert!(!apply(
            &mut block,
            Stroke::Next,
            &Live::default(),
            live,
            units
        ));
        assert_eq!(origin_constraint(&block), AimConstraint::Plane(4.0));
        // ... and the other two keep reading the crosshair until they are typed too.
        assert_eq!(
            origin_of(&block, live, units),
            Some(DVec3::new(4.0, -2.0, 0.5))
        );
        // A value that is not a number keeps its field open and locks nothing.
        type_text(&mut block, "z", &Live::default());
        assert!(!apply(
            &mut block,
            Stroke::Next,
            &Live::default(),
            live,
            units
        ));
        assert_eq!(origin_of(&block, live, units), None);
        // Locking the last field applies the origin like `Enter`.
        let mut locked = MoveBlock::default();
        locked.seed_origin();
        locked.fields[0] = Axis::Locked(1.0);
        locked.fields[1] = Axis::Locked(2.0);
        assert!(apply(
            &mut locked,
            Stroke::Next,
            &Live::default(),
            live,
            units
        ));
        assert_eq!(
            origin_constraint(&locked),
            AimConstraint::Point(DVec3::new(1.0, 2.0, 0.5))
        );
    }

    /// The text the block paints for one mode, after the area has run its passes.
    ///
    /// A brand-new `egui::Area` is laid out on the first pass and painted from the second one on,
    /// so the block is drawn twice and the second pass is the one that is read.
    fn captions(mode: MoveMode, live: &Live) -> Vec<String> {
        captions_for(InputMode::Auto, mode, live)
    }

    /// The text the block paints for `input` over `aim`, after the area has run its passes.
    fn captions_for(input: InputMode, aim: MoveMode, live: &Live) -> Vec<String> {
        let ctx = egui::Context::default();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let block = block_with(input, aim);
        let mode = match block.mode {
            Some(BlockMode::Move(fields)) => fields,
            _ => panic!("the move layout is seeded"),
        };
        let input = egui::RawInput {
            screen_rect: Some(area),
            ..Default::default()
        };
        let mut painted = Vec::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                draw_block(
                    ui.ctx(),
                    Block {
                        title: "Move",
                        centre: egui::pos2(300.0, 300.0),
                        area,
                        display: CursorDisplay::default(),
                        colors: GuiColors::default(),
                        units: UnitSettings::default(),
                        fields: &block.fields,
                        live,
                        origin: DVec3::ZERO,
                        mode,
                        dist_label: "Dist",
                        axis_label: AxisDirection::PlusX.delta_label(),
                    },
                );
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            painted = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
        }
        painted
    }

    #[test]
    fn the_block_names_the_gesture_and_the_fields_of_its_mode() {
        let live = Live::default();
        let plane = captions(MoveMode::Plane, &live);
        assert!(plane.contains(&"Move".to_owned()), "{plane:?}");
        assert!(plane.contains(&"Dist".to_owned()), "{plane:?}");
        assert!(plane.contains(&THETA.to_owned()), "{plane:?}");

        let snapped = captions(MoveMode::Snapped, &live);
        for letter in DELTAS {
            assert!(
                snapped.contains(&letter.to_owned()),
                "{letter} is missing: {snapped:?}"
            );
        }

        let axis = captions(MoveMode::Axis, &live);
        // The ortho field is named after the sign and the axis the node is locked to.
        assert!(axis.contains(&"+ΔX".to_owned()), "{axis:?}");
        assert!(!axis.contains(&"Dist".to_owned()), "{axis:?}");
        assert!(!axis.contains(&THETA.to_owned()), "{axis:?}");

        // The manual modes name their own fields, whatever the aim geometry is.
        let absolute = captions_for(InputMode::Absolute, MoveMode::Axis, &live);
        for letter in ORIGIN_AXES {
            assert!(
                absolute.contains(&letter.to_owned()),
                "{letter} is missing: {absolute:?}"
            );
        }
        assert!(!absolute.contains(&"+ΔX".to_owned()), "{absolute:?}");
        let polar = captions_for(InputMode::Polar, MoveMode::Snapped, &live);
        assert!(polar.contains(&"Dist".to_owned()), "{polar:?}");
        assert!(polar.contains(&THETA.to_owned()), "{polar:?}");
        let relative = captions_for(InputMode::Relative, MoveMode::Axis, &live);
        for letter in DELTAS {
            assert!(
                relative.contains(&letter.to_owned()),
                "{letter} is missing: {relative:?}"
            );
        }
    }

    #[test]
    fn the_origin_block_names_the_stage_and_its_three_coordinates() {
        let ctx = egui::Context::default();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut block = MoveBlock::default();
        block.seed_origin();
        let input = egui::RawInput {
            screen_rect: Some(area),
            ..Default::default()
        };
        let mut painted = Vec::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                draw_origin_block(
                    ui.ctx(),
                    OriginBlock {
                        title: "Select Origin",
                        centre: egui::pos2(300.0, 300.0),
                        area,
                        display: CursorDisplay::default(),
                        colors: GuiColors::default(),
                        units: UnitSettings::default(),
                        fields: &block.fields,
                        point: DVec3::new(1.0, 2.0, 3.0),
                    },
                );
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            painted = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
        }
        assert!(painted.contains(&"Select Origin".to_owned()), "{painted:?}");
        for letter in ORIGIN_AXES {
            assert!(
                painted.contains(&letter.to_owned()),
                "{letter} is missing: {painted:?}"
            );
        }
    }
}
