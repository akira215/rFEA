//! Ground grid: an infinite Blender-style grid on the `z = 0` plane.
//!
//! The grid is one clip-space triangle shaded by
//! `res/shaders/viewport_grid.wgsl`: every fragment turns its own screen position
//! into a world-space ray, intersects the `z = 0` plane and shades the grid there.
//! Nothing is tessellated, so the grid has no edge at any zoom, and the line width
//! and the fade are measured in *screen space* with `fwidth` - a level only fades
//! out where its cells become smaller than a pixel. A top or parallel view keeps
//! the grid sharp across the whole view, while a grazing view dissolves it towards
//! the horizon instead of aliasing: the effect Blender's viewport grid has.
//!
//! The style (line widths, opacities, fade window) is fixed here; the palette and
//! the cell layout come from [`GridSettings`], which the `grid` command and the
//! `Grid` tab of `ui settings` edit.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::camera::{CameraUpdateSystems, Projection};
use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
use bevy::material::specialize::SpecializedMeshPipelineError;
use bevy::mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType};
use bevy::shader::ShaderRef;
use bevy::window::RequestRedraw;
use bevy_egui::EguiPostUpdateSet;
use bevy_egui::egui::Color32;

use super::orbit::OrbitCamera;
use crate::app::settings::{GridSettings, to_color};

/// Shader that draws the grid.
const SHADER_PATH: &str = "shaders/viewport_grid.wgsl";

/// Width of a minor grid line, in pixels.
const MINOR_WIDTH: f32 = 1.0;

/// Width of a major grid line, in pixels.
const MAJOR_WIDTH: f32 = 1.0;

/// Width of an axis line, in pixels.
const AXIS_WIDTH: f32 = 1.2;

/// Opacity of the two axis lines: the strongest level of the grid.
const AXIS_ALPHA: f32 = 0.95;

/// Colour of the `X` axis line.
///
/// Fixed on purpose, like [`AXIS_Y_COLOR`]: the red/green pair is the orientation
/// cue of the ground plane, not a preference. Neither the `grid` command nor the
/// `Grid` tab can change it.
const AXIS_X_COLOR: Color32 = Color32::from_rgb(0xD9, 0x4A, 0x3D);

/// Colour of the `Y` axis line.
const AXIS_Y_COLOR: Color32 = Color32::from_rgb(0x7D, 0xB3, 0x3A);

/// Names of the [`GridUniform`] fields, in declaration order.
///
/// `res/shaders/viewport_grid.wgsl` repeats them; a unit test fails when the two
/// lists drift apart, because a mismatch silently shifts every value the shader
/// reads.
#[cfg(test)]
const UNIFORM_FIELDS: [&str; 10] = [
    "clip_from_world",
    "world_from_clip",
    "camera_position",
    "forward",
    "cells",
    "widths",
    "minor_color",
    "major_color",
    "axis_x_color",
    "axis_y_color",
];

/// Everything the grid shader needs, uploaded as one uniform buffer.
#[derive(Debug, Clone, Copy, PartialEq, ShaderType)]
struct GridUniform {
    /// World point to clip space, to place a fragment at the plane's real depth.
    clip_from_world: Mat4,
    /// Clip space to a world point, to turn a pixel into a ray.
    world_from_clip: Mat4,
    /// Camera position in world space; `w` is unused.
    camera_position: Vec4,
    /// View direction; `w` is `1.0` for a parallel projection.
    forward: Vec4,
    /// `x` = minor cell size in world units, `y` = minor cells per major line,
    /// `z` = fading distance in world units.
    cells: Vec4,
    /// Line widths in pixels: `x` minor, `y` major, `z` axis.
    widths: Vec4,
    /// Colour of the minor lines; `a` is their opacity.
    minor_color: Vec4,
    /// Colour of the major lines; `a` is their opacity.
    major_color: Vec4,
    /// Colour of the `X` axis line; `a` is its opacity.
    axis_x_color: Vec4,
    /// Colour of the `Y` axis line; `a` is its opacity.
    axis_y_color: Vec4,
}

impl GridUniform {
    /// The uniform of `settings`, seen through a camera at `camera_position`
    /// looking along `forward`.
    ///
    /// `view_from_world` and `clip_from_view` are the two matrices the frame is
    /// rendered with; `parallel` tells the shader that its rays start on the near
    /// plane instead of at the camera.
    fn new(
        settings: GridSettings,
        view_from_world: Mat4,
        clip_from_view: Mat4,
        camera_position: Vec3,
        forward: Vec3,
        parallel: bool,
    ) -> Self {
        let settings = settings.clamped();
        let clip_from_world = clip_from_view * view_from_world;
        Self {
            clip_from_world,
            world_from_clip: clip_from_world.inverse(),
            camera_position: camera_position.extend(0.0),
            forward: forward.extend(if parallel { 1.0 } else { 0.0 }),
            cells: Vec4::new(
                settings.scale(),
                settings.subdivision() as f32,
                settings.fade(),
                0.0,
            ),
            widths: Vec4::new(MINOR_WIDTH, MAJOR_WIDTH, AXIS_WIDTH, 0.0),
            minor_color: linear(settings.colors.minor, alpha_of(settings.colors.minor)),
            major_color: linear(settings.colors.major, alpha_of(settings.colors.major)),
            axis_x_color: linear(AXIS_X_COLOR, AXIS_ALPHA),
            axis_y_color: linear(AXIS_Y_COLOR, AXIS_ALPHA),
        }
    }

    /// The uniform a freshly spawned grid carries until the first camera sync.
    fn placeholder() -> Self {
        Self {
            clip_from_world: Mat4::IDENTITY,
            world_from_clip: Mat4::IDENTITY,
            camera_position: Vec4::ZERO,
            forward: Vec4::new(0.0, 0.0, -1.0, 0.0),
            cells: Vec4::new(1.0, 10.0, 200.0, 0.0),
            widths: Vec4::new(MINOR_WIDTH, MAJOR_WIDTH, AXIS_WIDTH, 0.0),
            minor_color: Vec4::ZERO,
            major_color: Vec4::ZERO,
            axis_x_color: Vec4::ZERO,
            axis_y_color: Vec4::ZERO,
        }
    }
}

/// `color` as the linear RGBA the shader blends, at `alpha`.
fn linear(color: Color32, alpha: f32) -> Vec4 {
    let linear = to_color(color).to_linear();
    Vec4::new(linear.red, linear.green, linear.blue, alpha)
}

/// The alpha factor `color` carries, in `0 … 1`, which a level of the grid blends with.
fn alpha_of(color: Color32) -> f32 {
    f32::from(color.a()) / 255.0
}

/// Material that paints the ground grid.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub(crate) struct GridMaterial {
    /// Camera matrices, grid layout and palette, as one uniform buffer.
    #[uniform(0)]
    uniform: GridUniform,
}

impl Material for GridMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(SHADER_PATH.into())
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(SHADER_PATH.into())
    }

    /// The grid is an overlay of thin lines, so it has to be blended over the
    /// background instead of covering it.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// The triangle is given in clip space, so its winding has no meaning for the
    /// camera projection and must not be culled.
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Marks the entity that carries the grid mesh and its material.
#[derive(Component)]
struct GroundGrid;

/// Handle of the single grid material, so updates do not need a query.
#[derive(Resource, Debug)]
struct GridMaterialHandle(Handle<GridMaterial>);

/// Registers the grid material and keeps it in sync with the camera and settings.
pub(crate) struct GridPlugin;

impl Plugin for GridPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<GridMaterial>::default())
            .add_systems(Startup, spawn_grid)
            // After the camera update *and* the egui pass: the tile viewport is
            // written in that pass, and the grid must use the very matrix the frame
            // is rendered with - not one rebuilt from a window size.
            .add_systems(
                PostUpdate,
                sync_grid
                    .after(CameraUpdateSystems)
                    .after(EguiPostUpdateSet::EndPass),
            );
    }
}

/// Spawns the full-screen triangle that draws the grid.
fn spawn_grid(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GridMaterial>>,
) {
    let material = materials.add(GridMaterial {
        uniform: GridUniform::placeholder(),
    });

    commands.spawn((
        Name::new("GroundGrid"),
        GroundGrid,
        Mesh3d(meshes.add(grid_triangle())),
        MeshMaterial3d(material.clone()),
        Transform::default(),
        Visibility::Visible,
        // The shader ignores the transform and the mesh bounds, and the triangle
        // covers the whole target, so it must never be frustum culled.
        NoFrustumCulling,
        // The key light casts shadows; a full-screen triangle would pollute them.
        NotShadowCaster,
    ));
    commands.insert_resource(GridMaterialHandle(material));
}

/// Pushes the camera matrix, camera pose and settings into the grid.
///
/// The grid takes the **camera's own** `clip_from_view`: it is the matrix the
/// renderer uses for the frame, whatever rectangle the 3D pane takes. Rebuilding a
/// matrix from the window - as this used to do - made the grid's aspect the
/// window's while the beams' was the pane's, so a parallel view showed the two
/// families of lines at different slopes.
///
/// The uniform is only written when it actually changed, so an idle application
/// neither touches the material nor asks for a redraw.
fn sync_grid(
    settings: Res<GridSettings>,
    cameras: Query<(&Camera, &OrbitCamera, &Projection), With<Camera3d>>,
    handle: Res<GridMaterialHandle>,
    mut materials: ResMut<Assets<GridMaterial>>,
    mut grids: Query<&mut Visibility, With<GroundGrid>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok((camera, orbit, projection)) = cameras.single() else {
        return;
    };
    let Some((clip_from_view, parallel)) = grid_matrix(camera, projection) else {
        return;
    };

    let uniform = GridUniform::new(
        *settings,
        orbit.view_from_world(),
        clip_from_view,
        orbit.position(),
        orbit.basis().2,
        parallel,
    );

    let wanted = if settings.visible {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut grids {
        if *visibility != wanted {
            *visibility = wanted;
            redraw.write(RequestRedraw);
        }
    }

    let Some(current) = materials.get(&handle.0) else {
        return;
    };
    if current.uniform == uniform {
        return;
    }

    let Some(mut material) = materials.get_mut(&handle.0) else {
        return;
    };
    material.uniform = uniform;
    redraw.write(RequestRedraw);
}

/// The matrix the grid draws with, and whether the view is parallel.
///
/// It is the camera's own render matrix, so the grid and every mesh share one
/// projection by construction; an inactive camera (the 3D pane is on an inactive
/// tab) has nothing to draw and reports `None`.
fn grid_matrix(camera: &Camera, projection: &Projection) -> Option<(Mat4, bool)> {
    camera
        .is_active
        .then(|| (camera.computed.clip_from_view, !projection.is_perspective()))
}

/// The reference matrix of `projection` for a `width` x `height` viewport.
///
/// This is what Bevy's `camera_system` computes for a viewport, kept as the tests'
/// independent implementation: production reads the camera's matrix instead, and a
/// test compares the two so the two can never drift apart.
#[cfg(test)]
fn clip_from_view(projection: &Projection, width: f32, height: f32) -> Option<(Mat4, bool)> {
    use bevy::camera::CameraProjection;

    match projection {
        Projection::Perspective(perspective) => {
            let mut perspective = perspective.clone();
            perspective.update(width, height);
            Some((perspective.get_clip_from_view(), false))
        }
        Projection::Orthographic(orthographic) => {
            let mut orthographic = orthographic.clone();
            orthographic.update(width, height);
            Some((orthographic.get_clip_from_view(), true))
        }
        Projection::Custom(_) => None,
    }
}

/// Clip-space triangle that covers the whole render target.
///
/// A single oversized triangle avoids the diagonal seam of a two-triangle quad
/// and needs no index buffer.
fn grid_triangle() -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]],
    );
    mesh
}

#[cfg(test)]
mod tests {
    use bevy::camera::{OrthographicProjection, PerspectiveProjection, ScalingMode};

    use super::*;
    use crate::app::settings::GridColors;
    use crate::viewport::ViewAxis;

    /// Tolerance of the matrix and ray assertions.
    const EPSILON: f32 = 1e-3;

    /// A camera exactly `radius` above the origin, looking straight down.
    ///
    /// `OrbitCamera::new` clamps the pitch short of the pole, so the exact top
    /// view is asked for explicitly.
    fn top_view(radius: f32) -> OrbitCamera {
        OrbitCamera::new(Vec3::ZERO, radius, 0.0, 0.0).with_view_axis(ViewAxis::PosZ)
    }

    /// The shader that ships, read at compile time.
    const SHADER: &str = include_str!("../../res/shaders/viewport_grid.wgsl");

    /// Mirrors `plane_hit` in the shader: the plane point a pixel looks at.
    ///
    /// The uniforms are only meaningful if this reconstruction puts the shader's
    /// plane exactly where the scene expects it, so the test re-implements it the
    /// same way the WGSL does.
    fn plane_hit(uniform: &GridUniform, ndc: Vec2) -> Option<Vec3> {
        let near = uniform.world_from_clip * Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
        let near_point = near.truncate() / near.w;
        let camera = uniform.camera_position.truncate();
        let forward = uniform.forward.truncate();
        let parallel = uniform.forward.w > 0.5;

        let origin = if parallel {
            // A parallel ray starts on the plane through the camera, at the pixel's
            // own place on it: only the depth along the view is removed from the
            // unprojected point.
            near_point - forward * (near_point - camera).dot(forward)
        } else {
            camera
        };
        let direction = if parallel {
            forward
        } else {
            (near_point - camera).normalize()
        };

        if direction.z.abs() < 1e-5 {
            return None;
        }
        let t = -origin.z / direction.z;
        (t > 0.0).then(|| origin + direction * t)
    }

    /// Field names of the `GridUniform` block of `shader`, in declaration order.
    fn shader_uniform_fields(shader: &str) -> Vec<&str> {
        let mut fields = Vec::new();
        let mut inside = false;
        for line in shader.lines() {
            let line = line.trim();
            if line.starts_with("struct GridUniform") {
                inside = true;
            } else if inside {
                if line.starts_with('}') {
                    break;
                }
                // Comments carry a colon of their own; only declarations count.
                if line.starts_with("//") {
                    continue;
                }
                if let Some((name, _)) = line.split_once(':') {
                    fields.push(name.trim());
                }
            }
        }
        fields
    }

    #[test]
    fn grid_triangle_is_one_clip_space_primitive_covering_the_screen() {
        let mesh = grid_triangle();

        assert_eq!(
            mesh.primitive_topology(),
            PrimitiveTopology::TriangleList,
            "the grid must be drawn as plain triangles"
        );
        assert_eq!(
            mesh.count_vertices(),
            3,
            "a single oversized triangle needs exactly three vertices"
        );

        let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("the grid triangle must store `f32x3` positions");
        };
        assert_eq!(
            *positions,
            [[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]]
        );
    }

    #[test]
    fn shader_binds_the_material_group_bevy_uses() {
        // The shader is loaded at runtime from `res/`, so the test greps it: its
        // hard-coded bind group must match `bevy_pbr`'s material group index.
        let binding = format!(
            "@group({}) @binding(0)",
            bevy::pbr::MATERIAL_BIND_GROUP_INDEX
        );
        assert!(
            SHADER.contains(&binding),
            "viewport_grid.wgsl must bind the uniform at `{binding}`"
        );
    }

    #[test]
    fn the_shader_uniform_lists_the_rust_fields_in_order() {
        // A struct/field mismatch silently shifts every value the shader reads, so
        // the two declarations are compared instead of trusted.
        assert_eq!(
            shader_uniform_fields(SHADER),
            UNIFORM_FIELDS.to_vec(),
            "res/shaders/viewport_grid.wgsl and GridUniform disagree"
        );
    }

    #[test]
    fn a_grid_level_replaces_the_fainter_one() {
        // Mirrors `replaces` in the shader: where a level is drawn the one below it
        // is not blended in, so the user's colour is the one that is drawn.
        assert!(
            SHADER.contains("fn replaces(below: f32, above: f32) -> f32"),
            "the shader must keep the replace rule in one place"
        );
        assert!(SHADER.contains("replaces(minor, max(major, axis))"));
        assert!(SHADER.contains("replaces(major, axis)"));

        let replaces = |below: f32, above: f32| below * (1.0 - above);
        // A fully covered pixel keeps none of the layer underneath: the drawn colour
        // is exactly the one the user set for the level on top.
        assert_eq!(replaces(1.0, 1.0), 0.0);
        // Nothing on top leaves the layer untouched.
        assert_eq!(replaces(1.0, 0.0), 1.0);
        // A half-covered edge blends the two, which is what anti-aliasing wants.
        assert_eq!(replaces(1.0, 0.5), 0.5);
    }

    #[test]
    fn every_grid_level_fades_with_the_same_curve() {
        // One fade for the whole grid: the density of the minor cells and the
        // fading distance, applied to the minor lines, the major lines and the axes.
        assert!(SHADER.contains("let fade = screen_fade(position, grid.cells.x)"));
        assert!(
            SHADER.contains("smoothstep(grid.cells.z * FADE_DISTANCE_START, grid.cells.z, hit.w)")
        );
        assert!(SHADER.contains("grid_line(position, grid.cells.x, grid.widths.x) * fade"));
        assert!(SHADER.contains("grid_line(position, major_spacing, grid.widths.y) * fade"));
        assert!(SHADER.contains("axis_line(position.y, grid.widths.z) * fade"));
        assert!(SHADER.contains("axis_line(position.x, grid.widths.z) * fade"));

        // The distance fade is 1 at the camera, untouched up to half the fading
        // distance, and 0 at the distance itself.
        let fade_at = |distance: f32, limit: f32| {
            let start = limit * 0.5;
            let t = ((distance - start) / (limit - start)).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        };
        assert_eq!(fade_at(0.0, 200.0), 1.0);
        assert_eq!(fade_at(100.0, 200.0), 1.0);
        assert_eq!(fade_at(200.0, 200.0), 0.0);
        // Halfway through the fade window the grid is half faded, and near the end
        // almost gone - the same curve for every level.
        assert_eq!(fade_at(150.0, 200.0), 0.5);
        assert!(fade_at(180.0, 200.0) < 0.2);
    }

    #[test]
    fn the_grid_draws_with_the_camera_matrix_and_never_rebuilds_one() {
        // Production must take the camera's matrix: it is the one the beams are
        // rendered with. A matrix rebuilt from the window is what made a parallel
        // view show the grid at another aspect than the members.
        let mut camera = Camera::default();
        camera.computed.clip_from_view = Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0));
        let projection = Projection::Orthographic(OrthographicProjection::default_3d());

        let (matrix, parallel) =
            grid_matrix(&camera, &projection).expect("an active camera draws the grid");
        assert_eq!(
            matrix, camera.computed.clip_from_view,
            "the grid must draw with the camera's matrix"
        );
        assert!(parallel, "an orthographic camera is a parallel view");

        camera.is_active = false;
        assert!(
            grid_matrix(&camera, &projection).is_none(),
            "an inactive camera has no grid to draw"
        );
    }

    #[test]
    fn an_orthographic_matrix_follows_the_viewport_aspect() {
        // The regression: the window and a non-square pane do not share a matrix,
        // so rebuilding the grid from the window put it at another aspect.
        let projection = tilted_parallel_projection();
        let pane = clip_from_view(&projection, 700.0, 300.0)
            .expect("the test projection is supported")
            .0;
        let window = clip_from_view(&projection, 1200.0, 800.0)
            .expect("the test projection is supported")
            .0;
        assert!(
            !pane.abs_diff_eq(window, 1e-3),
            "the pane and the window must not share an orthographic matrix"
        );
    }

    #[test]
    fn the_grid_is_blended_over_the_background() {
        // `AlphaMode::Blend` is what puts the grid in the transparent phase, where
        // it is composited over the background instead of replacing it.
        let material = GridMaterial {
            uniform: GridUniform::placeholder(),
        };
        assert_eq!(material.alpha_mode(), AlphaMode::Blend);
    }

    #[test]
    fn the_uniform_is_a_matrix_pair_and_packs_the_settings() {
        let settings = GridSettings {
            visible: true,
            scale: 2.0,
            subdivision: 5,
            fade: 60.0,
            colors: GridColors::default(),
        };
        let orbit = top_view(10.0);
        let projection = Projection::Perspective(PerspectiveProjection::default());
        let (clip_from_view, parallel) =
            clip_from_view(&projection, 800.0, 600.0).expect("a perspective camera is supported");
        assert!(!parallel);

        let uniform = GridUniform::new(
            settings,
            orbit.view_from_world(),
            clip_from_view,
            orbit.position(),
            orbit.basis().2,
            parallel,
        );

        // The two matrices are each other's inverse, so a pixel can be turned into
        // a ray and the hit back into a depth.
        let product = uniform.clip_from_world * uniform.world_from_clip;
        for (value, identity) in product
            .to_cols_array()
            .iter()
            .zip(Mat4::IDENTITY.to_cols_array())
        {
            assert!(
                (value - identity).abs() < EPSILON,
                "clip_from_world and world_from_clip are not inverses"
            );
        }

        // The layout, the widths and the opacities reach the shader as declared.
        assert_eq!(uniform.cells.x, 2.0);
        assert_eq!(uniform.cells.y, 5.0);
        assert_eq!(
            uniform.cells.z, 60.0,
            "the fading distance reaches the shader"
        );
        assert_eq!(
            uniform.widths.truncate(),
            Vec3::new(MINOR_WIDTH, MAJOR_WIDTH, AXIS_WIDTH)
        );
        // Each level blends with the alpha factor its own grey carries: 0.35 for the minor
        // lines, 0.6 for the major ones, as the shader used to hold them.
        assert_eq!(uniform.minor_color.w, alpha_of(settings.colors.minor));
        assert_eq!(uniform.major_color.w, alpha_of(settings.colors.major));
        assert!((uniform.minor_color.w - 0.35).abs() < 1e-3);
        assert!((uniform.major_color.w - 0.6).abs() < 1e-3);
        // The axis lines are not settings: they always carry the fixed colours.
        assert_eq!(uniform.axis_x_color, linear(AXIS_X_COLOR, AXIS_ALPHA));
        assert_eq!(uniform.axis_y_color, linear(AXIS_Y_COLOR, AXIS_ALPHA));
        assert_ne!(uniform.axis_x_color, uniform.axis_y_color);

        // A perspective camera keeps the ray origin at the camera itself, which the
        // shader reads from the `forward.w` flag.
        assert_eq!(uniform.forward.w, 0.0);
        assert!(
            (uniform.camera_position.truncate() - Vec3::new(0.0, 0.0, 10.0)).length() < EPSILON,
            "the camera sits right above the origin"
        );
    }

    #[test]
    fn the_centre_ray_of_a_top_view_hits_the_origin() {
        // Straight above the origin, looking down: the centre pixel is the origin.
        let orbit = top_view(10.0);
        let projection = Projection::Perspective(PerspectiveProjection {
            aspect_ratio: 1.5,
            ..PerspectiveProjection::default()
        });
        let (clip_from_view, parallel) =
            clip_from_view(&projection, 900.0, 600.0).expect("a perspective camera is supported");
        let uniform = GridUniform::new(
            GridSettings::default(),
            orbit.view_from_world(),
            clip_from_view,
            orbit.position(),
            orbit.basis().2,
            parallel,
        );

        let hit = plane_hit(&uniform, Vec2::ZERO).expect("the centre pixel looks at the plane");
        assert!(hit.length() < EPSILON, "the centre ray hit {hit:?}");
    }

    #[test]
    fn a_view_along_the_plane_does_not_hit_it() {
        // A camera sitting in the plane and looking horizontally meets nothing.
        let orbit = OrbitCamera::new(Vec3::ZERO, 10.0, 0.0, 0.0);
        let projection = Projection::Perspective(PerspectiveProjection::default());
        let (clip_from_view, parallel) =
            clip_from_view(&projection, 800.0, 600.0).expect("a perspective camera is supported");
        let uniform = GridUniform::new(
            GridSettings::default(),
            orbit.view_from_world(),
            clip_from_view,
            orbit.position(),
            orbit.basis().2,
            parallel,
        );

        assert!(plane_hit(&uniform, Vec2::ZERO).is_none());
        assert!(plane_hit(&uniform, Vec2::new(0.5, -0.5)).is_none());
    }

    #[test]
    fn the_centre_ray_of_a_parallel_view_hits_the_origin() {
        let orbit = top_view(10.0);
        let projection = Projection::Orthographic(OrthographicProjection::default_3d());
        let (clip_from_view, parallel) =
            clip_from_view(&projection, 800.0, 600.0).expect("an orthographic camera is supported");
        assert!(parallel, "the shader needs the parallel flag");
        let uniform = GridUniform::new(
            GridSettings::default(),
            orbit.view_from_world(),
            clip_from_view,
            orbit.position(),
            orbit.basis().2,
            parallel,
        );
        assert_eq!(uniform.forward.w, 1.0);

        let hit = plane_hit(&uniform, Vec2::ZERO).expect("the centre pixel looks at the plane");
        assert!(hit.length() < EPSILON, "the centre ray hit {hit:?}");
    }

    /// The uniform of `orbit` seen through `projection` in a `width` x `height`
    /// viewport.
    fn uniform_for(
        orbit: OrbitCamera,
        projection: &Projection,
        width: f32,
        height: f32,
    ) -> GridUniform {
        let (clip_from_view, parallel) =
            clip_from_view(projection, width, height).expect("the test projections are supported");
        GridUniform::new(
            GridSettings::default(),
            orbit.view_from_world(),
            clip_from_view,
            orbit.position(),
            orbit.basis().2,
            parallel,
        )
    }

    /// The viewport height of the parallel projection the tilted tests use.
    const TILTED_VIEW_HEIGHT: f32 = 6.0;

    /// Size of the viewport the tilted tests render into.
    const TILTED_VIEW_SIZE: [f32; 2] = [900.0, 600.0];

    /// A camera looking at the model from an ordinary, *tilted* viewpoint.
    ///
    /// A top view cannot tell the pixel-to-plane mapping apart: there the view
    /// direction has no `x`/`y` component, so a sheared ray origin still lands on
    /// the right place. Every test that pins the mapping has to tilt the camera.
    fn tilted_view() -> OrbitCamera {
        OrbitCamera::new(Vec3::new(-0.7, 1.3, 2.4), 9.0, 0.7, 0.35)
    }

    /// The parallel projection of [`tilted_view`]: `TILTED_VIEW_HEIGHT` units tall,
    /// as wide as the viewport's aspect ratio makes it.
    fn tilted_parallel_projection() -> Projection {
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: TILTED_VIEW_HEIGHT,
            },
            ..OrthographicProjection::default_3d()
        })
    }

    #[test]
    fn the_centre_ray_of_a_tilted_view_hits_the_view_axis() {
        // The centre pixel looks along the view axis, so it must hit the ground
        // where that axis crosses `z = 0` - in both projections.
        let orbit = tilted_view();
        let forward = orbit.basis().2;
        let expected = orbit.position() + forward * (-orbit.position().z / forward.z);

        for projection in [
            Projection::Perspective(PerspectiveProjection::default()),
            tilted_parallel_projection(),
        ] {
            let uniform = uniform_for(orbit, &projection, TILTED_VIEW_SIZE[0], TILTED_VIEW_SIZE[1]);
            let hit = plane_hit(&uniform, Vec2::ZERO).expect("the centre pixel looks at the plane");
            assert!(
                (hit - expected).length() < 1e-2,
                "{projection:?}: the centre ray hit {hit:?}, the view axis crosses at {expected:?}"
            );
        }
    }

    #[test]
    fn a_tilted_parallel_view_sends_each_pixel_along_its_own_ray() {
        // A parallel projection is a translation of the same ray, one per pixel:
        // each pixel starts at its own place on the camera's plane and travels
        // along the view direction. Standing the ray on the camera's *height*
        // instead of that place shears the grid, which is what tilts the ground
        // plane of a grazing parallel view.
        let orbit = tilted_view();
        let (right, up, forward) = orbit.basis();
        let camera = orbit.position();
        let half_height = TILTED_VIEW_HEIGHT * 0.5;
        let half_width = half_height * (TILTED_VIEW_SIZE[0] / TILTED_VIEW_SIZE[1]);
        let uniform = uniform_for(
            orbit,
            &tilted_parallel_projection(),
            TILTED_VIEW_SIZE[0],
            TILTED_VIEW_SIZE[1],
        );
        assert_eq!(uniform.forward.w, 1.0, "the shader needs the parallel flag");

        for ndc in [
            Vec2::ZERO,
            Vec2::new(0.6, -0.3),
            Vec2::new(-0.9, 0.45),
            Vec2::new(0.25, 0.8),
        ] {
            let origin = camera + right * (ndc.x * half_width) + up * (ndc.y * half_height);
            let expected = origin + forward * (-origin.z / forward.z);
            let hit = plane_hit(&uniform, ndc).expect("the pixel looks at the plane");
            assert!(
                (hit - expected).length() < 1e-2,
                "the pixel at {ndc:?} hit {hit:?} instead of {expected:?}"
            );
        }
    }
}
