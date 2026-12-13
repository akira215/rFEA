//! The move block: the fields of the graphical move, beside the point the selection would land on.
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
    fresh, paint_crosshair, pointer_in_window, screen_point, stroke_of, types,
};
use crate::app::input::UiPointerCapture;
use crate::app::settings::{CursorDisplay, FontSettings, GuiColors, UnitSettings};
use crate::command::{CommandRequest, node_move_by_command};
use crate::i18n::Language;
use crate::model::units::{format_angle, format_length, parse_angle, parse_length};
use crate::viewport::{AxisDirection, Kind, Live, MoveMode, MoveTool, OrbitCamera, ViewProjection};

/// Id of the egui layer the crosshair of the move is painted in.
const LAYER_ID: &str = "rfea_move_crosshair";

/// Id of the area the block of fields is laid out in.
const AREA_ID: &str = "rfea_move_block";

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

/// The fields of the move block: the values typed into them, and the mode they were seeded for.
///
/// Widget-owned transient state like the creation crosshair's entry: nothing here is persisted,
/// undoable or a setting, and the move it describes leaves as one queued command.
#[derive(Resource, Debug)]
pub(crate) struct MoveBlock {
    /// The mode the fields belong to. A change of mode restarts them, because they mean something
    /// else - two free values, three deltas or one distance.
    mode: Option<MoveMode>,
    /// The fields, left to right.
    fields: [Axis; 3],
    /// How many of them the mode uses.
    len: usize,
}

impl Default for MoveBlock {
    /// No gesture, so no fields: the first grabbed node seeds them.
    fn default() -> Self {
        Self {
            mode: None,
            fields: fresh(),
            len: 0,
        }
    }
}

impl MoveBlock {
    /// Seeds the fields for `mode`; a change of mode throws the typed values away.
    fn seed(&mut self, mode: MoveMode) {
        if self.mode == Some(mode) {
            return;
        }
        self.mode = Some(mode);
        self.fields = fresh();
        self.len = mode.field_count();
    }

    /// Forgets the entry: the next gesture starts from a fresh set of fields.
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
        self.mode.map_or(Kind::Length, |mode| mode.kind(index))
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
    units: UnitSettings,
    axis: AxisDirection,
) -> Option<DVec3> {
    let mode = block.mode?;
    let value = |index: usize| {
        let kind = mode.kind(index);
        block.fields[index].parsed(mode.live(index, live), |text| parse(kind, units, text))
    };
    match mode {
        MoveMode::Plane => {
            let distance = value(0)?;
            let angle = value(1)?;
            Some(DVec3::new(
                distance * angle.cos(),
                distance * angle.sin(),
                0.0,
            ))
        }
        MoveMode::Snapped => Some(DVec3::new(value(0)?, value(1)?, value(2)?)),
        MoveMode::Axis => Some(axis.unit() * value(0)?),
    }
}

/// Applies one stroke to the fields, and reports whether it asked for the move to be applied.
///
/// `,` (or `Tab`, its twin) locks the field at the value it shows and hands the keystrokes to the
/// next one - so a typed `Dist` keeps the crosshair on the circle it names while `θ` keeps following
/// the pointer - and on the **last** field it applies the move, exactly like `Enter`: a typed
/// `2 , 45 ,` needs no separate key. A value that is not a number of its unit is not locked, so the
/// field stays open for the user to fix.
fn apply(block: &mut MoveBlock, stroke: Stroke, live: &Live, units: UnitSettings) -> bool {
    // Applying is never refused by the fields: what the move is worth is decided when it is read
    // back, so a value that was locked cannot be unapplied by a later stroke.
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
            let live_value = block.mode.map_or(0.0, |mode| mode.live(index, live));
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
    /// Which geometry is aiming the move.
    mode: MoveMode,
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
        mode,
        dist_label,
        axis_label,
    } = block;
    let rows = match mode {
        MoveMode::Plane => PLANE_ROWS,
        MoveMode::Snapped => SNAPPED_ROWS,
        MoveMode::Axis => AXIS_ROWS,
    };
    let gap = display.half_span().max(CROSSHAIR_GAP) + BLOCK_GAP;
    let position = anchor(centre, block_size(display, rows), area, gap);
    let font = egui::FontId::proportional(display.text_size());
    let row = |ui: &mut egui::Ui, label: &str, index: usize| {
        let kind = mode.kind(index);
        let text =
            fields[index].display(mode.live(index, live), |value| format(kind, units, value));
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
                MoveMode::Plane => {
                    row(ui, dist_label, 0);
                    row(ui, THETA, 1);
                }
                MoveMode::Snapped => {
                    for (index, letter) in DELTAS.into_iter().enumerate() {
                        row(ui, letter, index);
                    }
                }
                MoveMode::Axis => row(ui, axis_label, 0),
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
}

/// Draws the move's crosshair and block, and turns the keys and the click into the command the
/// move is made of.
///
/// The model is never written from here: a validated displacement becomes one
/// `model node move by <dx> <dy> <dz>` line, queued like any other command, so aiming and typing
/// are the same action and the same history entry. The displacement the fields describe is
/// published into [`MoveTool`] every frame, which is what the ghost previews.
#[allow(clippy::too_many_arguments)]
pub(crate) fn move_block(
    mut contexts: EguiContexts,
    mut scene: MoveScene,
    egui_wants: Res<EguiWantsInput>,
    mut keyboard: MessageReader<KeyboardInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    cameras: Query<&OrbitCamera>,
    windows: Query<&Window, With<PrimaryWindow>>,
    projection: Res<ViewProjection>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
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
    scene.block.seed(grab.mode);
    let live = Live::of(&grab);
    // The press that started the gesture is not the click that ends it: the flag is consumed on
    // the frame the grab appears, so a click starts the move and lets go without validating it.
    let fresh = grab.fresh;
    if fresh {
        scene.tool.settle();
    }

    // The keys belong to the block unless the UI owns the keyboard - a dialog, a popup or the
    // console prompt - and they are drained either way, so a keystroke typed into the prompt is
    // never replayed into a field once the prompt is gone.
    let mut apply_now = false;
    if away || egui_wants.wants_any_keyboard_input() {
        keyboard.clear();
    } else {
        for key in keyboard.read() {
            if !key.state.is_pressed() {
                continue;
            }
            if let Some(stroke) = stroke_of(key.key_code) {
                apply_now |= apply(&mut scene.block, stroke, &live, *scene.units);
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
        if let Some(delta) = displacement(&scene.block, &live, *scene.units, grab.axis)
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
    if let Some(delta) = displacement(&scene.block, &live, *scene.units, grab.axis)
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
            mode: grab.mode,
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
        block.seed(mode);
        block
    }

    /// Types `text` into the field taking the keystrokes.
    fn type_text(block: &mut MoveBlock, text: &str, live: &Live) {
        for character in text.chars() {
            apply(
                block,
                Stroke::Type(character),
                live,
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
        assert!(!apply(&mut block, Stroke::Next, &live, units));
        assert!(matches!(block.fields[0], Axis::Locked(_)));
        assert!(matches!(block.fields[1], Axis::Entering(None)));
        // ... which keeps reading the pointer, so the node stays two metres away on its heading.
        let delta =
            displacement(&block, &live, units, AxisDirection::PlusX).expect("a displacement");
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
        assert!(displacement(&block, &live, units, AxisDirection::PlusX).is_none());
        // `,` cannot lock it either: the field stays open for the user to fix.
        assert!(!apply(&mut block, Stroke::Next, &live, units));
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
        assert!(apply(&mut axis, Stroke::Next, &live, units));
        // Two fields: the first `,` only moves on, the second applies.
        let mut plane = block_of(MoveMode::Plane);
        assert!(!apply(&mut plane, Stroke::Next, &live, units));
        assert!(apply(&mut plane, Stroke::Next, &live, units));
        // Enter applies from anywhere.
        assert!(apply(&mut plane, Stroke::Place, &live, units));
    }

    #[test]
    fn a_change_of_mode_restarts_the_fields_and_forgetting_clears_them() {
        let live = Live::default();
        let mut block = block_of(MoveMode::Plane);
        assert_eq!(block.len, 2);
        type_text(&mut block, "3", &live);
        // Seeding the same mode keeps what was typed ...
        block.seed(MoveMode::Plane);
        assert!(matches!(block.fields[0], Axis::Entering(Some(_))));
        // ... and another mode means another question, so the fields start over.
        block.seed(MoveMode::Snapped);
        assert_eq!(block.len, 3);
        assert_eq!(block.fields[0], Axis::Entering(None));
        block.forget();
        assert_eq!(block.len, 0);
        assert!(block.mode.is_none());
        assert!(
            displacement(&block, &live, UnitSettings::default(), AxisDirection::PlusX).is_none()
        );
    }

    /// The text the block paints for one mode, after the area has run its passes.
    ///
    /// A brand-new `egui::Area` is laid out on the first pass and painted from the second one on,
    /// so the block is drawn twice and the second pass is the one that is read.
    fn captions(mode: MoveMode, live: &Live) -> Vec<String> {
        let ctx = egui::Context::default();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let block = block_of(mode);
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
    }
}
