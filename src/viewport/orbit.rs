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

/// Rotates with `Ctrl` + middle mouse drag, pans with middle mouse drag and zooms
/// with the mouse wheel.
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

    let dragging = buttons.pressed(MouseButton::Middle);
    if (!dragging || delta == Vec2::ZERO) && zoom == 0.0 {
        return;
    }

    let rotating = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);

    for mut orbit in &mut cameras {
        if dragging && delta != Vec2::ZERO {
            if rotating {
                // Ctrl + MMB: orbit around the focus point.
                orbit.yaw -= delta.x * ROTATE_SPEED;
                orbit.pitch =
                    (orbit.pitch + delta.y * ROTATE_SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
            } else {
                // MMB: pan the focus point within the camera plane.
                let view_dir = -orbit.offset().normalize_or_zero();
                let right = view_dir.cross(Vec3::Y).normalize_or_zero();
                let up = right.cross(view_dir);
                let pan = (up * delta.y - right * delta.x) * (orbit.radius * PAN_SPEED);
                orbit.focus += pan;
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
