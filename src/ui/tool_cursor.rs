//! The creation crosshair: the gesture that places a point.
//!
//! While a creation tool is in the user's hand the pointer over the 3D view is replaced by a
//! crosshair standing on the point the tool would create - the ground point under the pointer, on the
//! grid while `snap grid` is on, or the node `snap node` captured. The tool's own name (`Node`,
//! `Beam`) is written against it and, below that name, the point reads in three fields, `X`, `Y` and
//! `Z`, in the project length unit.
//!
//! **The fields are the input.** `X` takes the keystrokes as soon as the tool is armed; a digit, a
//! `.` or a `-` fills it, on the top row or on the numpad. `,` (and `Tab`, its twin at any time)
//! locks the field it was typed in and hands the keystrokes to the next one, so `1.5 , -2 , 0` fills
//! the whole point from the keyboard - and on the last field (`Z`) it **places** the point, exactly
//! like `Enter`, so a typed `1.5 , -2 , 0 ,` needs no separate validation key.
//! `Enter` - or a left click in the view - places the point: the node tool queues one `model node
//! add` and starts another node, the beam tool takes the end and asks for its pair, then queues one
//! `model beam add` and starts the next member **at that end** - members chain, so a run of members
//! is a run of placements, and `Esc` ends it. The member just placed stays previewed until the
//! pointer leaves its far end, so the member the user just drew never blinks out while the model
//! applies the queued line. `Backspace` erases, and a value that is not a length keeps its field
//! open instead of placing something else.
//!
//! **A locked field constrains the pointer, it does not freeze it**: the locks are published as an
//! `AimConstraint`, and the tools aim inside what is left free - a locked `X` keeps the crosshair (and
//! the node tool's ghost) on the vertical plane `x = value` while `Y` and `Z` keep following the mouse,
//! a locked `Y` as well leaves only `Z` moving, and three locks leave the pointer nothing.
//!
//! **A pointer that leaves the 3D view freezes the ghost, it does not cancel it**: over a panel, over
//! another window or outside the window altogether nothing about the pointer is read - that frame's
//! keystrokes are dropped and the aim is not recomputed - so the crosshair, the preview line and the
//! fields stay drawn on the last point they stood on, and the fields, the locks, the member's first end
//! and the ortho axis stay in hand: coming back resumes the beam being drawn exactly where it stopped.
//! Only a change of tool (or putting it down) throws the entry away.
//!
//! **The ortho lock (`snap ortho`) reads the same way and speaks a different language**: with it on,
//! the beam tool's far end is confined to one of the three world axes through the member's first end -
//! the one the pointer *runs along on screen*, so moving toward the top of the first end is `+Z`, toward
//! the bottom `-Z`, and along a drawn ground axis is `±X` / `±Y`. The block then writes one field instead
//! of three, labelled with that direction (`+X`, `-Y`, …). The number in it is a *distance from the first
//! end* along the axis, so `Beam`, click, `+Y`, `2`, `Enter` draws a two-metre member upwards in `y`.
//!
//! **The beam snapping (`snap beam`) also writes one field, and it is the member's own language**: while
//! the crosshair is captured on a member the pointer slides **along** it, and the block asks for `From
//! start` - the distance from the start of that member to the point the crosshair stands on, live while
//! it moves and replaced by whatever the user types. Validating it queues `model beam split` (the beam
//! tool's far end instead adds the member it was drawing, which the model cuts where it lands); a value
//! outside the member is refused, the entry stays open and the command prints the warning.
//!
//! Two settings govern the whole thing (`CursorDisplay`): the span and the colour of the crosshair
//! with the size and the colour of its text, and the plates of the three fields - the one being
//! entered, the ones already locked, and the transparency they share.
//!
//! It is an egui overlay, like the selection overlay and the orientation gizmo: crisp text at any DPI,
//! nothing added to the scene, no picking pass. It draws what the tools publish in `NodeTool::cursor`
//! and `BeamTool::cursor`, and the only things it writes are its own transients (the three fields, the
//! beam's first end, the ortho direction, the `AimConstraint` the locks describe) and the OS pointer's
//! visibility. **Every change to the model is a queued command**, exactly like the line a user types
//! into the console.

use bevy::ecs::system::SystemParam;
use bevy::input::keyboard::{Key, KeyCode, KeyboardInput};
use bevy::input::mouse::MouseButton;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow, RequestRedraw};
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::PanelBands;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    BeamDisplay, BeamSnap, BeamTool, CursorDisplay, FontSettings, GhostMember, GuiColors,
    LengthUnit, NodeTool, SnapSettings, UnitSettings,
};
use crate::command::{CommandRequest, beam_add_command, beam_split_command, node_add_command};
use crate::i18n::Language;
use crate::model::Model;
use crate::model::units::{format_length, parse_length};
use crate::viewport::{
    AimConstraint, AxisDirection, MoveTool, OrbitCamera, ViewProjection, current_member_colour,
    pick_axis, world,
};

/// Id of the egui layer the crosshair is painted in.
const LAYER_ID: &str = "rfea_tool_cursor";

/// Id of the area the tool name and the three fields are laid out in.
const BLOCK_ID: &str = "rfea_tool_cursor_block";

/// Width of the crosshair strokes, in points.
const CROSSHAIR_WIDTH: f32 = 1.4;

/// Distance between the centre of the crosshair and the inner end of each stroke, in points.
///
/// The gap keeps the exact point the click uses readable instead of painted over.
pub(crate) const CROSSHAIR_GAP: f32 = 2.0;

/// Space between the crosshair and the block of text, in points.
pub(crate) const BLOCK_GAP: f32 = 8.0;

/// Space between two rows of the block, in points.
pub(crate) const ROW_GAP: f32 = 2.0;

/// Width the plate of one coordinate field is laid out in, in points.
///
/// A constant, wide enough for a coordinate in millimetres: the block does not jump as the digits
/// of a value arrive.
pub(crate) const FIELD_WIDTH: f32 = 72.0;

/// Width the block is laid out in, in points: an axis letter, the gap after it and its field.
pub(crate) const BLOCK_WIDTH: f32 = 100.0;

/// Padding of a plate, in points.
pub(crate) const PLATE_PADDING: i8 = 4;

/// Width of the line previewing the member being drawn, in points.
const PREVIEW_WIDTH: f32 = 1.6;

/// Shortest chain preview that stands for itself, in points.
///
/// Anything shorter is the point the last placement used, and a line of no length draws nothing:
/// the member just placed is drawn instead (see [`preview_line`]).
const PREVIEW_MIN: f32 = 1.0;

/// How many rows the block has: the tool's name and the three coordinates.
const ROWS: f32 = 4.0;

/// How many rows the block has while the ortho lock is on: the tool's name and its one field.
const ORTHO_ROWS: f32 = 2.0;

/// How many rows the block has while a member is captured: the tool's name and its one field.
const BEAM_ROWS: f32 = 2.0;

/// The letters the three fields are labelled with.
///
/// Axis letters are not translated: `X`, `Y` and `Z` are the same in every language, like the SI
/// symbols of the units.
const AXES: [&str; 3] = ["X", "Y", "Z"];

/// Which creation tool is in the user's hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// One point creates a node where the crosshair stands.
    Node,
    /// Two points create a beam between them.
    Beam,
}

impl Tool {
    /// The name written against the crosshair, in the interface language.
    fn label(self, language: &crate::i18n::Translations) -> &'static str {
        match self {
            Self::Node => language.cursor_node,
            Self::Beam => language.cursor_beam,
        }
    }
}

/// The armed creation tool, or `None` while none is in hand.
///
/// Only one tool is ever armed - the command bus enforces it - so this is also the answer to "which
/// name does the crosshair write".
fn armed(tool: NodeTool, beam_tool: BeamTool) -> Option<Tool> {
    if tool.armed {
        Some(Tool::Node)
    } else if beam_tool.armed {
        Some(Tool::Beam)
    } else {
        None
    }
}

/// The point `tool` publishes as the one it would create at, in metres.
fn aim(tool: Tool, node_tool: NodeTool, beam_tool: BeamTool) -> Option<DVec3> {
    match tool {
        Tool::Node => node_tool.cursor,
        Tool::Beam => beam_tool.cursor,
    }
}

/// What one field of a block of fields holds.
///
/// The creation crosshair's three coordinates and the move's two or three quantities share this
/// vocabulary: a field that has not been reached yet reads the value the tool publishes, the one
/// taking the keystrokes holds what the user typed, and the ones locked with `,` hold the value the
/// action will use.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Axis {
    /// Not reached yet: the field reads the value the tool publishes.
    Live,
    /// Taking the keystrokes: what the user typed, `None` while nothing was.
    Entering(Option<String>),
    /// Locked with `,`: the value the point will be placed with, in the field's own unit.
    Locked(f64),
}

impl Axis {
    /// The text the field shows, from the value the block stands on and the formatter of its unit.
    pub(crate) fn display(&self, live: f64, format: impl Fn(f64) -> String) -> String {
        match self {
            Self::Live | Self::Entering(None) => format(live),
            Self::Entering(Some(text)) => text.clone(),
            Self::Locked(value) => format(*value),
        }
    }

    /// The text the field shows, in the project length unit.
    fn text(&self, live: f64, unit: LengthUnit) -> String {
        self.display(live, |value| format_length(unit, value))
    }

    /// The value the field would place, parsed by `parse` from what it shows; `None` when what was
    /// typed is not a number of its unit.
    pub(crate) fn parsed(&self, live: f64, parse: impl Fn(&str) -> Option<f64>) -> Option<f64> {
        match self {
            Self::Live | Self::Entering(None) => Some(live),
            Self::Entering(Some(text)) => parse(text),
            Self::Locked(value) => Some(*value),
        }
    }

    /// The value the field would place, in metres; `None` when what was typed is not a length.
    fn value(&self, live: f64, unit: LengthUnit) -> Option<f64> {
        self.parsed(live, |text| parse_length(unit, text))
    }

    /// Whether the field is the one taking the keystrokes.
    fn is_entering(&self) -> bool {
        matches!(self, Self::Entering(_))
    }
}

/// What the crosshair is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    /// The point itself.
    #[default]
    First,
    /// The far end of a beam whose first end is already placed.
    Second,
}

/// One thing the user asked a block of fields to do.
///
/// The creation crosshair and the move block read the same keys through it, so a digit, a `.`, a
/// `,` and `Enter` mean the same thing in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stroke {
    /// A digit, a `.` or a `-` added to the field being entered.
    Type(char),
    /// Drop the last character of that field.
    Erase,
    /// `,` (or `Tab`): lock that field and hand the keystrokes to the next one.
    Next,
    /// `Enter`: place the point.
    Place,
}

/// How the graphical move expresses its vector in the block's fields.
///
/// The three manual modes are chosen with a key (`!`, `@`, `#`) and stay in hand for the rest of
/// the gesture, whatever snapping mode aims the pointer; [`Self::Auto`] is the default and follows
/// the geometry that aimed the move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum VectorMode {
    /// Follow the aim geometry: `Dist`/`θ` on the free plane, deltas on a capture, one axis field
    /// under `snap ortho`.
    #[default]
    Auto,
    /// `!`: polar - `Dist` and `θ` relative to the move origin.
    Polar,
    /// `@`: a relative vector - `ΔX`/`ΔY`/`ΔZ` (or `ΔY`/`ΔZ`) from the move origin.
    Relative,
    /// `#`: the new absolute coordinates of the move origin - `X`/`Y`/`Z` (or `Y`/`Z`).
    Absolute,
}

impl VectorMode {
    /// The mode `character` selects, if it is one of the three mode keys.
    ///
    /// A geometry-free symbol, like the axis letters: `!`, `@` and `#` are the same in every
    /// language and on every layout.
    pub(crate) fn from_key(character: char) -> Option<Self> {
        match character {
            '!' => Some(Self::Polar),
            '@' => Some(Self::Relative),
            '#' => Some(Self::Absolute),
            _ => None,
        }
    }
}

/// The move-vector mode a keypress asks for, read from the character its layout produced.
///
/// Matching the produced text (not the physical key) makes `!`, `@` and `#` work on layouts where
/// they need Shift or AltGr; a key that produces none of the three is not a mode key.
pub(crate) fn mode_key_of(key: &KeyboardInput) -> Option<VectorMode> {
    let produced = key
        .text
        .as_deref()
        .and_then(|text| text.chars().next())
        .or_else(|| match &key.logical_key {
            Key::Character(text) => text.chars().next(),
            _ => None,
        })?;
    VectorMode::from_key(produced)
}

/// Every key a block of fields understands, as the stroke it stands for.
///
/// The numpad and the top row are the same strokes: which one the user reaches for is not the
/// crosshair's business. `NumpadDecimal` is a decimal point - the key is labelled so - while `,`,
/// the numpad separator and `Tab` all move on to the next field: `Tab` is the comma's twin at any
/// time, for a keyboard that cannot reach the comma (it is kept away from egui's own focus
/// navigation, see [`crate::ui::keep_tab_for_the_blocks`]).
pub(crate) fn stroke_of(key: KeyCode) -> Option<Stroke> {
    Some(match key {
        KeyCode::Digit0 | KeyCode::Numpad0 => Stroke::Type('0'),
        KeyCode::Digit1 | KeyCode::Numpad1 => Stroke::Type('1'),
        KeyCode::Digit2 | KeyCode::Numpad2 => Stroke::Type('2'),
        KeyCode::Digit3 | KeyCode::Numpad3 => Stroke::Type('3'),
        KeyCode::Digit4 | KeyCode::Numpad4 => Stroke::Type('4'),
        KeyCode::Digit5 | KeyCode::Numpad5 => Stroke::Type('5'),
        KeyCode::Digit6 | KeyCode::Numpad6 => Stroke::Type('6'),
        KeyCode::Digit7 | KeyCode::Numpad7 => Stroke::Type('7'),
        KeyCode::Digit8 | KeyCode::Numpad8 => Stroke::Type('8'),
        KeyCode::Digit9 | KeyCode::Numpad9 => Stroke::Type('9'),
        KeyCode::Period | KeyCode::NumpadDecimal => Stroke::Type('.'),
        KeyCode::Minus | KeyCode::NumpadSubtract => Stroke::Type('-'),
        KeyCode::Backspace => Stroke::Erase,
        KeyCode::Comma | KeyCode::NumpadComma | KeyCode::Tab => Stroke::Next,
        KeyCode::Enter | KeyCode::NumpadEnter => Stroke::Place,
        _ => return None,
    })
}

/// Whether `character` may be appended to what the user typed so far.
///
/// One decimal point and a minus sign in front of the number keep a slip from producing a value that
/// can never be read back.
pub(crate) fn types(character: char, typed: &str) -> bool {
    match character {
        '.' => !typed.contains('.'),
        '-' => typed.is_empty(),
        _ => true,
    }
}

/// Publishes what the locked fields leave free, so the tools aim inside it.
///
/// The crosshair owns the locks; the viewport owns the ray. Handing the constraint over is what makes
/// the aim - and with it the crosshair and the node tool's ghost - slide on the locked plane or line
/// instead of standing still. It is written only when it changes: a resource that reports a change on
/// every frame would wake every system that reads it, and the idle shell would never sleep.
fn publish(
    state: &ToolCursor,
    constraint: &mut AimConstraint,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let wanted = state.constraint();
    if *constraint != wanted {
        *constraint = wanted;
        redraw.write(RequestRedraw);
    }
}

/// Publishes the member the crosshair is drawing, so the beam tool can ghost it in 3D.
///
/// `standing` is the point the crosshair stands on - the frozen one while the pointer is away - so
/// the ghost is the member the user sees being drawn, and it never blinks out during a pause. It is
/// written only when it changes, for the same reason as [`publish`]: a resource that reports a
/// change on every frame would wake every system that reads it, and the idle shell would never
/// sleep.
fn publish_ghost(
    state: &ToolCursor,
    standing: Option<DVec3>,
    tool: &mut BeamTool,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let wanted = match (state.tool, state.phase, state.origin, standing) {
        (Some(Tool::Beam), Phase::Second, Some(from), Some(to)) => Some(GhostMember { from, to }),
        _ => None,
    };
    if tool.ghost != wanted {
        tool.ghost = wanted;
        redraw.write(RequestRedraw);
    }
}

/// Applies one stroke to the entry and reports whether it asked for the point to be placed.
///
/// `live` is the point the crosshair stands on: what a field that was never typed in reads, and what
/// `,` (and `Tab`, its twin) locks a field to. `,` on the last field (`Z`) also **places** the point,
/// exactly like `Enter`.
fn apply(state: &mut ToolCursor, stroke: Stroke, live: DVec3, unit: LengthUnit) -> bool {
    // Placing is never refused by the fields: what the point is worth is decided when it is read
    // back, so a value that was locked cannot be unplaced by a later stroke.
    if stroke == Stroke::Place {
        return true;
    }
    // With all three fields locked there is nothing left to type into - and nothing left to lock:
    // `,` places exactly like `Enter`, while a keystroke is dropped.
    let Some(axis) = state.entering() else {
        return stroke == Stroke::Next;
    };
    match stroke {
        Stroke::Type(character) => {
            let Axis::Entering(text) = &mut state.fields[axis] else {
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
            if let Axis::Entering(Some(text)) = &mut state.fields[axis] {
                text.pop();
                if text.is_empty() {
                    state.fields[axis] = Axis::Entering(None);
                }
            }
            false
        }
        Stroke::Next => {
            // The ortho entry is one field, and which axis it is on belongs to the pointer: there is
            // no next field to hand the keystrokes to, so `,` means nothing here. The beam-snap entry
            // is one field too - the distance from the member's start - and it is placed with
            // `Enter` or a click.
            if state.ortho_entry().is_some() || state.beam_snap.is_some() {
                return false;
            }
            let Some(value) = state.fields[axis].value(coordinate(live, axis), unit) else {
                // What was typed is not a length: nothing is locked, so the field stays the one
                // taking the keystrokes and the user can fix it.
                return false;
            };
            state.fields[axis] = Axis::Locked(value);
            // The fields lock left to right, so the lock with no field after it is the last one: the
            // point is complete and `,` places it - the same gesture as `Enter`, which is what the
            // trailing `,` of a typed `1.5 , -2 , 0 ,` is for.
            match state.fields.get_mut(axis + 1) {
                Some(next) => {
                    *next = Axis::Entering(None);
                    false
                }
                None => true,
            }
        }
        Stroke::Place => true,
    }
}

/// One coordinate of `point`, by field index.
fn coordinate(point: DVec3, axis: usize) -> f64 {
    match axis {
        0 => point.x,
        1 => point.y,
        _ => point.z,
    }
}

/// The point the three fields describe, in metres, or `None` when one of them is not a length.
///
/// A field that was never typed in places the coordinate the crosshair stands on, so a click with
/// nothing entered places exactly the point the tool published.
fn point_of(state: &ToolCursor, live: DVec3, unit: LengthUnit) -> Option<DVec3> {
    Some(DVec3::new(
        state.fields[0].value(live.x, unit)?,
        state.fields[1].value(live.y, unit)?,
        state.fields[2].value(live.z, unit)?,
    ))
}

/// Places a validated point and reports the line it queues, if any.
///
/// A validated end always restarts the fields, ready for the next point - and a **finished member
/// hands its far end on as the next member's first end**, so members chain: the crosshair asks for the
/// next far end straight away, and `Esc` - the beam tool's own `… off` line - ends the chain. The one
/// case that places nothing is a far end landing on the member's first one: the model refuses a member
/// with no length, so the far end stays open for another try - which is also what makes a click on the
/// end just placed harmless.
fn place(state: &mut ToolCursor, tool: Tool, point: DVec3, unit: LengthUnit) -> Option<String> {
    match (tool, state.phase) {
        (Tool::Node, _) => {
            state.restart();
            Some(node_add_command(point, unit))
        }
        (Tool::Beam, Phase::First) => {
            // The end is taken; the crosshair now asks for its pair.
            state.origin = Some(point);
            state.phase = Phase::Second;
            state.placed = None;
            state.restart();
            None
        }
        (Tool::Beam, Phase::Second) => {
            let from = state.origin?;
            if from == point {
                return None;
            }
            // The far end becomes the next member's first end: the chain continues without another
            // click, and the echo of the placed end is the member the user just drew - which is
            // previewed (`placed`) until the scene derives it.
            state.origin = Some(point);
            state.placed = Some(Placed { from, to: point });
            state.restart();
            Some(beam_add_command(from, point, unit))
        }
    }
}

/// Places the point a validated **distance along a member** asks for, and reports the line it
/// queues.
///
/// The node tool creates the node on the member and cuts it (`model beam split`), and so does the
/// beam tool's **first** end: the cut node is where the member the user is drawing starts. A far
/// end is an ordinary member end - `model beam add` creates the node and cuts the member that end
/// lands on, in the model itself - so the two halves of the same gesture both cut, in one change.
/// A far end landing on the point its member starts at is refused (the model refuses a member of
/// no length), so the entry stays open for another try.
fn beam_snap_place(
    state: &mut ToolCursor,
    tool: Tool,
    snap: BeamSnap,
    point: DVec3,
    distance: f64,
    unit: LengthUnit,
) -> Option<String> {
    match (tool, state.phase) {
        (Tool::Node, _) => {
            state.restart();
            Some(beam_split_command(snap.beam, distance, unit))
        }
        (Tool::Beam, Phase::First) => {
            state.origin = Some(point);
            state.phase = Phase::Second;
            state.placed = None;
            state.restart();
            Some(beam_split_command(snap.beam, distance, unit))
        }
        (Tool::Beam, Phase::Second) => {
            let from = state.origin?;
            if from == point {
                return None;
            }
            state.origin = Some(point);
            state.placed = Some(Placed { from, to: point });
            state.restart();
            Some(beam_add_command(from, point, unit))
        }
    }
}

/// Where the block of text goes: beside the crosshair, never on it.
///
/// Right and below by default; each axis flips to the other side when the block would leave the band
/// the 3D view keeps, so it stays out of the panels and out of the crosshair's way. A view too small
/// for either side keeps it inside the band anyway.
pub(crate) fn anchor(
    centre: egui::Pos2,
    block: egui::Vec2,
    area: egui::Rect,
    gap: f32,
) -> egui::Pos2 {
    let x = if centre.x + gap + block.x <= area.max.x {
        centre.x + gap
    } else {
        centre.x - gap - block.x
    };
    let y = if centre.y + gap + block.y <= area.max.y {
        centre.y + gap
    } else {
        centre.y - gap - block.y
    };
    egui::pos2(
        x.clamp(area.min.x, (area.max.x - block.x).max(area.min.x)),
        y.clamp(area.min.y, (area.max.y - block.y).max(area.min.y)),
    )
}

/// What the block takes, estimated before it is laid out: `rows` rows of text, one field wide.
pub(crate) fn block_size(display: CursorDisplay, rows: f32) -> egui::Vec2 {
    egui::vec2(BLOCK_WIDTH, rows * (display.text_size() + ROW_GAP))
}

/// The screen position of `point`, or `None` when it is behind the camera.
pub(crate) fn screen_point(
    camera: &OrbitCamera,
    window: egui::Rect,
    mode: ViewProjection,
    point: DVec3,
) -> Option<egui::Pos2> {
    let size = Vec2::new(window.width(), window.height());
    let projected = camera.project(world(point), size, mode)?;
    Some(egui::pos2(
        window.min.x + projected.position.x,
        window.min.y + projected.position.y,
    ))
}

/// The line the crosshair previews this frame, in points.
///
/// `chain` is the member being drawn - its first end, and the point the next click would use - and
/// `placed` is the member the last placement queued. A chain preview shorter than [`PREVIEW_MIN`]
/// draws nothing, and it is exactly what the frame that placed the far end would show: the model
/// applies the queued line on the next frame and the entry has already chained to that end, so the
/// member just placed stands in for the preview - the member the user just drew never blinks out
/// while the scene catches up. A missing chain (an end behind the camera) leaves the placed member to
/// speak for itself the same way.
fn preview_line(
    chain: Option<[egui::Pos2; 2]>,
    placed: Option<[egui::Pos2; 2]>,
) -> Option<[egui::Pos2; 2]> {
    match chain {
        Some([from, to]) if from.distance(to) >= PREVIEW_MIN => Some([from, to]),
        _ => placed,
    }
}

/// The plate a coordinate field is drawn on: the surface it represents, translucent.
///
/// The fills come from the crosshair settings - and, for a field that was never reached, from the
/// colour scheme - so nothing in the block is a colour of its own.
fn plate(surface: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(surface.r(), surface.g(), surface.b(), alpha)
}

/// Whether the pointer is inside the primary window.
///
/// The window reports **no** cursor position while the pointer is outside it (`CursorLeft`), which is
/// how a pointer that went past the window's edge - on its way to another window, say - is told apart
/// from one standing on the 3D view: the crosshair reads no point in either case, but only the second
/// one is meant to be drawn.
pub(crate) fn pointer_in_window(windows: &Query<&Window, With<PrimaryWindow>>) -> bool {
    windows
        .single()
        .is_ok_and(|window| window.cursor_position().is_some())
}

/// Shows or hides the OS pointer, writing the window only when the state really changes.
///
/// The crosshair *is* the pointer while a tool is armed, so the system one is hidden to keep the two
/// from showing at once. Bevy reacts to a changed [`CursorOptions`] by asking the platform, so writing
/// it every frame would keep the shell awake for nothing.
fn set_pointer_hidden(
    pointers: &mut Query<&mut CursorOptions, With<PrimaryWindow>>,
    hidden: bool,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let Ok(mut options) = pointers.single_mut() else {
        return;
    };
    if options.visible == !hidden {
        return;
    }
    options.visible = !hidden;
    redraw.write(RequestRedraw);
}

/// What the crosshair reads and draws with.
///
/// Grouped into one [`SystemParam`] so the system keeps a handful of parameters, and so the set of
/// resources the overlay is allowed to look at stays in one auditable place.
#[derive(SystemParam)]
pub(crate) struct CursorScene<'w> {
    /// Span and colour of the crosshair, size and colour of the text, the two plates.
    display: Res<'w, CursorDisplay>,
    /// The colour scheme: the plate of a field that was never reached.
    colors: Res<'w, GuiColors>,
    /// The menu font size, which the band the 3D view keeps is measured from.
    fonts: Res<'w, FontSettings>,
    /// The project length unit the coordinates are shown and typed in.
    units: Res<'w, UnitSettings>,
    /// The node tool: armed flag and the point it would create at.
    tool: Res<'w, NodeTool>,
    /// The beam tool: armed flag and the point it would create at - and the member the crosshair
    /// publishes for it to ghost.
    beam_tool: ResMut<'w, BeamTool>,
    /// The modes of the editing tools: the ortho lock decides what the fields of the block are.
    snap: Res<'w, SnapSettings>,
    /// The beam display: the preview of the end already taken is drawn at its thickness and
    /// transparency.
    beams: Res<'w, BeamDisplay>,
    /// The model: the preview line takes the colour of the group the member will join.
    model: Res<'w, Model>,
    /// The projection the point is projected with.
    projection: Res<'w, ViewProjection>,
    /// The graphical move: while its origin pick is armed it owns the aim constraint, so the
    /// crosshair's "nothing in hand" branch leaves that resource alone.
    move_tool: Res<'w, MoveTool>,
    /// The band the docked panels leave to the 3D view.
    bands: PanelBands<'w>,
    /// The panels' hit test: a panel under the pointer owns it, not the crosshair.
    capture: Res<'w, UiPointerCapture>,
}

/// Draws the creation crosshair, its tool name and its three coordinate fields, and turns the keys
/// and the clicks into the command a creation is made of.
///
/// The model is never written from here: a validated point becomes one `model … add` line, queued
/// like any other command, so a typed coordinate and a click are the same action and the same history
/// entry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tool_cursor(
    mut contexts: EguiContexts,
    mut state: ResMut<ToolCursor>,
    mut scene: CursorScene,
    mut constraint: ResMut<AimConstraint>,
    language: Res<Language>,
    egui_wants: Res<EguiWantsInput>,
    mut keyboard: MessageReader<KeyboardInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    cameras: Query<&OrbitCamera>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut pointers: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let hand = armed(*scene.tool, *scene.beam_tool);
    // A change of tool throws the entry away: a point typed for a node is not a member's end. A change
    // of the ortho lock - or of a captured member - restarts its fields, which mean something else in
    // the other modes.
    let capture = match hand {
        Some(Tool::Node) => scene.tool.beam_snap,
        Some(Tool::Beam) => scene.beam_tool.beam_snap,
        None => None,
    };
    // Whether an **object snap** holds the pointer this frame. The ortho mode stays armed while it
    // does - the viewport keeps aiming on the axis - but the point is the object's, so the block
    // shows the coordinates of the captured node or middle instead of the one ortho distance
    // (`ToolCursor::ortho_entry`).
    let held = match hand {
        Some(Tool::Node) => scene.tool.middle.is_some(),
        Some(Tool::Beam) => scene.beam_tool.snap.is_some() || scene.beam_tool.middle.is_some(),
        None => false,
    };
    state.hand(hand, scene.snap.ortho, capture, held);
    // The keys belong to the crosshair unless a dialog, a popup or the console prompt owns the
    // keyboard - and they are drained every frame either way, so a keystroke typed into the prompt is
    // never replayed into a field once the prompt is gone.
    if hand.is_none() || egui_wants.wants_any_keyboard_input() {
        keyboard.clear();
    }
    let Some(tool) = hand else {
        // Nothing is in hand: `state.hand(None, …)` above has already thrown the entry away, so there
        // is nothing to draw and nothing to keep. The move's origin pick owns the aim constraint
        // while it is armed, so the crosshair leaves that resource alone then.
        if !scene.move_tool.is_origin() {
            publish(&state, &mut constraint, &mut redraw);
        }
        publish_ghost(&state, None, &mut scene.beam_tool, &mut redraw);
        set_pointer_hidden(&mut pointers, false, &mut redraw);
        return;
    };

    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let area = scene.bands.view_area(ctx.viewport_rect(), *scene.fonts);

    // The pointer is away from the 3D view - over a panel, over another window, or outside the window
    // altogether (the window reports no cursor position then) - so nothing about it is read this
    // frame: it does not aim, it does not type and it does not click. Leaving the view is a **pause**,
    // not a cancel: the entry keeps the member's first end, its phase, its fields and its axis, and
    // the ghost goes on being drawn where the pointer left it.
    let away = !pointer_in_window(&windows) || scene.capture.over_ui();
    // The point the crosshair stands on is the point the tool aimed at: the pointer's ray cut by the
    // axes the user has locked, so the free coordinates keep following the mouse.
    let live = (!away)
        .then(|| aim(tool, *scene.tool, *scene.beam_tool))
        .flatten();
    // Where the overlay stands: the live aim, or - while the pointer is away - the last point it stood
    // on, so the ghost beam stays on screen at its latest position. A pointer that *is* on the view but
    // has no answer (a view edge-on to the ground, parallel to a locked plane) leaves no point at all:
    // a frozen one would be a lie, so nothing is drawn rather than a stale ghost.
    let standing = match live {
        Some(point) => Some(point),
        None if away => state.held,
        None => None,
    };
    let Some(standing) = standing else {
        // Nothing was ever aimed at since the entry began: there is no ghost to hold.
        keyboard.clear();
        publish(&state, &mut constraint, &mut redraw);
        publish_ghost(&state, None, &mut scene.beam_tool, &mut redraw);
        set_pointer_hidden(&mut pointers, false, &mut redraw);
        return;
    };
    if let Some(point) = live {
        // Remembered for the frames where the pointer is away: that is the ghost's latest position.
        state.remember(point);
    }

    let unit = scene.units.length;
    // Which axis the member being drawn is on is the pointer's answer, and the pointer is read on the
    // screen: the camera has to be in hand before the constraint is published and before the label is
    // drawn. A missing camera (no viewport yet) or a pointer outside the window leaves the last axis.
    let camera = cameras.single().ok();
    let pointer = ctx.input(|input| input.pointer.latest_pos());
    let size = Vec2::new(area.width(), area.height());
    let pick = |state: &ToolCursor| -> Option<AxisDirection> {
        let offset = pointer? - area.min.to_vec2();
        pick_axis(
            Vec2::new(offset.x, offset.y),
            state.ortho_origin()?,
            camera?,
            size,
            *scene.projection,
        )
    };
    // Only a pointer that is on the view feeds the entry: the axis pick, the keystrokes and the click
    // are its own, never the frozen point's.
    if let Some(point) = live {
        // The axis is picked from the pointer before the keys are read, so this frame's label and this
        // frame's `Enter` agree.
        let picked = pick(&state);
        state.track(picked);
        let mut validate = false;
        // The keys are applied in the order they arrived: one frame can carry several, and a value typed
        // fast must still read the way it was typed.
        for key in keyboard.read() {
            if !key.state.is_pressed() {
                continue;
            }
            if let Some(stroke) = stroke_of(key.key_code) {
                validate |= apply(&mut state, stroke, point, unit);
            }
        }
        // A left click in the view places the point as well: the crosshair is the creation gesture.
        let clicked = buttons.just_pressed(MouseButton::Left)
            && !egui_wants.wants_pointer_input()
            && ctx
                .input(|input| input.pointer.hover_pos())
                .is_some_and(|pos| area.contains(pos));
        if clicked {
            validate = true;
        }
        if validate {
            // Each entry holds what its one gesture places, never what the pointer is over: the
            // member snapped to holds a *distance* from its start, the ortho entry a distance from
            // the first end, and the three fields their own coordinates.
            if let Some((snap, live_distance)) = state.beam_field() {
                if let Some(distance) = state.fields[0].value(live_distance, unit) {
                    match snap.point_at(distance) {
                        Some(target) => {
                            if let Some(line) =
                                beam_snap_place(&mut state, tool, snap, target, distance, unit)
                            {
                                requests.write(CommandRequest::new(line));
                            }
                        }
                        // Outside the member: nothing is placed and the field stays open, while the
                        // line - which the command refuses - tells the user why.
                        None => {
                            requests.write(CommandRequest::new(beam_split_command(
                                snap.beam, distance, unit,
                            )));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
            } else {
                let placed = if state.ortho_entry().is_some() {
                    state.ortho_point(point, unit)
                } else {
                    point_of(&state, point, unit)
                };
                if let Some(placed) = placed {
                    if let Some(line) = place(&mut state, tool, placed, unit) {
                        requests.write(CommandRequest::new(line));
                    }
                    redraw.write(RequestRedraw);
                }
            }
        }
        // A placement may have just taken the first end: the axis is picked again from the same pointer,
        // so the one field is labelled right on the frame the member starts.
        let picked = pick(&state);
        state.track(picked);
    } else {
        // The pointer is away: its keystrokes belong to whatever it is over, so they are dropped rather
        // than replayed into a field later.
        keyboard.clear();
    }
    // What the locked fields leave free is what the tools aim inside - published after the keys, so a
    // `,` constrains the aim from the next frame on, and after a placement, so the crosshair goes back
    // to the ground plane with the fields.
    publish(&state, &mut constraint, &mut redraw);

    let Some(camera) = camera else {
        publish_ghost(&state, None, &mut scene.beam_tool, &mut redraw);
        set_pointer_hidden(&mut pointers, false, &mut redraw);
        return;
    };
    let Some(centre) = screen_point(camera, area, *scene.projection, standing)
        .filter(|centre| area.contains(*centre))
    else {
        publish_ghost(&state, None, &mut scene.beam_tool, &mut redraw);
        set_pointer_hidden(&mut pointers, false, &mut redraw);
        return;
    };
    // The member the crosshair is drawing, for the beam tool to ghost in the scene: its first end
    // and the point the crosshair stands on - the frozen one while the pointer is away, so the
    // translucent cylinder stays where the user left it.
    publish_ghost(&state, Some(standing), &mut scene.beam_tool, &mut redraw);

    let display = scene.display.clamped();
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new(LAYER_ID),
        ))
        .with_clip_rect(area);

    // The member being drawn, drawn the way the tool previews it: it is the only feedback that
    // member has until it exists. Once its far end is placed the chain restarts at that end, and the
    // model only applies the queued line on the next frame - so a preview that collapsed onto the
    // end would leave the member the user just drew off screen until the scene derives it. The
    // member just placed stands in for it while the chain preview is that short (`preview_line`).
    // The line carries the same transparency as the 3D ghost the beam tool draws (`beams ghost
    // opacity`), so the two are one preview - and the member turns opaque once it exists.
    if tool == Tool::Beam && state.phase == Phase::Second {
        let project = |point: DVec3| screen_point(camera, area, *scene.projection, point);
        let chain = state.origin.and_then(project).map(|from| [from, centre]);
        let placed = state
            .placed
            .and_then(|placed| Some([project(placed.from)?, project(placed.to)?]));
        if let Some([from, to]) = preview_line(chain, placed) {
            // The member the line promises will join the current group, so it is painted in the
            // colour of that group - the same one the ghost cylinder uses.
            let colour = current_member_colour(&scene.model);
            painter.line_segment(
                [from, to],
                egui::Stroke::new(
                    PREVIEW_WIDTH,
                    egui::Color32::from_rgba_unmultiplied(
                        colour.r(),
                        colour.g(),
                        colour.b(),
                        scene.beams.ghost_alpha(),
                    ),
                ),
            );
        }
    }
    paint_crosshair(&painter, centre, display);

    // The block of text: the tool's name, then the fields - three coordinates, the one distance the
    // ortho lock reads, or the distance along the member the beam snapping captured - in an area of
    // its own. It takes no pointer and no keyboard: the crosshair itself does.
    draw_block(
        &ctx,
        Block {
            label: tool.label(language.translations()),
            centre,
            point: standing,
            area,
            display,
            colors: *scene.colors,
            unit,
            fields: &state.fields,
            ortho: state.ortho_field(standing),
            beam: state.beam_field().map(|(_, distance)| distance),
            beam_label: language.translations().cursor_from_start,
        },
    );
    // The OS pointer is hidden only while the crosshair stands in its place: over a panel or outside
    // the window the user needs it, and the ghost is only a frozen picture of where it left.
    set_pointer_hidden(&mut pointers, live.is_some(), &mut redraw);
}

/// What one pass of the block of text draws.
struct Block<'a> {
    /// The tool's name, already translated.
    label: &'static str,
    /// Where the crosshair stands, in points.
    centre: egui::Pos2,
    /// The point the crosshair stands on, in metres: what the untouched fields read.
    point: DVec3,
    /// The band the 3D view keeps: the block never leaves it.
    area: egui::Rect,
    /// The span, colour, text and plate settings of the crosshair.
    display: CursorDisplay,
    /// The colour scheme, for the plate of a field that was never reached.
    colors: GuiColors,
    /// The unit the coordinates are shown and typed in.
    unit: LengthUnit,
    /// The three fields, left to right.
    fields: &'a [Axis; 3],
    /// The one field of the ortho lock - the direction the member is taking and the distance the
    /// crosshair stands at - or `None` while the member has no first end yet.
    ortho: Option<(AxisDirection, f64)>,
    /// The distance from the start of the member the beam snapping captured, in metres, while a
    /// member is captured.
    beam: Option<f64>,
    /// The name of that field, already translated (`From start`).
    beam_label: &'static str,
}

/// Draws the tool name and its fields beside the crosshair: the three coordinates, the single
/// distance the ortho lock reads, or the single distance along the captured member.
///
/// Split from the system so a headless pass can lay the block out and read its text back.
fn draw_block(ctx: &egui::Context, block: Block<'_>) {
    let Block {
        label,
        centre,
        point,
        area,
        display,
        colors,
        unit,
        fields,
        ortho,
        beam,
        beam_label,
    } = block;
    let gap = display.half_span().max(CROSSHAIR_GAP) + BLOCK_GAP;
    let rows = if beam.is_some() {
        BEAM_ROWS
    } else if ortho.is_some() {
        ORTHO_ROWS
    } else {
        ROWS
    };
    let position = anchor(centre, block_size(display, rows), area, gap);
    let font = egui::FontId::proportional(display.text_size());

    egui::Area::new(egui::Id::new(BLOCK_ID))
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
                    egui::RichText::new(label)
                        .font(font.clone())
                        .color(display.text_color()),
                )
                .selectable(false),
            );
            match (beam, ortho) {
                // One field, named `From start`: the distance from the start of the member the beam
                // snapping captured, live while the crosshair slides along it.
                (Some(distance), _) => {
                    row(ui, beam_label, &fields[0], distance, unit, display, colors)
                }
                // One field, labelled with the axis and the direction the member is taking: the
                // number is the distance from its first end, which is what the user types.
                (None, Some((direction, distance))) => row(
                    ui,
                    direction.label(),
                    &fields[0],
                    distance,
                    unit,
                    display,
                    colors,
                ),
                (None, None) => {
                    for (axis, letter) in AXES.into_iter().enumerate() {
                        row(
                            ui,
                            letter,
                            &fields[axis],
                            coordinate(point, axis),
                            unit,
                            display,
                            colors,
                        );
                    }
                }
            }
        });
}

/// Draws one row of a block of fields: its name, then its value on the plate its state calls for.
///
/// The field taking the keystrokes is plated with the crosshair's `field` colour, a field the user
/// has locked with its `locked` colour, and a field that still reads the pointer with the frame
/// surface - all three at the one transparency the crosshair settings share. Shared with the move
/// block (`crate::ui::move_block`), whose rows name and format their quantities differently but are
/// drawn exactly like these.
pub(crate) fn field_row(
    ui: &mut egui::Ui,
    letter: &str,
    axis: &Axis,
    text: String,
    display: CursorDisplay,
    colors: GuiColors,
) {
    let surface = if axis.is_entering() {
        display.field_color()
    } else if matches!(axis, Axis::Locked(_)) {
        display.locked_color()
    } else {
        colors.background_frame
    };
    let font = egui::FontId::proportional(display.text_size());
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(letter)
                    .font(font.clone())
                    .color(display.text_color()),
            )
            .selectable(false),
        );
        egui::Frame::NONE
            .fill(plate(surface, display.plate_alpha()))
            .inner_margin(egui::Margin::symmetric(PLATE_PADDING, 1))
            .show(ui, |ui| {
                // A constant width, so the block does not jump as the digits of a value arrive.
                ui.set_min_width(FIELD_WIDTH);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .font(font)
                            .color(display.text_color()),
                    )
                    .selectable(false),
                );
            });
    });
}

/// Draws one prompt row of a block: a text the tool is asking the user for - `Select 1st line` -
/// on the plate a field that still reads the pointer wears, with no value beside it.
///
/// The section editor's fillet tool asks for its two lines with it, in the block beside the
/// crosshair the way the other tools ask for a number.
pub(crate) fn prompt_row(ui: &mut egui::Ui, text: &str, display: CursorDisplay, colors: GuiColors) {
    let font = egui::FontId::proportional(display.text_size());
    egui::Frame::NONE
        .fill(plate(colors.background_frame, display.plate_alpha()))
        .inner_margin(egui::Margin::symmetric(PLATE_PADDING, 1))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(font)
                        .color(display.text_color()),
                )
                .selectable(false),
            );
        });
}

/// One row of the creation crosshair, its value formatted in the project length unit.
fn row(
    ui: &mut egui::Ui,
    letter: &str,
    axis: &Axis,
    live: f64,
    unit: LengthUnit,
    display: CursorDisplay,
    colors: GuiColors,
) {
    field_row(ui, letter, axis, axis.text(live, unit), display, colors);
}

/// Paints the crosshair: four strokes around the point, in the colour and at the span the user chose.
///
/// Shared with the move block, which stands its own crosshair on the point a grabbed node would
/// land on.
pub(crate) fn paint_crosshair(painter: &egui::Painter, centre: egui::Pos2, display: CursorDisplay) {
    let half = display.half_span().max(CROSSHAIR_GAP);
    let stroke = egui::Stroke::new(CROSSHAIR_WIDTH, display.color());
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let direction = egui::vec2(dx, dy);
        painter.line_segment(
            [
                centre + direction * CROSSHAIR_GAP,
                centre + direction * half,
            ],
            stroke,
        );
    }
}

/// The member the last placement queued: its two ends, in metres.
///
/// The model applies the queued `model beam add` on the frame **after** the placement, so the frame
/// that places the far end has nothing to show at the end of its chain - the preview line would be a
/// point. Drawing this member instead is what keeps the member the user just drew on screen until
/// the scene derives it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    /// The first end of the member, in metres.
    from: DVec3,
    /// Its far end - the next member's first end.
    to: DVec3,
}

/// The entry of the creation crosshair: the three fields, the point they stand on, the member's first
/// end and the axis the ortho lock is on.
///
/// Widget-owned transient state: nothing here is persisted, undoable or a setting - the crosshair
/// draws what the tools published and what the user is typing, and every creation leaves here as a
/// queued command.
#[derive(Resource, Debug)]
pub(crate) struct ToolCursor {
    /// The tool the entry belongs to; a change of hand throws the entry away.
    tool: Option<Tool>,
    /// Whether the ortho lock of the beam tool is on, read from the snapping settings every frame.
    ortho: bool,
    /// The three fields, left to right.
    fields: [Axis; 3],
    /// The axis the ortho lock is on, kept from the last point the pointer offered: a pointer that
    /// stands exactly on the first end proposes no axis, and the label must not blink out.
    direction: AxisDirection,
    /// The point of the member the tool captured this frame, while `snap beam` is on.
    ///
    /// It carries the member's id and its two ends as well, so the block can read the distance from
    /// the member's start and the placement can turn a typed distance back into a point.
    beam_snap: Option<BeamSnap>,
    /// Whether a member was captured when the entry started.
    ///
    /// The block means something else while it is (one distance instead of the three coordinates),
    /// so a capture taken or released restarts the fields - and the flag is what tells the two
    /// apart, because the captured point itself moves along the member every frame.
    beam_captured: bool,
    /// Whether an **object snap** held the pointer when the entry last saw it - a captured node or a
    /// captured middle.
    ///
    /// The ortho mode stays armed while it does (the viewport keeps aiming on the axis and this
    /// struct keeps publishing it), but the point is the captured object's, so the entry is not the
    /// ortho one (`ortho_entry`): the block shows the three coordinates and a click or `Enter` places
    /// the node or the middle the pointer is on. A capture taken or released restarts the fields,
    /// like `beam_captured` does, because what they mean changes with it.
    captured: bool,
    /// What the crosshair is waiting for.
    phase: Phase,
    /// The first end of the member being drawn, in metres.
    origin: Option<DVec3>,
    /// The member the last placement queued, from its first end to its far end, in metres.
    ///
    /// The model applies the queued line on the frame after the placement, and the chain restarts at
    /// that far end, so the frame that placed it would preview a line of no length - the member the
    /// user just drew would blink out until the scene derived it. The member is drawn instead while
    /// the chain preview is that short (`preview_line`), and the next placement replaces it.
    placed: Option<Placed>,
    /// The last point the crosshair stood on while the pointer was on the 3D view.
    ///
    /// Kept so the frames whose pointer is away (over a panel, over another window, outside the window)
    /// can go on drawing the ghost where the user left it instead of dropping it; cleared with the
    /// entry (`abandon`), because it belongs to the member being drawn.
    held: Option<DVec3>,
}

impl Default for ToolCursor {
    /// Nothing typed, nothing taken, and the crosshair following the pointer.
    fn default() -> Self {
        Self {
            tool: None,
            ortho: false,
            fields: fresh(),
            direction: AxisDirection::default(),
            beam_snap: None,
            beam_captured: false,
            captured: false,
            phase: Phase::First,
            origin: None,
            placed: None,
            held: None,
        }
    }
}

/// The three fields of an entry that has not started: the first one takes the keystrokes.
pub(crate) fn fresh() -> [Axis; 3] {
    [Axis::Entering(None), Axis::Live, Axis::Live]
}

impl ToolCursor {
    /// Records the tool in hand, the ortho lock, the captured member and whether an object snap holds
    /// the pointer, throwing the entry away when what the fields mean changes.
    ///
    /// A change of tool throws the whole entry away - a point typed for a node is not a member's end.
    /// A change of the ortho *mode* only restarts the fields: the first end in hand is still the end
    /// the user placed, but what is typed from now on means something else (a distance along an axis
    /// instead of up to three coordinates). A member captured by `snap beam`, or a node or middle an
    /// object snap took, changes them the same way: the block asks for one distance along the member
    /// instead of three coordinates, or for the three coordinates instead of the ortho distance.
    fn hand(
        &mut self,
        tool: Option<Tool>,
        ortho: bool,
        beam_snap: Option<BeamSnap>,
        captured: bool,
    ) {
        if self.tool != tool {
            self.tool = tool;
            self.abandon();
        }
        if self.ortho != ortho {
            self.ortho = ortho;
            self.restart();
        }
        let beam = beam_snap.is_some();
        if self.beam_captured != beam || self.captured != captured {
            self.beam_captured = beam;
            self.captured = captured;
            self.restart();
        }
        self.beam_snap = beam_snap;
    }

    /// The index of the field taking the keystrokes: the first one that is not locked.
    fn entering(&self) -> Option<usize> {
        self.fields
            .iter()
            .position(|axis| !matches!(axis, Axis::Locked(_)))
    }

    /// The value a field holds, when the user has locked it.
    fn locked(&self, axis: usize) -> Option<f64> {
        match self.fields[axis] {
            Axis::Locked(value) => Some(value),
            _ => None,
        }
    }

    /// The first end of the member the ortho lock confines the pointer to, when that is what is being
    /// drawn.
    ///
    /// The lock belongs to the beam tool's *far* end - the first end of a member is placed like a node,
    /// free on the ground - so this answers `Some` exactly while a member is half drawn and the mode is
    /// on. It is what `constraint` publishes: the lock stays armed while an object snap holds the
    /// pointer, so the aim falls straight back on the axis when the pointer leaves the object.
    fn ortho_origin(&self) -> Option<DVec3> {
        (self.ortho && self.tool == Some(Tool::Beam) && self.phase == Phase::Second)
            .then_some(self.origin)
            .flatten()
    }

    /// The **ortho entry**: one distance from the first end along the picked axis, while the lock is
    /// armed and no object snap holds the pointer.
    ///
    /// The ortho mode only says which line the pointer runs along when nothing is under it, so a
    /// captured node or middle suspends the entry without disarming the lock: the block shows the
    /// three coordinates and a click or `Enter` places the captured point, while `constraint` keeps
    /// publishing the axis (see `AimConstraint::lets_object_snaps`).
    fn ortho_entry(&self) -> Option<DVec3> {
        self.ortho_origin().filter(|_| !self.captured)
    }

    /// Keeps the ortho direction following the pointer.
    ///
    /// The axis is picked on the screen by the viewport (`pick_axis`), because that is where the user
    /// sees it: straight up from the first end is `+Z`, straight down `-Z`, and along one of the drawn
    /// ground axes is `±X` / `±Y`. A pointer standing on the first end (or one whose axis aims at the
    /// camera) picks nothing, and the last direction is kept - the label must not blink out.
    fn track(&mut self, picked: Option<AxisDirection>) {
        if let Some(direction) = picked {
            self.direction = direction;
        }
    }

    /// The one field the ortho lock shows: the direction the member is taking, and the distance from
    /// its first end to the point the crosshair stands on, in metres.
    fn ortho_field(&self, live: DVec3) -> Option<(AxisDirection, f64)> {
        let origin = self.ortho_entry()?;
        Some((self.direction, (live - origin).dot(self.direction.unit())))
    }

    /// The point the ortho field would place: the first end moved along the locked axis by the distance
    /// the field holds; `None` when what was typed is not a length.
    fn ortho_point(&self, live: DVec3, unit: LengthUnit) -> Option<DVec3> {
        let (direction, distance) = self.ortho_field(live)?;
        let distance = self.fields[0].value(distance, unit)?;
        Some(direction.offset(self.origin?, distance))
    }

    /// The one field the beam snapping shows: the captured member and the distance from its start
    /// to the point the crosshair stands on, in metres.
    fn beam_field(&self) -> Option<(BeamSnap, f64)> {
        let snap = self.beam_snap?;
        Some((snap, snap.distance()))
    }

    /// What the locked fields pin the aim to - the crosshair's half of the aiming.
    ///
    /// The fields lock left to right, so the four cases are the only ones that can happen, and the
    /// type says so: nothing locked leaves the pointer the ground plane, one lock leaves a vertical
    /// plane, two leave a vertical line, and three leave nothing at all. The ortho lock is the other
    /// kind: the pointer keeps one axis of the world, through the member's first end.
    fn constraint(&self) -> AimConstraint {
        if let Some(origin) = self.ortho_origin() {
            return AimConstraint::Ortho {
                origin,
                axis: self.direction,
            };
        }
        match (self.locked(0), self.locked(1), self.locked(2)) {
            (None, _, _) => AimConstraint::Ground,
            (Some(x), None, _) => AimConstraint::Plane(x),
            (Some(x), Some(y), None) => AimConstraint::Line { x, y },
            (Some(x), Some(y), Some(z)) => AimConstraint::Point(DVec3::new(x, y, z)),
        }
    }

    /// Puts the fields back to the start of an entry - `X` taking the keystrokes again.
    fn restart(&mut self) {
        self.fields = fresh();
    }

    /// Keeps the point the crosshair stood on, so the frames whose pointer is away from the view can
    /// go on drawing the ghost there.
    ///
    /// Written only when the point really moved: a pointer that stands still leaves the same ghost.
    fn remember(&mut self, point: DVec3) {
        if self.held != Some(point) {
            self.held = Some(point);
        }
    }

    /// Throws the whole entry away: no fields, no pending end, no axis, no ghost.
    ///
    /// The **only** caller is `hand`, for a change of the tool in hand - a point typed for a node is
    /// not a member's end, and putting the tool down cancels the member being drawn (`Esc`). A pointer
    /// that merely leaves the view does not come here: that is a pause, and the ghost stays where the
    /// pointer left it.
    fn abandon(&mut self) {
        self.restart();
        self.phase = Phase::First;
        self.origin = None;
        self.placed = None;
        self.direction = AxisDirection::default();
        self.held = None;
        self.beam_snap = None;
        self.beam_captured = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view band of `width` x `height` points, starting at the top-left corner.
    fn area(width: f32, height: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, height))
    }

    /// The point the tool publishes in these tests, in metres.
    fn target() -> DVec3 {
        DVec3::new(1.5, -2.0, 0.5)
    }

    /// One stroke applied against [`target`].
    fn stroke(state: &mut ToolCursor, stroke: Stroke) -> bool {
        apply(state, stroke, target(), LengthUnit::Meter)
    }

    /// Types `text` into the entry, one character at a time.
    fn type_text(state: &mut ToolCursor, text: &str) {
        for character in text.chars() {
            stroke(state, Stroke::Type(character));
        }
    }

    #[test]
    fn only_one_tool_is_ever_in_hand_and_it_names_the_crosshair() {
        assert_eq!(armed(NodeTool::default(), BeamTool::default()), None);
        assert_eq!(
            armed(
                NodeTool {
                    armed: true,
                    ..NodeTool::default()
                },
                BeamTool::default()
            ),
            Some(Tool::Node)
        );
        assert_eq!(
            armed(
                NodeTool::default(),
                BeamTool {
                    armed: true,
                    ..BeamTool::default()
                }
            ),
            Some(Tool::Beam)
        );
    }

    #[test]
    fn the_crosshair_stands_on_the_point_the_tool_would_create_at() {
        let point = DVec3::new(1.0, 2.0, 3.0);
        let node = NodeTool {
            armed: true,
            cursor: Some(point),
            ..NodeTool::default()
        };
        let beam = BeamTool {
            armed: true,
            cursor: Some(point),
            ..BeamTool::default()
        };
        assert_eq!(aim(Tool::Node, node, beam), Some(point));
        assert_eq!(aim(Tool::Beam, node, beam), Some(point));
        // A tool with nothing to aim at (the pointer left the view) publishes nothing.
        assert_eq!(aim(Tool::Node, NodeTool::default(), beam), None);
    }

    #[test]
    fn a_fresh_entry_hands_the_keystrokes_to_x() {
        let state = ToolCursor::default();
        assert_eq!(state.fields[0], Axis::Entering(None));
        assert_eq!(&state.fields[1..], [Axis::Live, Axis::Live]);
        assert_eq!(state.entering(), Some(0));
        // Nothing is locked, so the pointer still has the whole ground plane.
        assert_eq!(state.constraint(), AimConstraint::Ground);
    }

    #[test]
    fn typing_fills_the_field_taking_the_keystrokes() {
        let mut state = ToolCursor::default();
        type_text(&mut state, "12.5");
        assert_eq!(state.fields[0], Axis::Entering(Some("12.5".to_owned())));
        // A value being typed is not a locked one: only `,` pins the axis.
        assert_eq!(state.constraint(), AimConstraint::Ground);
        // The fields that were not reached keep reading the point the crosshair stands on.
        assert_eq!(state.fields[1].text(-2.0, LengthUnit::Meter), "-2");
    }

    #[test]
    fn a_slip_cannot_produce_a_value_that_never_reads_back() {
        let mut state = ToolCursor::default();
        type_text(&mut state, "1.2.3");
        assert_eq!(state.fields[0], Axis::Entering(Some("1.23".to_owned())));
        // A minus sign only opens the number ...
        type_text(&mut state, "-");
        assert_eq!(state.fields[0], Axis::Entering(Some("1.23".to_owned())));
        // ... and starts one in an empty field.
        let mut negative = ToolCursor::default();
        type_text(&mut negative, "-2");
        assert_eq!(negative.fields[0], Axis::Entering(Some("-2".to_owned())));
    }

    #[test]
    fn erasing_puts_the_field_back_to_the_pointer() {
        let mut state = ToolCursor::default();
        type_text(&mut state, "1");
        stroke(&mut state, Stroke::Erase);
        assert_eq!(state.fields[0], Axis::Entering(None));
        // An erased field leaves nothing locked, so the pointer keeps the ground plane.
        assert_eq!(state.constraint(), AimConstraint::Ground);
    }

    #[test]
    fn the_locked_fields_say_what_the_pointer_may_still_do() {
        let mut state = ToolCursor::default();
        assert_eq!(state.constraint(), AimConstraint::Ground);

        // Typing alone locks nothing: the crosshair still follows the pointer over the ground.
        type_text(&mut state, "1.5");
        assert_eq!(state.constraint(), AimConstraint::Ground);

        // The first `,` pins `x` - `y` and `z` keep following the pointer, on the plane `x = 1.5`.
        stroke(&mut state, Stroke::Next);
        assert_eq!(state.constraint(), AimConstraint::Plane(1.5));

        // The second pins `y` too: only `z` is left to move.
        type_text(&mut state, "-2");
        stroke(&mut state, Stroke::Next);
        assert_eq!(state.constraint(), AimConstraint::Line { x: 1.5, y: -2.0 });

        // The third leaves the pointer nothing at all - and, being the last field, it places.
        assert!(stroke(&mut state, Stroke::Next));
        assert_eq!(
            state.constraint(),
            AimConstraint::Point(DVec3::new(1.5, -2.0, 0.5))
        );

        // Placing the point hands the aim back to the ground plane with the fields.
        state.restart();
        assert_eq!(state.constraint(), AimConstraint::Ground);
    }

    #[test]
    fn a_comma_locks_the_field_and_hands_over_to_the_next() {
        let mut state = ToolCursor::default();
        type_text(&mut state, "1.5");
        stroke(&mut state, Stroke::Next);
        assert_eq!(state.fields[0], Axis::Locked(1.5));
        assert_eq!(state.entering(), Some(1));

        // The second field takes the keystrokes now.
        type_text(&mut state, "-2");
        assert_eq!(state.fields[1], Axis::Entering(Some("-2".to_owned())));
        stroke(&mut state, Stroke::Next);
        assert_eq!(state.fields[1], Axis::Locked(-2.0));
        assert_eq!(state.entering(), Some(2));

        // The lock on the last field completes the point, so it places it - the same gesture as
        // `Enter`: `1.5 , -2 , 0 ,` needs no separate validation key.
        assert!(stroke(&mut state, Stroke::Next));
        assert_eq!(state.fields[2], Axis::Locked(0.5));
        assert_eq!(
            point_of(&state, target(), LengthUnit::Meter),
            Some(DVec3::new(1.5, -2.0, 0.5))
        );
    }

    #[test]
    fn a_comma_on_the_last_field_places_the_point_like_enter() {
        // Every field typed, the trailing `,` included: the point is the one that was typed.
        let mut state = ToolCursor::default();
        type_text(&mut state, "1.5");
        stroke(&mut state, Stroke::Next);
        type_text(&mut state, "-2");
        stroke(&mut state, Stroke::Next);
        type_text(&mut state, "0");
        assert!(stroke(&mut state, Stroke::Next));
        assert_eq!(
            point_of(&state, target(), LengthUnit::Meter),
            Some(DVec3::new(1.5, -2.0, 0.0))
        );

        // A `Z` that was never typed in reads the crosshair's own height, and the last `,` places it.
        let mut state = ToolCursor::default();
        assert!(!stroke(&mut state, Stroke::Next));
        assert!(!stroke(&mut state, Stroke::Next));
        assert!(stroke(&mut state, Stroke::Next));
        assert_eq!(
            point_of(&state, target(), LengthUnit::Meter),
            Some(DVec3::new(1.5, -2.0, 0.5))
        );
    }

    #[test]
    fn a_comma_without_a_value_locks_the_point_the_crosshair_stands_on() {
        let mut state = ToolCursor::default();
        stroke(&mut state, Stroke::Next);
        assert_eq!(state.fields[0], Axis::Locked(1.5));
        assert_eq!(state.entering(), Some(1));
    }

    #[test]
    fn a_value_that_is_not_a_length_keeps_its_field_open() {
        let mut state = ToolCursor::default();
        type_text(&mut state, "-");
        // `,` cannot lock it, so the field keeps the keystrokes for the user to fix ...
        assert!(!stroke(&mut state, Stroke::Next));
        assert_eq!(state.fields[0], Axis::Entering(Some("-".to_owned())));
        // ... and the point cannot be read back while it holds that text.
        assert_eq!(point_of(&state, target(), LengthUnit::Meter), None);
    }

    #[test]
    fn a_point_mixes_locked_typed_and_live_coordinates() {
        let mut state = ToolCursor::default();
        type_text(&mut state, "10");
        stroke(&mut state, Stroke::Next);
        type_text(&mut state, "20");
        // `Z` was never touched: it places the coordinate the crosshair stands on.
        assert_eq!(
            point_of(&state, target(), LengthUnit::Meter),
            Some(DVec3::new(10.0, 20.0, 0.5))
        );
    }

    #[test]
    fn a_value_is_typed_in_the_project_unit() {
        let mut state = ToolCursor::default();
        // The same keystrokes, in a project measured in millimetres.
        let unit = LengthUnit::Millimeter;
        for character in "10".chars() {
            apply(&mut state, Stroke::Type(character), target(), unit);
        }
        apply(&mut state, Stroke::Next, target(), unit);
        assert_eq!(
            point_of(&state, target(), unit),
            Some(DVec3::new(0.01, -2.0, 0.5))
        );
    }

    #[test]
    fn enter_places_the_point_even_with_every_field_locked() {
        // A far end that landed on its first end leaves every field locked (nothing restarts), so
        // `Enter` - and `,` with it - has to place with no field left to type into.
        let mut state = ToolCursor {
            fields: [Axis::Locked(1.0), Axis::Locked(2.0), Axis::Locked(3.0)],
            ..ToolCursor::default()
        };
        assert_eq!(state.entering(), None);
        assert!(stroke(&mut state, Stroke::Place));
        // `,` is the validation gesture there as well, and a keystroke has nowhere to go.
        assert!(stroke(&mut state, Stroke::Next));
        assert!(!stroke(&mut state, Stroke::Type('4')));
    }

    #[test]
    fn the_node_point_queues_one_add_and_starts_another_node() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Node), false, None, false);
        type_text(&mut state, "1");
        assert_eq!(
            place(
                &mut state,
                Tool::Node,
                DVec3::new(1.0, 2.0, 0.0),
                LengthUnit::Meter
            )
            .as_deref(),
            Some("model node add 1 2 0")
        );
        // The crosshair is ready for the next node, with the whole ground plane again.
        assert_eq!(state.fields, fresh());
        assert_eq!(state.constraint(), AimConstraint::Ground);
    }

    #[test]
    fn the_beam_takes_its_first_end_then_queues_the_member() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, None, false);
        let from = DVec3::new(0.0, 0.0, 0.0);
        let to = DVec3::new(1.5, -2.0, 0.0);
        // The first end queues nothing: the crosshair asks for its pair.
        assert_eq!(place(&mut state, Tool::Beam, from, LengthUnit::Meter), None);
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(from));
        assert_eq!(state.placed, None);
        assert_eq!(state.fields, fresh());
        // ... and the far end queues the member, ready for the next one.
        assert_eq!(
            place(&mut state, Tool::Beam, to, LengthUnit::Meter).as_deref(),
            Some("model beam add 0 0 0 1.5 -2 0")
        );
        // The member's far end is the next member's first end: the chain continues on its own.
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(to));
        assert_eq!(state.fields, fresh());
        // What was just queued is kept, so the overlay can go on drawing it until the scene has it.
        assert_eq!(state.placed, Some(Placed { from, to }));
        // The next placement draws a member from that end, so a run of members chains.
        let third = DVec3::new(4.0, 5.0, 0.0);
        assert_eq!(
            place(&mut state, Tool::Beam, third, LengthUnit::Meter).as_deref(),
            Some("model beam add 1.5 -2 0 4 5 0")
        );
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(third));
        // Each placement replaces the one before it, and putting the tool down drops it.
        assert_eq!(
            state.placed,
            Some(Placed {
                from: to,
                to: third
            })
        );
        state.hand(None, false, None, false);
        assert_eq!(state.placed, None);
    }

    #[test]
    fn the_member_just_placed_stands_in_for_a_collapsed_chain_preview() {
        let at = egui::pos2(100.0, 100.0);
        // A chain preview with a length is the member being drawn, and it wins over the one the
        // scene already holds.
        let chain = [at, at + egui::vec2(40.0, 0.0)];
        let placed = [at - egui::vec2(60.0, 0.0), at];
        assert_eq!(preview_line(Some(chain), Some(placed)), Some(chain));
        // The frame that places the far end collapses the chain onto it: a line of no length draws
        // nothing, so the member just placed is drawn instead - the member the user drew does not
        // blink out while the model applies the queued line.
        assert_eq!(preview_line(Some([at, at]), Some(placed)), Some(placed));
        assert_eq!(
            preview_line(Some([at, at + egui::vec2(0.5, 0.0)]), Some(placed)),
            Some(placed)
        );
        // Nothing was placed yet: a collapsed chain has nothing to show.
        assert_eq!(preview_line(Some([at, at]), None), None);
        // No chain at all (an end behind the camera) leaves the placed member to speak for itself.
        assert_eq!(preview_line(None, Some(placed)), Some(placed));
        assert_eq!(preview_line(None, None), None);
    }

    #[test]
    fn a_click_on_the_end_just_placed_keeps_the_chain_open() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, None, false);
        let from = DVec3::new(0.0, 0.0, 0.0);
        let to = DVec3::new(2.0, 0.0, 0.0);
        assert_eq!(place(&mut state, Tool::Beam, from, LengthUnit::Meter), None);
        assert_eq!(
            place(&mut state, Tool::Beam, to, LengthUnit::Meter).as_deref(),
            Some("model beam add 0 0 0 2 0 0")
        );
        // Clicking the end just reached is no member of no length: nothing is queued, and the
        // end stays the next member's first end.
        assert_eq!(place(&mut state, Tool::Beam, to, LengthUnit::Meter), None);
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(to));
    }

    #[test]
    fn a_far_end_on_its_first_one_keeps_the_entry_open() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, None, false);
        let end = DVec3::new(1.0, 0.0, 0.0);
        assert_eq!(place(&mut state, Tool::Beam, end, LengthUnit::Meter), None);
        type_text(&mut state, "3");
        // The model refuses a member with no length: nothing is queued ...
        assert_eq!(place(&mut state, Tool::Beam, end, LengthUnit::Meter), None);
        // ... and the far end stays the one being entered, with what the user typed.
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.fields[0], Axis::Entering(Some("3".to_owned())));
    }

    /// A beam entry with the ortho lock on, its first end already taken at `from`.
    fn ortho_beam(from: DVec3) -> ToolCursor {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), true, None, false);
        state.origin = Some(from);
        state.phase = Phase::Second;
        state
    }

    #[test]
    fn the_ortho_lock_confines_the_far_end_to_the_axis_the_pointer_picked() {
        let from = DVec3::new(1.0, 2.0, 0.0);
        let mut state = ortho_beam(from);
        // The lock is the crosshair's half of the aiming: the axis through the first end the pointer
        // picked, and the sticky one until it picks a first axis.
        assert_eq!(
            state.constraint(),
            AimConstraint::Ortho {
                origin: from,
                axis: AxisDirection::PlusX
            }
        );

        // The pointer ran down the drawn `-Y` line, so the member is drawn that way and the field reads
        // the distance from the first end.
        state.track(Some(AxisDirection::MinusY));
        assert_eq!(
            state.constraint(),
            AimConstraint::Ortho {
                origin: from,
                axis: AxisDirection::MinusY
            }
        );
        let live = DVec3::new(1.0, 0.5, 0.0);
        assert_eq!(state.ortho_field(live), Some((AxisDirection::MinusY, 1.5)));

        // A pick of nothing (the pointer standing on the first end) keeps the axis it had.
        state.track(None);
        assert_eq!(state.direction, AxisDirection::MinusY);

        // The node tool never takes the lock, and neither does the first end of a member.
        let mut node = ToolCursor::default();
        node.hand(Some(Tool::Node), true, None, false);
        assert_eq!(node.constraint(), AimConstraint::Ground);
    }

    #[test]
    fn an_object_snap_suspends_the_ortho_entry_but_not_the_lock() {
        let from = DVec3::new(1.0, 2.0, 0.0);
        let live = DVec3::new(1.0, 4.0, 0.0);
        let mut state = ortho_beam(from);
        state.track(Some(AxisDirection::PlusY));
        // With nothing captured the entry is the one ortho distance.
        assert!(state.ortho_entry().is_some());
        assert_eq!(state.ortho_field(live), Some((AxisDirection::PlusY, 2.0)));

        // A captured node takes the point: the block turns into the three coordinates (live from
        // the capture) while the lock stays armed, so leaving the node resumes the axis at once.
        state.hand(Some(Tool::Beam), true, None, true);
        assert_eq!(state.ortho_entry(), None);
        assert_eq!(state.ortho_field(live), None);
        assert_eq!(state.ortho_point(live, LengthUnit::Meter), None);
        assert_eq!(state.fields, fresh(), "a capture restarts the entry");
        assert_eq!(
            state.constraint(),
            AimConstraint::Ortho {
                origin: from,
                axis: AxisDirection::PlusY
            },
            "the lock is still armed"
        );

        // The capture released: the one ortho field is back.
        state.hand(Some(Tool::Beam), true, None, false);
        assert_eq!(state.ortho_field(live), Some((AxisDirection::PlusY, 2.0)));
    }

    #[test]
    fn the_ortho_field_is_a_distance_from_the_first_end() {
        let from = DVec3::new(1.0, 2.0, 0.0);
        let mut state = ortho_beam(from);
        let live = DVec3::new(1.0, 4.0, 0.0);
        state.track(Some(AxisDirection::PlusY));
        assert_eq!(state.direction, AxisDirection::PlusY);
        // Nothing typed places the point the crosshair stands on, two metres along `+Y`.
        assert_eq!(state.fields[0].text(2.0, LengthUnit::Meter), "2");
        assert_eq!(state.ortho_point(live, LengthUnit::Meter), Some(live));

        // What the user types is that distance, so the second node lands exactly that far away.
        type_text(&mut state, "3");
        assert_eq!(
            state.ortho_point(live, LengthUnit::Meter),
            Some(DVec3::new(1.0, 5.0, 0.0))
        );
    }

    #[test]
    fn the_ortho_field_places_the_second_node_in_the_direction_it_names() {
        // `-X`: the second node is placed towards `-X`, whatever the sign of the typed value is.
        let from = DVec3::new(1.0, 2.0, 0.0);
        let mut state = ortho_beam(from);
        let live = DVec3::new(-0.5, 2.0, 0.0);
        state.track(Some(AxisDirection::MinusX));
        assert_eq!(state.ortho_field(live), Some((AxisDirection::MinusX, 1.5)));
        type_text(&mut state, "2");
        assert_eq!(
            state.ortho_point(live, LengthUnit::Meter),
            Some(DVec3::new(-1.0, 2.0, 0.0))
        );

        // A member starting in the air can be drawn straight up: `+Z` is the axis the pointer picked.
        let from = DVec3::new(0.0, 0.0, 2.0);
        let mut state = ortho_beam(from);
        let live = DVec3::new(0.0, 0.0, 5.0);
        state.track(Some(AxisDirection::PlusZ));
        assert_eq!(state.direction, AxisDirection::PlusZ);
        type_text(&mut state, "1");
        assert_eq!(
            state.ortho_point(live, LengthUnit::Meter),
            Some(DVec3::new(0.0, 0.0, 3.0))
        );
    }

    #[test]
    fn the_ortho_distance_is_typed_in_the_project_unit() {
        let from = DVec3::new(1.0, 2.0, 0.0);
        let live = DVec3::new(1.0, 4.0, 0.0);
        let mut state = ortho_beam(from);
        // The same keystrokes, in a project measured in millimetres.
        let unit = LengthUnit::Millimeter;
        for character in "3000".chars() {
            apply(&mut state, Stroke::Type(character), live, unit);
        }
        state.track(Some(AxisDirection::PlusY));
        assert_eq!(
            state.ortho_point(live, unit),
            Some(DVec3::new(1.0, 5.0, 0.0))
        );
    }

    #[test]
    fn a_change_of_tool_throws_the_entry_away() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Node), false, None, false);
        type_text(&mut state, "1");
        stroke(&mut state, Stroke::Next);
        state.hand(Some(Tool::Beam), false, None, false);
        assert_eq!(state.fields, fresh());
        assert_eq!(state.entering(), Some(0));
        assert_eq!(state.constraint(), AimConstraint::Ground);
        // ... while the same tool kept in hand leaves the entry alone.
        type_text(&mut state, "2");
        state.hand(Some(Tool::Beam), false, None, false);
        assert_eq!(state.fields[0], Axis::Entering(Some("2".to_owned())));
    }

    #[test]
    fn the_ortho_entry_queues_one_member_and_starts_the_next() {
        let from = DVec3::new(0.0, 0.0, 0.0);
        let mut state = ortho_beam(from);
        let live = DVec3::new(1.0, 0.4, 0.0);
        state.track(Some(AxisDirection::PlusX));
        type_text(&mut state, "2");
        let placed = state
            .ortho_point(live, LengthUnit::Meter)
            .expect("the field holds a length");
        assert_eq!(placed, DVec3::new(2.0, 0.0, 0.0));
        assert_eq!(
            place(&mut state, Tool::Beam, placed, LengthUnit::Meter).as_deref(),
            Some("model beam add 0 0 0 2 0 0")
        );
        // The next member starts at the end this one reached, still on the lock: its field reads
        // the distance from that end, in the direction the pointer picks from it.
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(placed));
        assert_eq!(
            state.constraint(),
            AimConstraint::Ortho {
                origin: placed,
                axis: AxisDirection::PlusX
            }
        );
        let further = DVec3::new(3.0, 0.0, 0.0);
        assert_eq!(
            state.ortho_field(further),
            Some((AxisDirection::PlusX, 1.0))
        );
    }

    #[test]
    fn a_zero_distance_keeps_the_ortho_entry_open() {
        let from = DVec3::new(1.0, 2.0, 0.0);
        let live = DVec3::new(1.0, 4.0, 0.0);
        let mut state = ortho_beam(from);
        state.track(Some(AxisDirection::PlusY));
        type_text(&mut state, "0");
        let placed = state
            .ortho_point(live, LengthUnit::Meter)
            .expect("the field holds a length");
        // A member with no length is refused by the model, so the far end stays open for another try.
        assert_eq!(placed, from);
        assert_eq!(
            place(&mut state, Tool::Beam, placed, LengthUnit::Meter),
            None
        );
        assert_eq!(state.phase, Phase::Second);
    }

    #[test]
    fn a_distance_that_is_not_a_length_places_nothing() {
        let from = DVec3::new(0.0, 0.0, 0.0);
        let live = DVec3::new(2.0, 0.0, 0.0);
        let mut state = ortho_beam(from);
        type_text(&mut state, "-");
        state.track(Some(AxisDirection::PlusX));
        assert_eq!(state.ortho_point(live, LengthUnit::Meter), None);
    }

    #[test]
    fn a_comma_does_nothing_in_the_ortho_entry() {
        let from = DVec3::new(0.0, 0.0, 0.0);
        let mut state = ortho_beam(from);
        state.track(Some(AxisDirection::PlusX));
        type_text(&mut state, "2");
        // The ortho entry is one field, and its axis belongs to the pointer: nothing to hand over.
        assert!(!stroke(&mut state, Stroke::Next));
        assert_eq!(state.fields[0], Axis::Entering(Some("2".to_owned())));
        assert_eq!(
            state.constraint(),
            AimConstraint::Ortho {
                origin: from,
                axis: AxisDirection::PlusX
            }
        );
    }

    #[test]
    fn a_change_of_the_ortho_lock_restarts_the_fields_and_keeps_the_first_end() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, None, false);
        let from = DVec3::new(3.0, 0.0, 0.0);
        place(&mut state, Tool::Beam, from, LengthUnit::Meter);
        type_text(&mut state, "7");
        // Switching the lock on changes what the field means, so what was typed is thrown away ...
        state.hand(Some(Tool::Beam), true, None, false);
        assert_eq!(state.fields, fresh());
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(from));
        // ... and switching it off gives the three coordinates back.
        state.hand(Some(Tool::Beam), false, None, false);
        assert_eq!(state.fields, fresh());
        assert_eq!(state.constraint(), AimConstraint::Ground);
    }

    /// A member the beam snapping captured: from the origin to `(4, 0, 0)`, its point one metre in.
    fn beam_snap() -> BeamSnap {
        BeamSnap {
            beam: crate::model::BeamId::new(3),
            start: DVec3::ZERO,
            end: DVec3::new(4.0, 0.0, 0.0),
            point: DVec3::new(1.0, 0.0, 0.0),
        }
    }

    #[test]
    fn the_beam_snap_entry_is_one_distance_from_the_start_of_the_member() {
        let snap = beam_snap();
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Node), false, Some(snap), false);
        // The field reads the distance of the point the crosshair stands on, live while it slides
        // along the member: one metre in, so that is the number the block shows.
        assert_eq!(state.beam_field(), Some((snap, 1.0)));
        assert_eq!(state.fields[0].text(1.0, LengthUnit::Meter), "1");
        // `,` has nothing to lock: the entry is one field, placed with `Enter` or a click.
        assert!(!apply(
            &mut state,
            Stroke::Next,
            DVec3::ZERO,
            LengthUnit::Meter
        ));
        type_text(&mut state, "2.5");
        assert_eq!(state.fields[0], Axis::Entering(Some("2.5".to_owned())));

        // A capture released restarts the fields - they mean the three coordinates again - and the
        // member is no longer what the entry reads.
        state.hand(Some(Tool::Node), false, None, false);
        assert_eq!(state.fields, fresh());
        assert_eq!(state.beam_field(), None);
        // ... and the capture coming back starts the one distance over.
        state.hand(Some(Tool::Node), false, Some(snap), false);
        assert_eq!(state.fields, fresh());
        assert_eq!(state.beam_field(), Some((snap, 1.0)));
    }

    #[test]
    fn a_validated_distance_cuts_the_member_and_the_entry_moves_on() {
        let snap = beam_snap();
        let point = snap.point_at(2.5).expect("inside the member");

        // The node tool creates the node on the member and cuts it, and starts the next node.
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Node), false, Some(snap), false);
        type_text(&mut state, "2.5");
        assert_eq!(
            beam_snap_place(&mut state, Tool::Node, snap, point, 2.5, LengthUnit::Meter).as_deref(),
            Some("model beam split 3 2.5")
        );
        assert_eq!(state.fields, fresh());

        // The first end of a member is the same cut: the member the user draws starts at the node
        // the command created there.
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, Some(snap), false);
        assert_eq!(
            beam_snap_place(&mut state, Tool::Beam, snap, point, 2.5, LengthUnit::Meter).as_deref(),
            Some("model beam split 3 2.5")
        );
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(point));

        // A far end is an ordinary end: the model creates the node and cuts the member it lands on.
        assert_eq!(
            beam_snap_place(
                &mut state,
                Tool::Beam,
                snap,
                DVec3::new(4.0, 0.0, 0.0),
                4.0,
                LengthUnit::Meter
            )
            .as_deref(),
            Some("model beam add 2.5 0 0 4 0 0")
        );
        assert_eq!(state.origin, Some(DVec3::new(4.0, 0.0, 0.0)));
    }

    #[test]
    fn a_distance_outside_the_member_places_nothing() {
        let snap = beam_snap();
        // Negative, and past the far end: no point to place, so the entry keeps its field and the
        // command prints the warning.
        assert_eq!(snap.point_at(-1.0), None);
        assert_eq!(snap.point_at(4.5), None);
        // The ends themselves are on the member: they are the nodes the command names instead of
        // creating one.
        assert_eq!(snap.point_at(0.0), Some(DVec3::ZERO));
        assert_eq!(snap.point_at(4.0), Some(DVec3::new(4.0, 0.0, 0.0)));
    }

    #[test]
    fn the_ghost_stands_on_the_last_point_until_the_entry_goes_away() {
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, None, false);
        // Nothing is held before the pointer has stood on the view: there is no ghost to freeze.
        assert_eq!(state.held, None);
        let last = DVec3::new(1.0, 2.0, 0.0);
        state.remember(last);
        assert_eq!(state.held, Some(last));
        // A placement keeps it, so the member being drawn keeps its ghost ...
        place(&mut state, Tool::Beam, last, LengthUnit::Meter);
        assert_eq!(state.held, Some(last));
        // ... and only the entry going away drops it.
        state.hand(None, false, None, false);
        assert_eq!(state.held, None);
    }

    #[test]
    fn a_pointer_that_leaves_the_view_pauses_the_member_it_does_not_cancel_it() {
        // Every frame of the crosshair starts with `hand` (the tool and the lock in force) and touches
        // the entry only while a point is under the pointer. A pointer over a panel, over another
        // window or outside the window therefore runs `hand` with the same tool and nothing else: the
        // member being drawn is *paused*, so its first end, its phase, the fields the user locked and
        // the ortho axis are all still in hand when the pointer comes back - and the next placement
        // finishes the member instead of starting a new one.
        let from = DVec3::new(1.0, 2.0, 0.0);
        let mut state = ToolCursor::default();
        state.hand(Some(Tool::Beam), false, None, false);
        assert_eq!(place(&mut state, Tool::Beam, from, LengthUnit::Meter), None);
        type_text(&mut state, "2");
        stroke(&mut state, Stroke::Next);
        assert_eq!(state.fields[0], Axis::Locked(2.0));

        // A few frames with the pointer away from the view.
        for _ in 0..3 {
            state.hand(Some(Tool::Beam), false, None, false);
        }
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(from));
        assert_eq!(state.fields[0], Axis::Locked(2.0));
        // Coming back, the member is drawn from that first end and the next placement queues it.
        assert_eq!(
            place(
                &mut state,
                Tool::Beam,
                DVec3::new(1.0, 5.0, 0.0),
                LengthUnit::Meter
            )
            .as_deref(),
            Some("model beam add 1 2 0 1 5 0")
        );
        // The far end is the next member's first end, exactly as if the pointer had never left.
        assert_eq!(state.phase, Phase::Second);
        assert_eq!(state.origin, Some(DVec3::new(1.0, 5.0, 0.0)));

        // The ortho axis is held the same way: the field the pointer returns to keeps its direction.
        let mut ortho = ortho_beam(from);
        ortho.track(Some(AxisDirection::MinusY));
        ortho.hand(Some(Tool::Beam), true, None, false);
        assert_eq!(ortho.direction, AxisDirection::MinusY);

        // Putting the tool down is what cancels it - `Esc`, the single-stage cancel.
        state.hand(None, false, None, false);
        assert_eq!(state.phase, Phase::First);
        assert_eq!(state.origin, None);
        assert_eq!(state.fields, fresh());
    }

    #[test]
    fn the_top_row_and_the_numpad_are_the_same_strokes() {
        for (top, numpad) in [
            (KeyCode::Digit0, KeyCode::Numpad0),
            (KeyCode::Digit1, KeyCode::Numpad1),
            (KeyCode::Digit2, KeyCode::Numpad2),
            (KeyCode::Digit3, KeyCode::Numpad3),
            (KeyCode::Digit4, KeyCode::Numpad4),
            (KeyCode::Digit5, KeyCode::Numpad5),
            (KeyCode::Digit6, KeyCode::Numpad6),
            (KeyCode::Digit7, KeyCode::Numpad7),
            (KeyCode::Digit8, KeyCode::Numpad8),
            (KeyCode::Digit9, KeyCode::Numpad9),
            (KeyCode::Period, KeyCode::NumpadDecimal),
            (KeyCode::Minus, KeyCode::NumpadSubtract),
            (KeyCode::Comma, KeyCode::NumpadComma),
            (KeyCode::Enter, KeyCode::NumpadEnter),
        ] {
            assert_eq!(stroke_of(top), stroke_of(numpad), "{top:?} != {numpad:?}");
            assert!(stroke_of(top).is_some(), "{top:?} is no stroke at all");
        }

        // The strokes themselves, on the keys a user reaches for.
        assert_eq!(stroke_of(KeyCode::Digit3), Some(Stroke::Type('3')));
        assert_eq!(stroke_of(KeyCode::NumpadDecimal), Some(Stroke::Type('.')));
        assert_eq!(stroke_of(KeyCode::Minus), Some(Stroke::Type('-')));
        assert_eq!(stroke_of(KeyCode::Backspace), Some(Stroke::Erase));
        assert_eq!(stroke_of(KeyCode::Comma), Some(Stroke::Next));
        assert_eq!(stroke_of(KeyCode::Enter), Some(Stroke::Place));
        // A key the entry has no use for types nothing.
        assert_eq!(stroke_of(KeyCode::KeyQ), None);
        // `Tab` is the comma's twin: it locks the field and hands over, at any time.
        assert_eq!(stroke_of(KeyCode::Tab), Some(Stroke::Next));
    }

    #[test]
    fn strokes_arrive_in_the_order_they_were_typed() {
        // One frame can carry a whole value, and it has to read the way it was typed: the strokes
        // are applied in the order the keys arrived, never in the order of a key table.
        let mut state = ToolCursor::default();
        for key in [
            KeyCode::Digit1,
            KeyCode::Numpad2,
            KeyCode::Period,
            KeyCode::Numpad5,
        ] {
            if let Some(typed) = stroke_of(key) {
                stroke(&mut state, typed);
            }
        }
        assert_eq!(state.fields[0], Axis::Entering(Some("12.5".to_owned())));
    }

    /// Every piece of text a pass wrote, with where it starts.
    ///
    /// `Shape::Vec` is walked too: an area may paint its children nested.
    fn written(shapes: &[egui::Shape]) -> Vec<(String, egui::Pos2)> {
        let mut found = Vec::new();
        for shape in shapes {
            match shape {
                egui::Shape::Text(text) => found.push((text.galley.text().to_owned(), text.pos)),
                egui::Shape::Vec(children) => found.extend(written(children)),
                _ => {}
            }
        }
        found
    }

    /// The fill of every rectangle a pass painted - the plates of the three fields.
    fn fills(shapes: &[egui::Shape]) -> Vec<egui::Color32> {
        let mut found = Vec::new();
        for shape in shapes {
            match shape {
                egui::Shape::Rect(rect) => found.push(rect.fill),
                egui::Shape::Vec(children) => found.extend(fills(children)),
                _ => {}
            }
        }
        found
    }

    /// One headless pass of the block with `fields`, returning what it painted.
    fn pass(ctx: &egui::Context, fields: &[Axis; 3]) -> Vec<egui::Shape> {
        pass_ortho(ctx, fields, None)
    }

    /// One headless pass of the block, with the single field of the ortho lock when `ortho` is set.
    fn pass_ortho(
        ctx: &egui::Context,
        fields: &[Axis; 3],
        ortho: Option<(AxisDirection, f64)>,
    ) -> Vec<egui::Shape> {
        let view = area(800.0, 600.0);
        let input = egui::RawInput {
            screen_rect: Some(view),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            draw_block(
                ui.ctx(),
                Block {
                    label: "Node",
                    centre: egui::pos2(200.0, 200.0),
                    point: target(),
                    area: view,
                    display: CursorDisplay::default(),
                    colors: GuiColors::default(),
                    unit: LengthUnit::Meter,
                    fields,
                    ortho,
                    beam: None,
                    beam_label: "From start",
                },
            );
        });
        // The glyphs the block asked for are rasterized by a renderer this test does not have.
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect()
    }

    /// One headless pass of the block while a member is captured, with `distance` in its field.
    fn pass_beam(ctx: &egui::Context, fields: &[Axis; 3], distance: f64) -> Vec<egui::Shape> {
        let view = area(800.0, 600.0);
        let input = egui::RawInput {
            screen_rect: Some(view),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            draw_block(
                ui.ctx(),
                Block {
                    label: "Node",
                    centre: egui::pos2(200.0, 200.0),
                    point: target(),
                    area: view,
                    display: CursorDisplay::default(),
                    colors: GuiColors::default(),
                    unit: LengthUnit::Meter,
                    fields,
                    ortho: None,
                    beam: Some(distance),
                    beam_label: "From start",
                },
            );
        });
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect()
    }

    #[test]
    fn the_beam_snap_block_asks_for_the_distance_from_the_start() {
        let ctx = egui::Context::default();
        let fields = [Axis::Entering(None), Axis::Live, Axis::Live];
        // An area is laid out and painted from its second pass on.
        pass_beam(&ctx, &fields, 2.5);
        let shapes = pass_beam(&ctx, &fields, 2.5);

        let all: Vec<String> = written(&shapes).into_iter().map(|(text, _)| text).collect();
        for expected in ["From start", "2.5"] {
            assert!(
                all.iter().any(|text| text == expected),
                "{expected} missing from {all:?}"
            );
        }
        // The three coordinate fields are gone: a captured member is one distance along it.
        for gone in ["X", "Y", "Z"] {
            assert!(
                !all.iter().any(|text| text == gone),
                "{gone} is still written in {all:?}"
            );
        }
        // It is plated the way the field taking the keystrokes always is.
        let display = CursorDisplay::default();
        assert!(
            fills(&shapes).contains(&plate(display.field_color(), display.plate_alpha())),
            "the beam-snap field is not plated"
        );
        // What is typed replaces the live distance, exactly like the three coordinates.
        let typed = [Axis::Entering(Some("3".to_owned())), Axis::Live, Axis::Live];
        pass_beam(&ctx, &typed, 2.5);
        let shapes = pass_beam(&ctx, &typed, 2.5);
        let all: Vec<String> = written(&shapes).into_iter().map(|(text, _)| text).collect();
        assert!(all.iter().any(|text| text == "3"), "{all:?}");
        assert!(!all.iter().any(|text| text == "2.5"), "{all:?}");
    }

    #[test]
    fn the_block_writes_the_tool_name_and_the_three_coordinates() {
        let ctx = egui::Context::default();
        let fields = [
            Axis::Locked(1.5),
            Axis::Entering(Some("7".to_owned())),
            Axis::Live,
        ];
        // An area is laid out and painted from its second pass on.
        pass(&ctx, &fields);
        let shapes = pass(&ctx, &fields);

        let all: Vec<String> = written(&shapes).into_iter().map(|(text, _)| text).collect();
        for expected in ["Node", "X", "Y", "Z", "1.5", "7", "0.5"] {
            assert!(
                all.iter().any(|text| text == expected),
                "{expected} missing from {all:?}"
            );
        }

        // Each field is plated with the surface its state calls for, at the one transparency.
        let display = CursorDisplay::default();
        let alpha = display.plate_alpha();
        let painted = fills(&shapes);
        for expected in [
            plate(display.locked_color(), alpha),
            plate(display.field_color(), alpha),
            plate(GuiColors::default().background_frame, alpha),
        ] {
            assert!(
                painted.contains(&expected),
                "no plate {expected:?} in {painted:?}"
            );
        }
    }

    #[test]
    fn the_ortho_block_writes_one_field_labelled_with_its_axis() {
        let ctx = egui::Context::default();
        let fields = [Axis::Entering(None), Axis::Live, Axis::Live];
        let ortho = Some((AxisDirection::MinusZ, 2.5));
        // An area is laid out and painted from its second pass on.
        pass_ortho(&ctx, &fields, ortho);
        let shapes = pass_ortho(&ctx, &fields, ortho);

        let all: Vec<String> = written(&shapes).into_iter().map(|(text, _)| text).collect();
        for expected in ["-Z", "2.5"] {
            assert!(
                all.iter().any(|text| text == expected),
                "{expected} missing from {all:?}"
            );
        }
        // The three coordinate fields are gone: the member has one, along the axis it is drawn on.
        for gone in ["X", "Y", "Z"] {
            assert!(
                !all.iter().any(|text| text == gone),
                "{gone} is still written in {all:?}"
            );
        }
        // It is plated the way the field taking the keystrokes always is.
        let display = CursorDisplay::default();
        assert!(
            fills(&shapes).contains(&plate(display.field_color(), display.plate_alpha())),
            "the ortho field is not plated"
        );
    }

    #[test]
    fn the_block_stays_beside_the_crosshair_and_inside_the_view() {
        let view = area(400.0, 300.0);
        let block = egui::vec2(100.0, 60.0);
        let gap = 20.0;

        // Room on both sides: the block sits right and below, clear of the crosshair.
        let placed = anchor(egui::pos2(100.0, 100.0), block, view, gap);
        assert_eq!(placed, egui::pos2(120.0, 120.0));
        assert!(!egui::Rect::from_min_size(placed, block).contains(egui::pos2(100.0, 100.0)));

        // Against the right and the bottom edge it flips to the other side ...
        let placed = anchor(egui::pos2(390.0, 290.0), block, view, gap);
        assert!(placed.x + block.x <= 390.0, "{placed:?}");
        assert!(placed.y + block.y <= 290.0, "{placed:?}");

        // ... and a view barely bigger than the block still holds it.
        let tiny = area(120.0, 80.0);
        let placed = anchor(egui::pos2(60.0, 40.0), block, tiny, gap);
        assert_eq!(placed, tiny.min);
    }

    #[test]
    fn the_block_is_sized_from_the_text_it_holds() {
        let small = CursorDisplay {
            text_size: 10.0,
            ..CursorDisplay::default()
        };
        let large = CursorDisplay {
            text_size: 30.0,
            ..CursorDisplay::default()
        };
        assert!(block_size(large, ROWS).y > block_size(small, ROWS).y);
        // Whatever the text size, the estimate is as wide as the block is laid out.
        assert_eq!(block_size(small, ROWS).x, BLOCK_WIDTH);
        // The ortho block holds one field, so it is estimated shorter than the three-field one.
        assert!(block_size(small, ORTHO_ROWS).y < block_size(small, ROWS).y);
    }

    #[test]
    fn a_plate_is_the_surface_it_stands_for_at_the_chosen_alpha() {
        let opaque = CursorDisplay {
            opacity: 1.0,
            ..CursorDisplay::default()
        };
        assert_eq!(opaque.plate_alpha(), 255);
        let surface = egui::Color32::from_rgb(0x30, 0x30, 0x30);
        assert_eq!(plate(surface, opaque.plate_alpha()), surface);

        // A translucent plate keeps the colour it was asked for and takes the alpha from the
        // setting - `Color32` stores it premultiplied, so the check goes through the unmultiplied
        // value.
        let half = CursorDisplay {
            opacity: 0.5,
            ..CursorDisplay::default()
        };
        let plate = plate(surface, half.plate_alpha());
        assert_eq!(half.plate_alpha(), 128);
        assert_eq!(plate.a(), 128);
        assert_eq!(plate.to_srgba_unmultiplied(), [0x30, 0x30, 0x30, 128]);
    }

    #[test]
    fn tab_is_the_comma_twin_at_any_time() {
        // `Tab` is the same stroke as `,` (and the numpad comma): lock the field it shows and hand
        // the keystrokes to the next one - so a keyboard can reach the gesture without a comma.
        assert_eq!(stroke_of(KeyCode::Tab), Some(Stroke::Next));
        assert_eq!(stroke_of(KeyCode::Tab), stroke_of(KeyCode::Comma));
        assert_eq!(stroke_of(KeyCode::Tab), stroke_of(KeyCode::NumpadComma));
        // It is not the "place" stroke: `Enter` still validates from anywhere.
        assert_eq!(stroke_of(KeyCode::Enter), Some(Stroke::Place));
    }
}
