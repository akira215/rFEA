//! Orbit camera: parametric orbit/pan/zoom state and its control systems.
//!
//! The camera `Transform` is *derived* from [`OrbitCamera`] instead of being
//! integrated in place, so orbiting cannot accumulate drift and the orbit center
//! stays stable while panning.

use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollPixelsPerLine,
};
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::input::EguiWantsInput;

use crate::app::input::UiPointerCapture;
use crate::app::settings::NavigationStyle;
use crate::command::ResetCamera;

/// Orbit rotation in radians per pixel of mouse motion.
const ROTATE_SPEED: f32 = 0.005;

/// Fraction of the orbit radius panned per pixel of mouse motion.
///
/// Scaling by the radius keeps the pan speed constant on screen at any zoom.
const PAN_SPEED: f32 = 0.0015;

/// Zoom strength per scroll line, applied exponentially.
const ZOOM_SPEED: f32 = 0.15;

/// Closest allowed distance between the camera and its focus point.
const MIN_RADIUS: f32 = 0.2;

/// Farthest allowed distance between the camera and its focus point.
const MAX_RADIUS: f32 = 500.0;

/// Pitch limit in radians (~89 degrees).
///
/// Keeps the view direction away from the world up axis, where
/// `Transform::look_at` would be degenerate.
const PITCH_LIMIT: f32 = 1.553_343;

/// Focus point the camera is spawned and reset with.
const DEFAULT_FOCUS: Vec3 = Vec3::new(0.0, 0.9, 0.0);

/// Orbit radius the camera is spawned and reset with.
const DEFAULT_RADIUS: f32 = 9.0;

/// Yaw the camera is spawned and reset with, in radians.
const DEFAULT_YAW: f32 = 0.7;

/// Pitch the camera is spawned and reset with, in radians.
const DEFAULT_PITCH: f32 = 0.35;

/// Parametric orbit camera state.
///
/// `yaw`/`pitch`/`radius` are spherical coordinates around `focus`; the
/// resulting transform is produced by [`OrbitCamera::write_transform`].
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct OrbitCamera {
    /// Point the camera looks at and orbits around.
    focus: Vec3,
    /// Distance between the camera and `focus`.
    radius: f32,
    /// Rotation around the world Y axis, in radians.
    yaw: f32,
    /// Elevation above the XZ plane, in radians, clamped to `±PITCH_LIMIT`.
    pitch: f32,
}

impl OrbitCamera {
    /// Creates a camera orbiting `focus` at `radius`, given `yaw` and `pitch`.
    ///
    /// `radius` and `pitch` are clamped to their valid ranges.
    pub(crate) fn new(focus: Vec3, radius: f32, yaw: f32, pitch: f32) -> Self {
        Self {
            focus,
            radius: radius.clamp(MIN_RADIUS, MAX_RADIUS),
            yaw,
            pitch: pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT),
        }
    }

    /// The pose a camera is spawned with, and the one `view reset` returns to.
    pub(crate) fn default_pose() -> Self {
        Self::new(DEFAULT_FOCUS, DEFAULT_RADIUS, DEFAULT_YAW, DEFAULT_PITCH)
    }

    /// Puts the camera back to [`Self::default_pose`].
    pub(crate) fn reset(&mut self) {
        *self = Self::default_pose();
    }

    /// Vector pointing from the focus point to the camera.
    fn offset(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(cos_pitch * sin_yaw, sin_pitch, cos_pitch * cos_yaw) * self.radius
    }

    /// Writes the camera position and orientation into `transform`.
    ///
    /// `pitch` is clamped away from ±90 degrees, so the up vector passed to
    /// `look_at` is never collinear with the view direction.
    fn write_transform(&self, transform: &mut Transform) {
        transform.translation = self.focus + self.offset();
        transform.look_at(self.focus, Vec3::Y);
    }
}

/// What a mouse drag does under a [`NavigationStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drag {
    /// The buttons and modifiers held do not move the camera.
    None,
    /// Rotate around the focus point.
    Orbit,
    /// Pan the focus point within the camera plane.
    Pan,
}

/// Buttons and modifier keys held at the same moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct PointerState {
    /// Left mouse button.
    primary: bool,
    /// Middle mouse button.
    middle: bool,
    /// Either `Shift` key.
    shift: bool,
    /// Either `Ctrl` key.
    ctrl: bool,
    /// Either `Alt` key.
    alt: bool,
}

/// The gesture `style` binds to the buttons held in `pointer`.
///
/// This function is the single description of the navigation styles: the
/// `View control` tab prints a table of exactly these chords, so the documentation
/// the user reads and the camera cannot disagree. Zoom is not here - the wheel
/// zooms in every style.
fn drag_gesture(style: NavigationStyle, pointer: PointerState) -> Drag {
    let PointerState {
        primary,
        middle,
        shift,
        ctrl,
        alt,
    } = pointer;

    match style {
        // Blender: middle drag orbits, `Shift` + middle drag pans.
        NavigationStyle::Blender => match (middle, shift) {
            (true, true) => Drag::Pan,
            (true, false) => Drag::Orbit,
            _ => Drag::None,
        },
        // AutoCAD: middle drag pans, `Shift` + middle drag orbits - the two
        // chords of the Blender style, swapped.
        NavigationStyle::AutoCad => match (middle, shift) {
            (true, true) => Drag::Orbit,
            (true, false) => Drag::Pan,
            _ => Drag::None,
        },
        // Maya: `Alt` + left drag orbits, `Alt` + middle drag pans.
        NavigationStyle::Maya => match (alt, primary, middle) {
            (true, true, _) => Drag::Orbit,
            (true, false, true) => Drag::Pan,
            _ => Drag::None,
        },
        // rFEA's own bindings: `Ctrl` + middle drag orbits, middle drag pans.
        NavigationStyle::Viewer => match (middle, ctrl) {
            (true, true) => Drag::Orbit,
            (true, false) => Drag::Pan,
            _ => Drag::None,
        },
    }
}

/// Orbits, pans and zooms the camera with the chords of the chosen
/// [`NavigationStyle`]; the wheel zooms in every style.
///
/// The camera ignores the pointer while it is captured by the egui layer (a panel
/// or a resize handle), so scrolling the console log never zooms the view.
///
/// Emits [`RequestRedraw`] only when the camera state actually changed, so the
/// event-driven scheduler can keep sleeping while the app is idle.
#[allow(clippy::too_many_arguments)]
pub(crate) fn orbit_controls(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels_per_line: Res<MouseScrollPixelsPerLine>,
    capture: Res<UiPointerCapture>,
    egui_wants: Res<EguiWantsInput>,
    navigation: Res<NavigationStyle>,
    mut cameras: Query<&mut OrbitCamera>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // `wants_pointer_input` is true while egui drags something itself, e.g. the
    // band that resizes the console, which sits half outside the panel.
    if capture.over_ui() || egui_wants.wants_pointer_input() {
        return;
    }

    let delta = motion.delta;
    // Trackpads report pixels, wheels report lines; normalize to lines.
    let zoom = scroll.to_lines(&pixels_per_line).delta.y;

    let pointer = PointerState {
        primary: buttons.pressed(MouseButton::Left),
        middle: buttons.pressed(MouseButton::Middle),
        shift: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        ctrl: keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
        alt: keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
    };
    let drag = drag_gesture(*navigation, pointer);
    if (drag == Drag::None || delta == Vec2::ZERO) && zoom == 0.0 {
        return;
    }

    for mut orbit in &mut cameras {
        if delta != Vec2::ZERO {
            match drag {
                // Orbit around the focus point.
                Drag::Orbit => {
                    orbit.yaw -= delta.x * ROTATE_SPEED;
                    orbit.pitch =
                        (orbit.pitch + delta.y * ROTATE_SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                }
                // Pan the focus point within the camera plane.
                Drag::Pan => {
                    let view_dir = -orbit.offset().normalize_or_zero();
                    let right = view_dir.cross(Vec3::Y).normalize_or_zero();
                    let up = right.cross(view_dir);
                    let pan = (up * delta.y - right * delta.x) * (orbit.radius * PAN_SPEED);
                    orbit.focus += pan;
                }
                Drag::None => {}
            }
        }

        if zoom != 0.0 {
            // Exponential zoom keeps one wheel notch feeling the same at any distance.
            orbit.radius =
                (orbit.radius * (-zoom * ZOOM_SPEED).exp()).clamp(MIN_RADIUS, MAX_RADIUS);
        }
    }

    redraw.write(RequestRedraw);
}

/// Puts every camera back to its spawn pose when the command bus asks for it.
pub(crate) fn reset_camera(
    mut resets: MessageReader<ResetCamera>,
    mut cameras: Query<&mut OrbitCamera>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let mut requested = false;
    for _ in resets.read() {
        requested = true;
    }
    if !requested {
        return;
    }

    for mut orbit in &mut cameras {
        orbit.reset();
    }
    redraw.write(RequestRedraw);
}

/// Copies the orbit parameters into the entity [`Transform`] whenever they change.
///
/// Newly spawned cameras are picked up on the first update, so the initial view
/// is correct without requiring any input.
pub(crate) fn sync_orbit_transform(
    mut cameras: Query<(&OrbitCamera, &mut Transform), Changed<OrbitCamera>>,
) {
    for (orbit, mut transform) in &mut cameras {
        orbit.write_transform(&mut transform);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floating point tolerance for camera math assertions.
    const EPSILON: f32 = 1e-5;

    #[test]
    fn zero_angles_place_the_camera_on_positive_z() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 5.0, 0.0, 0.0);
        assert!((orbit.offset() - Vec3::new(0.0, 0.0, 5.0)).length() < EPSILON);
    }

    #[test]
    fn quarter_turn_yaw_places_the_camera_on_positive_x() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 3.0, std::f32::consts::FRAC_PI_2, 0.0);
        assert!((orbit.offset() - Vec3::new(3.0, 0.0, 0.0)).length() < EPSILON);
    }

    #[test]
    fn constructor_clamps_radius_and_pitch() {
        let too_close = OrbitCamera::new(Vec3::ZERO, -10.0, 0.0, 0.0);
        assert_eq!(too_close.radius, MIN_RADIUS);

        let too_far = OrbitCamera::new(Vec3::ZERO, 10_000.0, 0.0, 0.0);
        assert_eq!(too_far.radius, MAX_RADIUS);

        let too_steep = OrbitCamera::new(Vec3::ZERO, 1.0, 0.0, 5.0);
        assert_eq!(too_steep.pitch, PITCH_LIMIT);
    }

    #[test]
    fn write_transform_keeps_distance_and_looks_at_focus() {
        let focus = Vec3::new(1.0, 2.0, 3.0);
        let orbit = OrbitCamera::new(focus, 6.0, 1.1, 0.7);

        let mut transform = Transform::default();
        orbit.write_transform(&mut transform);

        assert!(((transform.translation - focus).length() - 6.0).abs() < 1e-4);

        let to_focus = (focus - transform.translation).normalize();
        assert!(transform.forward().as_vec3().dot(to_focus) > 0.9999);
    }

    #[test]
    fn reset_restores_the_spawn_pose() {
        let mut orbit = OrbitCamera::default_pose();
        orbit.focus = Vec3::new(4.0, 0.0, -2.0);
        orbit.radius = 2.0;
        orbit.yaw = -1.0;
        orbit.pitch = 0.0;

        orbit.reset();

        assert_eq!(orbit.focus, DEFAULT_FOCUS);
        assert_eq!(orbit.radius, DEFAULT_RADIUS);
        assert_eq!(orbit.yaw, DEFAULT_YAW);
        assert_eq!(orbit.pitch, DEFAULT_PITCH);
    }

    /// A pointer state from the buttons and modifiers it is built with.
    fn pointer(primary: bool, middle: bool, shift: bool, ctrl: bool, alt: bool) -> PointerState {
        PointerState {
            primary,
            middle,
            shift,
            ctrl,
            alt,
        }
    }

    #[test]
    fn the_viewer_style_orbits_with_ctrl_middle_and_pans_with_middle() {
        let style = NavigationStyle::Viewer;
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, true, false)),
            Drag::Orbit
        );
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, false, false)),
            Drag::Pan
        );
        // A modifier on its own, a left drag, or the wheel-only case do nothing.
        assert_eq!(
            drag_gesture(style, pointer(false, false, false, true, false)),
            Drag::None
        );
        assert_eq!(
            drag_gesture(style, pointer(true, false, false, true, false)),
            Drag::None
        );
        assert_eq!(drag_gesture(style, PointerState::default()), Drag::None);
    }

    #[test]
    fn the_blender_style_orbits_with_middle_and_pans_with_shift_middle() {
        let style = NavigationStyle::Blender;
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, false, false)),
            Drag::Orbit
        );
        assert_eq!(
            drag_gesture(style, pointer(false, true, true, false, false)),
            Drag::Pan
        );
        // `Ctrl` is not part of the Blender bindings: Ctrl + middle still orbits.
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, true, false)),
            Drag::Orbit
        );
        assert_eq!(
            drag_gesture(style, pointer(true, false, true, false, false)),
            Drag::None
        );
    }

    #[test]
    fn the_maya_style_needs_alt_for_both_chords() {
        let style = NavigationStyle::Maya;
        assert_eq!(
            drag_gesture(style, pointer(true, false, false, false, true)),
            Drag::Orbit
        );
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, false, true)),
            Drag::Pan
        );
        // Without `Alt` the Maya style is inert, even on the Viewer chords.
        assert_eq!(
            drag_gesture(style, pointer(true, false, false, false, false)),
            Drag::None
        );
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, true, false)),
            Drag::None
        );
        assert_eq!(drag_gesture(style, PointerState::default()), Drag::None);
    }

    #[test]
    fn the_autocad_style_pans_with_middle_and_orbits_with_shift_middle() {
        let style = NavigationStyle::AutoCad;
        // The opposite of the Blender style: the middle drag pans, `Shift` orbits.
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, false, false)),
            Drag::Pan
        );
        assert_eq!(
            drag_gesture(style, pointer(false, true, true, false, false)),
            Drag::Orbit
        );
        // `Ctrl` and `Alt` are not part of the AutoCAD bindings.
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, true, false)),
            Drag::Pan
        );
        assert_eq!(
            drag_gesture(style, pointer(false, true, false, false, true)),
            Drag::Pan
        );
        // A left drag, a modifier on its own, or nothing do not move the camera.
        assert_eq!(
            drag_gesture(style, pointer(true, false, true, false, false)),
            Drag::None
        );
        assert_eq!(
            drag_gesture(style, pointer(false, false, false, false, true)),
            Drag::None
        );
        assert_eq!(drag_gesture(style, PointerState::default()), Drag::None);
    }

    #[test]
    fn every_style_binds_the_chords_its_table_row_promises() {
        // The four rows of the table the `View control` tab prints, as (orbit,
        // pan) chords. Changing one without the other breaks this test on purpose.
        let table = [
            (
                NavigationStyle::Blender,
                pointer(false, true, false, false, false),
                pointer(false, true, true, false, false),
            ),
            (
                NavigationStyle::AutoCad,
                pointer(false, true, true, false, false),
                pointer(false, true, false, false, false),
            ),
            (
                NavigationStyle::Maya,
                pointer(true, false, false, false, true),
                pointer(false, true, false, false, true),
            ),
            (
                NavigationStyle::Viewer,
                pointer(false, true, false, true, false),
                pointer(false, true, false, false, false),
            ),
        ];

        // One row per style, so a new style cannot be added without a row here.
        assert_eq!(table.len(), NavigationStyle::ALL.len());

        for (style, orbit, pan) in table {
            assert_eq!(
                drag_gesture(style, orbit),
                Drag::Orbit,
                "{style:?} no longer orbits with its documented chord"
            );
            assert_eq!(
                drag_gesture(style, pan),
                Drag::Pan,
                "{style:?} no longer pans with its documented chord"
            );
        }
    }

    #[test]
    fn zoom_never_leaves_the_allowed_range() {
        let mut radius = 9.0_f32;
        for _ in 0..1000 {
            radius = (radius * ZOOM_SPEED.exp()).clamp(MIN_RADIUS, MAX_RADIUS);
            assert!((MIN_RADIUS..=MAX_RADIUS).contains(&radius));
        }
        assert_eq!(radius, MAX_RADIUS);
    }
}
