//! Orbit camera: parametric orbit/pan/zoom state, the axis views the orientation
//! gizmo snaps to, and their control systems.
//!
//! The camera `Transform` is *derived* from [`OrbitCamera`] instead of being
//! integrated in place, so orbiting cannot accumulate drift and the orbit center
//! stays stable while panning.
//!
//! # World orientation
//!
//! rFEA's world is **Z-up**, the structural-engineering convention: `+X` and `+Y`
//! span the ground plane and `+Z` points up. `yaw` therefore rotates around `+Z`
//! and is measured from `+X`, and `pitch` is the elevation above the ground plane.
//! [`OrbitCamera::up`] keeps the camera well defined even when it looks straight
//! down (or up) the `Z` axis, which is what the `view axis z` views need.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use bevy::camera::{OrthographicProjection, PerspectiveProjection, Projection, ScalingMode};
use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollPixelsPerLine,
};
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::input::EguiWantsInput;

use crate::app::input::UiPointerCapture;
use crate::app::settings::NavigationStyle;
use crate::command::{AlignCamera, ResetCamera};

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

/// Pitch limit in radians (~89 degrees) for *mouse* orbit input.
///
/// The spherical coordinates stop describing the roll at the pole, so a drag
/// stops just short of it. The axis views may sit exactly on the pole, which
/// [`OrbitCamera::up`] handles.
const PITCH_LIMIT: f32 = 1.553_343;

/// How flat the view direction has to be before the roll comes from the yaw.
const POLE_EPSILON: f32 = 1e-3;

/// Vertical field of view of the perspective projection, in radians (45 degrees).
///
/// Mirrors `PerspectiveProjection::default().fov`; the parallel projection is
/// sized from it so switching projection keeps the apparent size of the model.
const PERSPECTIVE_FOV: f32 = FRAC_PI_4;

/// Focus point the camera is spawned and reset with.
const DEFAULT_FOCUS: Vec3 = Vec3::new(0.0, 0.0, 0.9);

/// Orbit radius the camera is spawned and reset with.
const DEFAULT_RADIUS: f32 = 9.0;

/// Yaw the camera is spawned and reset with, in radians.
const DEFAULT_YAW: f32 = 0.7;

/// Pitch the camera is spawned and reset with, in radians.
const DEFAULT_PITCH: f32 = 0.35;

/// How long a `view axis` flight takes, in seconds.
///
/// Short enough to feel immediate, long enough that the eye can follow the
/// rotation instead of being disoriented by a cut.
const FLIGHT_DURATION: f32 = 0.3;

/// One of the six axis views the orientation gizmo snaps the camera to.
///
/// The name is what the command line takes (`view axis -z`) and the label is what
/// the gizmo prints inside the ball (`Z`, `-Z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ViewAxis {
    /// From `+X`, looking towards `-X`.
    #[default]
    PosX,
    /// From `-X`, looking towards `+X`.
    NegX,
    /// From `+Y`, looking towards `-Y`.
    PosY,
    /// From `-Y`, looking towards `+Y`.
    NegY,
    /// From `+Z`, looking down: the top view.
    PosZ,
    /// From `-Z`, looking up: the bottom view.
    NegZ,
}

impl ViewAxis {
    /// Every axis view, positive before negative, in the order `help` lists them.
    pub(crate) const ALL: [Self; 6] = [
        Self::PosX,
        Self::NegX,
        Self::PosY,
        Self::NegY,
        Self::PosZ,
        Self::NegZ,
    ];

    /// The accepted values, as an `invalid value` error lists them.
    ///
    /// `CommandError::InvalidValue` holds a `&'static str`, so the list is a
    /// constant; a unit test rebuilds it from [`Self::ALL`] so it cannot drift.
    pub(crate) const EXPECTED_NAMES: &str = "x, -x, y, -y, z or -z";

    /// Name used on the command line, e.g. `-z`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::PosX => "x",
            Self::NegX => "-x",
            Self::PosY => "y",
            Self::NegY => "-y",
            Self::PosZ => "z",
            Self::NegZ => "-z",
        }
    }

    /// Letter drawn in the ball, e.g. `-Z`.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::PosX => "X",
            Self::NegX => "-X",
            Self::PosY => "Y",
            Self::NegY => "-Y",
            Self::PosZ => "Z",
            Self::NegZ => "-Z",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|axis| axis.name().eq_ignore_ascii_case(name))
    }

    /// World direction the camera is placed on.
    pub(crate) fn direction(self) -> Vec3 {
        match self {
            Self::PosX => Vec3::X,
            Self::NegX => Vec3::NEG_X,
            Self::PosY => Vec3::Y,
            Self::NegY => Vec3::NEG_Y,
            Self::PosZ => Vec3::Z,
            Self::NegZ => Vec3::NEG_Z,
        }
    }

    /// Whether this is the labelled, positively directed end of its axis.
    ///
    /// The orientation gizmo draws a coloured spoke to the positive balls only.
    pub(crate) fn is_positive(self) -> bool {
        matches!(self, Self::PosX | Self::PosY | Self::PosZ)
    }

    /// The other end of the same axis: `-X` for `X`, and so on.
    ///
    /// The gizmo draws one spoke per positive end and a hollow ball opposite it, so the pairs
    /// have to be told apart without a table of six names twice.
    pub(crate) fn opposite(self) -> Self {
        match self {
            Self::PosX => Self::NegX,
            Self::NegX => Self::PosX,
            Self::PosY => Self::NegY,
            Self::NegY => Self::PosY,
            Self::PosZ => Self::NegZ,
            Self::NegZ => Self::PosZ,
        }
    }

    /// The yaw and pitch that put the camera on this axis.
    ///
    /// The pole views use the yaw only as a roll: `view axis z` looks straight
    /// down with `+Y` up and `+X` to the right - the orientation Blender's top
    /// view uses - and `view axis -z` mirrors it.
    fn yaw_pitch(self) -> (f32, f32) {
        match self {
            Self::PosX => (0.0, 0.0),
            Self::NegX => (PI, 0.0),
            Self::PosY => (FRAC_PI_2, 0.0),
            Self::NegY => (-FRAC_PI_2, 0.0),
            Self::PosZ => (-FRAC_PI_2, FRAC_PI_2),
            Self::NegZ => (FRAC_PI_2, -FRAC_PI_2),
        }
    }
}

/// How the 3D view is projected onto the screen.
///
/// This is view state, not a persisted setting: like the camera pose it belongs
/// to the session, and `view reset` puts it back to [`Self::Perspective`].
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ViewProjection {
    /// Distant geometry looks smaller: the natural 3D view.
    #[default]
    Perspective,
    /// Orthographic projection with parallel rays, the classic CAD view.
    Parallel,
}

impl ViewProjection {
    /// Every mode, in the order the command line accepts them.
    pub(crate) const ALL: [Self; 2] = [Self::Perspective, Self::Parallel];

    /// The accepted values, as an `invalid value` error lists them.
    pub(crate) const EXPECTED_NAMES: &str = "perspective or parallel";

    /// Name used on the command line, e.g. `parallel`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Perspective => "perspective",
            Self::Parallel => "parallel",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.name().eq_ignore_ascii_case(name))
    }
}

/// Parametric orbit camera state.
///
/// `yaw`/`pitch`/`radius` are spherical coordinates around `focus`, in the Z-up
/// world; the resulting transform is produced by
/// [`OrbitCamera::write_transform`].
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct OrbitCamera {
    /// Point the camera looks at and orbits around.
    focus: Vec3,
    /// Distance between the camera and `focus`.
    radius: f32,
    /// Rotation around the world `+Z` axis, in radians, measured from `+X`.
    yaw: f32,
    /// Elevation above the ground plane, in radians, clamped to `±PITCH_LIMIT`.
    pitch: f32,
}

/// Where a point of the world lands on screen.
///
/// Screen positions are in egui points measured from the top-left corner of the
/// viewport the projection was built for - the space the pointer lives in, so a
/// picking test and a painted overlay agree to the point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScreenPoint {
    /// Position in points, from the top-left corner of the viewport.
    pub(crate) position: Vec2,
    /// Distance from the camera along the view direction; negative behind it.
    pub(crate) depth: f32,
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

    /// The same pose, looking straight down (or up) the axis of `axis`.
    ///
    /// `focus` and `radius` are kept, so the model stays framed; the pitch may sit
    /// exactly on the pole, which [`Self::new`] would clamp away and
    /// [`Self::up`] is written for.
    pub(crate) fn with_view_axis(self, axis: ViewAxis) -> Self {
        let (yaw, pitch) = axis.yaw_pitch();
        Self { yaw, pitch, ..self }
    }

    /// Vector pointing from the focus point to the camera.
    fn offset(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(cos_pitch * cos_yaw, cos_pitch * sin_yaw, sin_pitch) * self.radius
    }

    /// World up vector used to orient the camera.
    ///
    /// Normally the world `+Z`. When the view direction is parallel to it - a
    /// top or bottom view - `look_at` would be degenerate, so the roll is taken
    /// from the yaw instead: the limit `+Z` orientation approaches as the pitch
    /// reaches the pole, which keeps the two sides of the pole continuous.
    pub(crate) fn up(&self) -> Vec3 {
        let direction = self.offset().normalize_or_zero();
        if direction.x.hypot(direction.y) < POLE_EPSILON {
            -Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0)
        } else {
            Vec3::Z
        }
    }

    /// The camera basis `(right, up, forward)` in world space.
    ///
    /// Derived exactly like `Transform::look_at` derives it, so the orientation
    /// gizmo (which projects the world axes with this basis) can never disagree
    /// with what is rendered.
    pub(crate) fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = -self.offset().normalize_or_zero();
        let right = forward.cross(self.up()).normalize_or_zero();
        (right, right.cross(forward), forward)
    }

    /// Rotates the camera around the focus point by `delta` points of mouse drag.
    pub(crate) fn orbit_by(&mut self, delta: Vec2) {
        self.yaw -= delta.x * ROTATE_SPEED;
        self.pitch = (self.pitch + delta.y * ROTATE_SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Moves the focus point within the camera plane by `delta` points of drag.
    pub(crate) fn pan_by(&mut self, delta: Vec2) {
        let view_dir = -self.offset().normalize_or_zero();
        let right = view_dir.cross(self.up()).normalize_or_zero();
        let up = right.cross(view_dir);
        self.focus += (up * delta.y - right * delta.x) * (self.radius * PAN_SPEED);
    }

    /// Zooms by `lines` scroll lines, exponentially.
    pub(crate) fn zoom_by(&mut self, lines: f32) {
        self.radius = (self.radius * (-lines * ZOOM_SPEED).exp()).clamp(MIN_RADIUS, MAX_RADIUS);
    }

    /// Writes the camera position and orientation into `transform`.
    fn write_transform(&self, transform: &mut Transform) {
        transform.translation = self.focus + self.offset();
        transform.look_at(self.focus, self.up());
    }

    /// World position of the camera.
    pub(crate) fn position(&self) -> Vec3 {
        self.focus + self.offset()
    }

    /// The world-to-view matrix of this pose.
    ///
    /// Derived from the very same `look_at` call [`Self::write_transform`] makes,
    /// so a screen-space effect (the ground grid) can build its rays from the pose
    /// without waiting for the transform to be propagated - the layout it shades
    /// then matches the frame being rendered, not the previous one.
    pub(crate) fn view_from_world(&self) -> Mat4 {
        let mut transform = Transform::default();
        self.write_transform(&mut transform);
        transform.to_matrix().inverse()
    }

    /// The clip-from-world matrix of this pose for a viewport of `size` points.
    ///
    /// The size is floored at one point: `Projection::update` panics on a `0 x 0`
    /// viewport, which a minimized window really produces.
    fn clip_from_world(&self, size: Vec2, mode: ViewProjection) -> Mat4 {
        let mut projection = Projection::default();
        self.write_projection(mode, &mut projection);
        projection.update(size.x.max(1.0), size.y.max(1.0));
        projection.get_clip_from_view() * self.view_from_world()
    }

    /// Where `world` is drawn in a viewport of `size` points, or `None` when it is
    /// behind the camera.
    ///
    /// Built from the parametric pose rather than from the camera's propagated
    /// transform, exactly like [`Self::view_from_world`]: a screen-space overlay -
    /// the selection rings and the id tags of the nodes - then lands on the frame
    /// being rendered instead of trailing it by one.
    pub(crate) fn project(
        &self,
        world: Vec3,
        size: Vec2,
        mode: ViewProjection,
    ) -> Option<ScreenPoint> {
        let view = self.view_from_world() * world.extend(1.0);
        let depth = -view.z;
        if depth <= 0.0 {
            return None;
        }
        let clip = self.clip_from_world(size, mode) * world.extend(1.0);
        if clip.w.abs() <= f32::EPSILON {
            return None;
        }
        let ndc = Vec2::new(clip.x / clip.w, clip.y / clip.w);
        Some(ScreenPoint {
            // Clip space has `+Y` up, a screen has it down.
            position: Vec2::new((ndc.x * 0.5 + 0.5) * size.x, (0.5 - ndc.y * 0.5) * size.y),
            depth,
        })
    }

    /// The radius a sphere of `world_radius` around `world` covers on screen, in
    /// points.
    ///
    /// Measured by projecting the two ends of a radius along the camera's right
    /// axis, which is exact in both projections and at any field of view - a marker
    /// therefore hits what it looks like it covers, whatever the zoom.
    pub(crate) fn project_radius(
        &self,
        world: Vec3,
        world_radius: f32,
        size: Vec2,
        mode: ViewProjection,
    ) -> Option<f32> {
        let (right, _, _) = self.basis();
        let centre = self.project(world, size, mode)?;
        let edge = self.project(world + right * world_radius, size, mode)?;
        Some(centre.position.distance(edge.position))
    }

    /// Writes the chosen `mode` into the camera projection, keeping the framing.
    ///
    /// The parallel projection is sized to the world height the perspective one
    /// covers at the focus distance, so switching modes does not zoom the view.
    fn write_projection(&self, mode: ViewProjection, projection: &mut Projection) {
        *projection = match mode {
            ViewProjection::Perspective => Projection::Perspective(PerspectiveProjection {
                fov: PERSPECTIVE_FOV,
                ..PerspectiveProjection::default()
            }),
            ViewProjection::Parallel => Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::FixedVertical {
                    viewport_height: 2.0 * self.radius * (PERSPECTIVE_FOV * 0.5).tan(),
                },
                ..OrthographicProjection::default_3d()
            }),
        };
    }
}

/// A running `view axis` flight: the camera glides from one pose to another.
///
/// The orientation gizmo does not jump the camera onto an axis; it starts one of
/// these, and [`advance_view_transition`] applies it for [`FLIGHT_DURATION`]
/// seconds. Any manual gesture cancels it, so the mouse always wins.
#[derive(Resource, Debug, Default)]
pub(crate) struct ViewTransition {
    /// The flight in progress, if any.
    flight: Option<Flight>,
}

/// One interpolation from a pose to another.
#[derive(Debug, Clone, Copy)]
struct Flight {
    /// Pose the flight started from.
    from: OrbitCamera,
    /// Pose it ends on.
    to: OrbitCamera,
    /// Seconds elapsed since it started.
    elapsed: f32,
}

impl ViewTransition {
    /// Starts gliding from `from` to `to`, replacing any flight in progress.
    pub(crate) fn start(&mut self, from: OrbitCamera, to: OrbitCamera) {
        self.flight = Some(Flight {
            from,
            to,
            elapsed: 0.0,
        });
    }

    /// Drops the flight in progress, if any.
    pub(crate) fn cancel(&mut self) {
        self.flight = None;
    }

    /// Advances the flight by `delta` seconds.
    ///
    /// Returns the pose to apply and whether the flight just finished; `None`
    /// while nothing is flying, so the system can return without touching the
    /// camera or asking for a redraw.
    fn advance(&mut self, delta: f32) -> Option<(OrbitCamera, bool)> {
        let flight = self.flight.as_mut()?;
        flight.elapsed += delta;
        let t = (flight.elapsed / FLIGHT_DURATION).clamp(0.0, 1.0);
        let pose = interpolate(flight.from, flight.to, smoothstep(t));
        let finished = t >= 1.0;
        if finished {
            self.flight = None;
        }
        Some((pose, finished))
    }
}

/// Ease-in-ease-out weighting of a flight, so it starts and ends softly.
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Signed distance from `from` to `to` along the shorter arc, in radians.
fn shortest_arc(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// The pose `t` of the way from `from` to `to`, the yaw taking the short way.
fn interpolate(from: OrbitCamera, to: OrbitCamera, t: f32) -> OrbitCamera {
    OrbitCamera {
        focus: from.focus.lerp(to.focus, t),
        radius: from.radius + (to.radius - from.radius) * t,
        yaw: from.yaw + shortest_arc(from.yaw, to.yaw) * t,
        pitch: from.pitch + (to.pitch - from.pitch) * t,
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

/// What a mouse drag does in a view, whatever the view is.
///
/// The 3D camera rotates its pose with [`Self::Rotate`] and the custom-section editor turns
/// its Y–Z canvas in its own plane, but the **chords** are one table ([`drag_gesture`]): both
/// views ask this function, so the user's `NavigationStyle` means the same thing in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewDrag {
    /// The orbit chord: turn the view.
    Rotate,
    /// The pan chord: move what the view looks at.
    Pan,
}

/// The gesture `style` binds to the buttons and keys held, for any view.
pub(crate) fn view_drag(
    style: NavigationStyle,
    buttons: &ButtonInput<MouseButton>,
    keys: &ButtonInput<KeyCode>,
) -> Option<ViewDrag> {
    let pointer = PointerState {
        primary: buttons.pressed(MouseButton::Left),
        middle: buttons.pressed(MouseButton::Middle),
        shift: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        ctrl: keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
        alt: keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
    };
    match drag_gesture(style, pointer) {
        Drag::Orbit => Some(ViewDrag::Rotate),
        Drag::Pan => Some(ViewDrag::Pan),
        Drag::None => None,
    }
}

/// Orbits, pans and zooms the camera with the chords of the chosen
/// [`NavigationStyle`]; the wheel zooms in every style.
///
/// The camera ignores the pointer while it is captured by the egui layer (a panel,
/// the orientation gizmo or a resize handle), so scrolling the console log never
/// zooms the view.
///
/// A gesture also cancels a running `view axis` flight: the user took over.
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
    mut transition: ResMut<ViewTransition>,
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

    transition.cancel();
    for mut orbit in &mut cameras {
        if delta != Vec2::ZERO {
            match drag {
                Drag::Orbit => orbit.orbit_by(delta),
                Drag::Pan => orbit.pan_by(delta),
                Drag::None => {}
            }
        }
        if zoom != 0.0 {
            orbit.zoom_by(zoom);
        }
    }

    redraw.write(RequestRedraw);
}

/// Puts every camera back to its spawn pose when the command bus asks for it.
pub(crate) fn reset_camera(
    mut resets: MessageReader<ResetCamera>,
    mut transition: ResMut<ViewTransition>,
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

    transition.cancel();
    for mut orbit in &mut cameras {
        orbit.reset();
    }
    redraw.write(RequestRedraw);
}

/// Starts a smooth flight onto the axis the command bus asked for.
pub(crate) fn align_camera(
    mut aligns: MessageReader<AlignCamera>,
    mut transition: ResMut<ViewTransition>,
    cameras: Query<&OrbitCamera>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let mut target = None;
    for AlignCamera(axis) in aligns.read() {
        target = Some(*axis);
    }
    let Some(axis) = target else {
        return;
    };

    for orbit in &cameras {
        transition.start(*orbit, orbit.with_view_axis(axis));
    }
    redraw.write(RequestRedraw);
}

/// Applies the running `view axis` flight until it lands.
///
/// Returns immediately while nothing is flying, so an idle app neither touches
/// the camera nor asks for a redraw.
pub(crate) fn advance_view_transition(
    time: Res<Time>,
    mut transition: ResMut<ViewTransition>,
    mut cameras: Query<&mut OrbitCamera>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some((pose, finished)) = transition.advance(time.delta_secs()) else {
        return;
    };

    for mut orbit in &mut cameras {
        *orbit = pose;
    }
    if !finished {
        redraw.write(RequestRedraw);
    }
}

/// Copies the orbit parameters and the projection into the camera whenever they
/// change.
///
/// Newly spawned cameras are picked up on the first update, so the initial view
/// is correct without requiring any input.
pub(crate) fn sync_camera(
    mode: Res<ViewProjection>,
    mut cameras: Query<(Ref<OrbitCamera>, &mut Transform, &mut Projection)>,
) {
    let mode_changed = mode.is_changed();
    for (orbit, mut transform, mut projection) in &mut cameras {
        let pose_changed = orbit.is_changed();
        if pose_changed {
            orbit.write_transform(&mut transform);
        }
        if pose_changed || mode_changed {
            orbit.write_projection(*mode, &mut projection);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floating point tolerance for camera math assertions.
    const EPSILON: f32 = 1e-5;

    #[test]
    fn zero_angles_place_the_camera_on_positive_x() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 5.0, 0.0, 0.0);
        assert!((orbit.offset() - Vec3::new(5.0, 0.0, 0.0)).length() < EPSILON);
    }

    #[test]
    fn quarter_turn_yaw_places_the_camera_on_positive_y() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 3.0, FRAC_PI_2, 0.0);
        assert!((orbit.offset() - Vec3::new(0.0, 3.0, 0.0)).length() < EPSILON);
    }

    #[test]
    fn pitch_raises_the_camera_above_the_ground() {
        // The world is Z-up: a positive pitch is a camera above the XY plane.
        let orbit = OrbitCamera::new(Vec3::ZERO, 4.0, 0.0, 0.5);
        assert!(orbit.offset().z > 0.0);
        // `up` is the world up axis away from the poles.
        assert!((orbit.up() - Vec3::Z).length() < EPSILON);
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
    fn the_pole_views_look_straight_down_and_up() {
        // `+Z` is the top view: `+Y` up and `+X` to the right, like Blender's.
        let top = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        assert!((top.offset().normalize() - Vec3::Z).length() < EPSILON);
        let (right, up, forward) = top.basis();
        assert!((right - Vec3::X).length() < EPSILON);
        assert!((up - Vec3::Y).length() < EPSILON);
        assert!((forward - Vec3::NEG_Z).length() < EPSILON);

        // `-Z` mirrors it: `+X` still to the right, `+Y` now pointing down.
        let bottom = OrbitCamera::default_pose().with_view_axis(ViewAxis::NegZ);
        assert!((bottom.offset().normalize() - Vec3::NEG_Z).length() < EPSILON);
        let (right, up, forward) = bottom.basis();
        assert!((right - Vec3::X).length() < EPSILON);
        assert!((up - Vec3::NEG_Y).length() < EPSILON);
        assert!((forward - Vec3::Z).length() < EPSILON);
    }

    #[test]
    fn basis_matches_the_written_transform() {
        // The gizmo projects the world axes with `basis`; the renderer uses the
        // transform. They must describe the same camera, poles included.
        for axis in [
            None,
            Some(ViewAxis::NegY),
            Some(ViewAxis::PosZ),
            Some(ViewAxis::NegZ),
        ] {
            let mut orbit = OrbitCamera::new(Vec3::new(1.0, -2.0, 0.5), 7.0, 0.9, 0.4);
            if let Some(axis) = axis {
                orbit = orbit.with_view_axis(axis);
            }
            let (right, up, forward) = orbit.basis();
            let mut transform = Transform::default();
            orbit.write_transform(&mut transform);

            assert!(
                (transform.right().as_vec3() - right).length() < 1e-4,
                "{axis:?}"
            );
            assert!((transform.up().as_vec3() - up).length() < 1e-4, "{axis:?}");
            assert!(
                (transform.forward().as_vec3() - forward).length() < 1e-4,
                "{axis:?}"
            );
        }
    }

    #[test]
    fn view_from_world_matches_the_written_transform() {
        // The grid builds its rays from `view_from_world`; the renderer uses the
        // transform. They must describe the same camera, poles included.
        for axis in [
            None,
            Some(ViewAxis::NegY),
            Some(ViewAxis::PosZ),
            Some(ViewAxis::NegZ),
        ] {
            let mut orbit = OrbitCamera::new(Vec3::new(1.0, -2.0, 0.5), 7.0, 0.9, 0.4);
            if let Some(axis) = axis {
                orbit = orbit.with_view_axis(axis);
            }

            let mut transform = Transform::default();
            orbit.write_transform(&mut transform);
            let product = orbit.view_from_world() * transform.to_matrix();

            for (value, identity) in product
                .to_cols_array()
                .iter()
                .zip(Mat4::IDENTITY.to_cols_array())
            {
                assert!(
                    (value - identity).abs() < 1e-5,
                    "{axis:?}: view_from_world is not the inverse of the transform"
                );
            }
            assert!(
                (orbit.position() - transform.translation).length() < 1e-4,
                "{axis:?}"
            );
        }
    }

    #[test]
    fn a_point_at_the_focus_projects_to_the_centre_of_the_view() {
        let orbit = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let point = orbit
            .project(orbit.focus, size, ViewProjection::Perspective)
            .expect("the focus is in front of the camera");

        assert!(
            point.position.distance(Vec2::new(400.0, 300.0)) < 1e-3,
            "the focus landed at {:?}",
            point.position
        );
        // The focus is exactly one orbit radius away from the camera.
        assert!((point.depth - orbit.radius).abs() < 1e-3);
    }

    #[test]
    fn the_camera_basis_says_where_an_offset_point_projects() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 10.0, 0.0, 0.0);
        let size = Vec2::new(100.0, 100.0);
        let (right, up, _) = orbit.basis();
        let project = |world| {
            orbit
                .project(world, size, ViewProjection::Perspective)
                .expect("in front of the camera")
                .position
        };

        let centre = project(Vec3::ZERO);
        // The camera's right is the screen's right, and its up is the screen's up -
        // where the screen's `y` grows downwards.
        assert!(project(right).x > centre.x + 1.0);
        assert!(project(up).y < centre.y - 1.0);
        assert!(project(-right).x < centre.x - 1.0);
    }

    #[test]
    fn a_point_behind_the_camera_has_no_screen_position() {
        let orbit = OrbitCamera::default_pose();
        let (_, _, forward) = orbit.basis();
        let size = Vec2::new(100.0, 100.0);

        // `forward` points from the camera towards the focus, so stepping back
        // along it leaves the view.
        assert_eq!(
            orbit.project(
                orbit.position() - forward,
                size,
                ViewProjection::Perspective
            ),
            None
        );
        // The camera itself is not in front of itself.
        assert_eq!(
            orbit.project(orbit.position(), size, ViewProjection::Perspective),
            None
        );
        // Nor is it behind an orthographic view, where the matrix has no `w` to say so.
        assert_eq!(
            orbit.project(orbit.position() - forward, size, ViewProjection::Parallel),
            None
        );
    }

    #[test]
    fn a_marker_covers_less_screen_when_the_camera_moves_away() {
        let size = Vec2::new(400.0, 400.0);
        let radius = 0.05;
        let near = OrbitCamera::new(Vec3::ZERO, 5.0, 0.0, 0.0)
            .project_radius(Vec3::ZERO, radius, size, ViewProjection::Perspective)
            .expect("in front of the camera");
        let far = OrbitCamera::new(Vec3::ZERO, 20.0, 0.0, 0.0)
            .project_radius(Vec3::ZERO, radius, size, ViewProjection::Perspective)
            .expect("in front of the camera");

        // Four times the distance, four times less screen (a perspective view).
        assert!(near > far * 3.0, "{near} vs {far}");
        assert!(far > 0.0);
    }

    #[test]
    fn the_parallel_view_keeps_a_marker_the_same_size_at_any_distance() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 10.0, 0.0, 0.0);
        let size = Vec2::new(400.0, 400.0);
        let at_focus = orbit
            .project_radius(Vec3::ZERO, 0.5, size, ViewProjection::Parallel)
            .expect("in front of the camera");
        let nearer = orbit
            .project_radius(
                Vec3::new(0.0, 0.0, -4.0),
                0.5,
                size,
                ViewProjection::Parallel,
            )
            .expect("in front of the camera");

        // An orthographic view is scaled by its fixed vertical extent alone.
        assert!((at_focus - nearer).abs() < 1e-3, "{at_focus} vs {nearer}");
    }

    #[test]
    fn a_minimised_viewport_does_not_panic() {
        let orbit = OrbitCamera::default_pose();
        // `Projection::update` panics on a `0 x 0` viewport; the helper floors it.
        assert!(
            orbit
                .project(orbit.focus, Vec2::ZERO, ViewProjection::Perspective)
                .is_some(),
            "a zero-sized view still has to project instead of panicking"
        );
    }

    #[test]
    fn panning_a_top_view_moves_the_focus_along_the_ground() {
        let mut orbit = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        let before = orbit.focus;
        orbit.pan_by(Vec2::new(10.0, 4.0));

        let moved = orbit.focus - before;
        assert!(moved.length() > 0.0, "a drag at the pole must still pan");
        assert!(moved.z.abs() < EPSILON, "a top view pans in the XY plane");
    }

    #[test]
    fn axis_views_place_the_camera_on_their_axis() {
        for axis in ViewAxis::ALL {
            let orbit = OrbitCamera::default_pose().with_view_axis(axis);
            let direction = orbit.offset().normalize();
            assert!(direction.dot(axis.direction()) > 0.9999, "{axis:?}");

            // ... and looks at the model from that side.
            let mut transform = Transform::default();
            orbit.write_transform(&mut transform);
            assert!(
                transform.forward().as_vec3().dot(-axis.direction()) > 0.9999,
                "{axis:?}"
            );
            // The framing never changes: only the direction does.
            assert_eq!(orbit.radius, DEFAULT_RADIUS);
            assert_eq!(orbit.focus, DEFAULT_FOCUS);
        }
    }

    #[test]
    fn view_axis_names_round_trip_and_reject_junk() {
        for axis in ViewAxis::ALL {
            assert_eq!(ViewAxis::from_name(axis.name()), Some(axis));
        }
        assert_eq!(ViewAxis::from_name("-Z"), Some(ViewAxis::NegZ));
        assert_eq!(ViewAxis::from_name("Z"), Some(ViewAxis::PosZ));
        assert_eq!(ViewAxis::from_name("w"), None);
        assert_eq!(ViewAxis::from_name("--x"), None);
        assert_eq!(ViewAxis::from_name(""), None);

        // The labelled balls print the axis, with a minus for the far side.
        assert_eq!(ViewAxis::PosX.label(), "X");
        assert_eq!(ViewAxis::NegX.label(), "-X");
        assert_eq!(ViewAxis::NegZ.label(), "-Z");
    }

    #[test]
    fn view_axis_names_are_unique() {
        for axis in ViewAxis::ALL {
            let duplicates = ViewAxis::ALL
                .iter()
                .filter(|other| other.name() == axis.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", axis);
        }
    }

    #[test]
    fn the_expected_axis_names_list_the_axes_in_order() {
        let names = ViewAxis::ALL.map(ViewAxis::name);
        let (last, first) = names.split_last().expect("there is at least one axis");
        assert_eq!(
            ViewAxis::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );
    }

    #[test]
    fn only_the_positive_axes_are_labelled_ends() {
        for axis in ViewAxis::ALL {
            assert_eq!(
                axis.is_positive(),
                matches!(axis.name().chars().next(), Some('x' | 'y' | 'z')),
                "{axis:?}"
            );
        }
        assert_eq!(
            ViewAxis::ALL
                .iter()
                .filter(|axis| axis.is_positive())
                .count(),
            3
        );
    }

    #[test]
    fn view_projection_names_round_trip() {
        for mode in ViewProjection::ALL {
            assert_eq!(ViewProjection::from_name(mode.name()), Some(mode));
        }
        assert_eq!(
            ViewProjection::from_name("PARALLEL"),
            Some(ViewProjection::Parallel)
        );
        assert_eq!(ViewProjection::from_name("ortho"), None);
        assert_eq!(ViewProjection::default(), ViewProjection::Perspective);
        assert_eq!(ViewProjection::EXPECTED_NAMES, "perspective or parallel");
    }

    #[test]
    fn switching_to_parallel_keeps_the_apparent_size() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 10.0, 0.0, 0.0);
        let mut projection = Projection::Perspective(PerspectiveProjection::default());

        orbit.write_projection(ViewProjection::Parallel, &mut projection);
        let Projection::Orthographic(orthographic) = projection else {
            panic!("parallel mode must use an orthographic projection");
        };
        let expected = 2.0 * 10.0 * (PERSPECTIVE_FOV * 0.5).tan();
        match orthographic.scaling_mode {
            ScalingMode::FixedVertical { viewport_height } => {
                assert!(
                    (viewport_height - expected).abs() < 1e-4,
                    "the parallel view covers {viewport_height}, the perspective one {expected}"
                );
            }
            _ => panic!("a fixed vertical extent keeps the zoom while the window resizes"),
        }
    }

    #[test]
    fn switching_back_to_perspective_restores_the_field_of_view() {
        let orbit = OrbitCamera::new(Vec3::ZERO, 4.0, 0.2, 0.3);
        let mut projection = Projection::default();

        orbit.write_projection(ViewProjection::Parallel, &mut projection);
        orbit.write_projection(ViewProjection::Perspective, &mut projection);

        let Projection::Perspective(perspective) = projection else {
            panic!("perspective mode must use a perspective projection");
        };
        assert!((perspective.fov - PERSPECTIVE_FOV).abs() < EPSILON);
    }

    #[test]
    fn a_flight_interpolates_between_its_two_poses() {
        let from = OrbitCamera::new(Vec3::ZERO, 10.0, 0.0, 0.0);
        let to = from.with_view_axis(ViewAxis::NegY);
        let mut transition = ViewTransition::default();
        assert!(transition.advance(0.0).is_none(), "nothing is flying yet");

        transition.start(from, to);

        // At the start the camera still looks down the axis it came from.
        let (start, finished) = transition
            .advance(0.0)
            .expect("a started flight has a pose");
        assert!(!finished);
        assert!((start.offset().normalize() - Vec3::X).length() < EPSILON);

        // Halfway it is between the two, on neither.
        let (middle, _) = transition
            .advance(FLIGHT_DURATION * 0.5)
            .expect("a started flight has a pose");
        let direction = middle.offset().normalize();
        assert!(direction.dot(Vec3::X) < 0.999);
        assert!(direction.dot(Vec3::NEG_Y) < 0.999);

        // It lands on the requested axis view and stops flying.
        let (landed, finished) = transition
            .advance(FLIGHT_DURATION)
            .expect("a started flight has a pose");
        assert!(finished);
        assert!((landed.offset().normalize() - Vec3::NEG_Y).length() < 1e-4);
        assert!(transition.advance(0.0).is_none());
    }

    #[test]
    fn a_flight_takes_the_short_way_around_the_yaw() {
        // 3.0 rad to -3.0 rad is 0.28 rad the short way, not 6.0 the long way.
        let from = OrbitCamera::new(Vec3::ZERO, 1.0, 3.0, 0.0);
        let to = OrbitCamera::new(Vec3::ZERO, 1.0, -3.0, 0.0);
        let mut transition = ViewTransition::default();
        transition.start(from, to);

        let (middle, _) = transition
            .advance(FLIGHT_DURATION * 0.5)
            .expect("a started flight has a pose");
        assert!(
            shortest_arc(3.0, middle.yaw).abs() < 0.5,
            "the yaw travelled the long way around"
        );

        // The end pose is the requested one, modulo a full turn.
        let (landed, _) = transition
            .advance(FLIGHT_DURATION * 0.5)
            .expect("a started flight has a pose");
        assert!(shortest_arc(landed.yaw, -3.0).abs() < 1e-4);
    }

    #[test]
    fn a_flight_finishes_and_clears_itself() {
        let from = OrbitCamera::new(Vec3::ZERO, 1.0, 0.0, 0.0);
        let mut transition = ViewTransition::default();
        transition.start(from, from.with_view_axis(ViewAxis::PosZ));

        let (_, finished) = transition.advance(FLIGHT_DURATION * 0.5).unwrap();
        assert!(!finished, "half the duration is not the end");

        let (_, finished) = transition.advance(FLIGHT_DURATION).unwrap();
        assert!(finished);
        // A finished flight is not advanced any further.
        assert!(transition.advance(1.0).is_none());
    }

    #[test]
    fn cancelling_a_flight_stops_it() {
        let from = OrbitCamera::new(Vec3::ZERO, 1.0, 0.0, 0.0);
        let mut transition = ViewTransition::default();
        transition.start(from, from.with_view_axis(ViewAxis::PosX));
        transition.cancel();

        assert!(transition.advance(0.1).is_none());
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

    #[test]
    fn dragging_the_gizmo_orbits_the_camera() {
        let mut orbit = OrbitCamera::default_pose();
        let before = orbit.yaw;
        orbit.orbit_by(Vec2::new(12.0, 0.0));
        assert!(orbit.yaw < before, "a rightward drag turns the camera");
        assert_eq!(orbit.pitch, DEFAULT_PITCH);
    }
}
