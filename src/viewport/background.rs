//! Viewport background: one clip-space triangle shaded with the four corner
//! colors of [`GuiColors`].
//!
//! The vertex shader writes clip space directly and ignores the camera, so the
//! background needs neither a second camera pass nor a scene-space quad: at
//! `z = 0` in a reverse-Z depth buffer every fragment sits on the far plane and
//! loses the `GreaterEqual` depth test wherever real geometry was drawn.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::material::specialize::SpecializedMeshPipelineError;
use bevy::mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType};
use bevy::shader::ShaderRef;
use bevy::window::RequestRedraw;

use crate::app::settings::{BackgroundTheme, GuiColors};

/// Shader that draws the background triangle.
const SHADER_PATH: &str = "shaders/viewport_background.wgsl";

/// Corner colors handed to the background shader, in linear space.
///
/// Four `Vec4`s are 64 bytes, which is 16-byte aligned and laid out identically
/// to the `BackgroundCorners` struct in the shader.
#[derive(Debug, Clone, Copy, PartialEq, ShaderType)]
struct BackgroundCorners {
    /// Color of the top-left corner.
    top_left: Vec4,
    /// Color of the top-right corner.
    top_right: Vec4,
    /// Color of the bottom-left corner.
    bottom_left: Vec4,
    /// Color of the bottom-right corner.
    bottom_right: Vec4,
}

impl BackgroundCorners {
    /// Samples the four corner colors of `theme`.
    fn from_theme(theme: BackgroundTheme) -> Self {
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners().map(Vec4::from);
        Self {
            top_left,
            top_right,
            bottom_left,
            bottom_right,
        }
    }
}

/// Material that paints the viewport background.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub(crate) struct BackgroundMaterial {
    /// Corner colors, uploaded as a single uniform buffer.
    #[uniform(0)]
    corners: BackgroundCorners,
}

impl BackgroundMaterial {
    /// Creates the material that paints `theme`.
    fn from_theme(theme: BackgroundTheme) -> Self {
        Self {
            corners: BackgroundCorners::from_theme(theme),
        }
    }
}

impl Material for BackgroundMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(SHADER_PATH.into())
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(SHADER_PATH.into())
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

/// Handle of the single background material, so updates do not need a query.
#[derive(Resource, Debug)]
struct BackgroundMaterialHandle(Handle<BackgroundMaterial>);

/// Registers the background material and keeps it in sync with [`GuiColors`].
pub(crate) struct BackgroundPlugin;

impl Plugin for BackgroundPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<BackgroundMaterial>::default())
            .add_systems(Startup, spawn_background)
            // Only re-upload the uniform when the colors actually changed, so an
            // idle app neither touches the material nor requests redraws.
            .add_systems(
                Update,
                update_background.run_if(resource_changed::<GuiColors>),
            );
    }
}

/// Spawns the full-screen background triangle.
fn spawn_background(
    mut commands: Commands,
    colors: Res<GuiColors>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BackgroundMaterial>>,
) {
    let material = materials.add(BackgroundMaterial::from_theme(colors.background));

    commands.spawn((
        Name::new("ViewportBackground"),
        Mesh3d(meshes.add(background_triangle())),
        MeshMaterial3d(material.clone()),
        // The shader ignores the transform and the mesh bounds, and the triangle
        // covers the whole target, so it must never be frustum culled.
        NoFrustumCulling,
        // The key light casts shadows; a full-screen backdrop would pollute them.
        NotShadowCaster,
    ));
    commands.insert_resource(BackgroundMaterialHandle(material));
}

/// Pushes the current corner colors into the background material.
fn update_background(
    colors: Res<GuiColors>,
    handle: Res<BackgroundMaterialHandle>,
    mut materials: ResMut<Assets<BackgroundMaterial>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(mut material) = materials.get_mut(&handle.0) else {
        return;
    };

    let corners = BackgroundCorners::from_theme(colors.background);
    if material.corners == corners {
        return;
    }

    material.corners = corners;
    redraw.write(RequestRedraw);
}

/// Clip-space triangle that covers the whole render target.
///
/// A single oversized triangle avoids the diagonal seam of a two-triangle quad
/// and needs no index buffer.
fn background_triangle() -> Mesh {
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
    use super::*;
    use crate::app::settings::{BackgroundMode, Gradient, GradientDirection};

    #[test]
    fn background_triangle_is_one_clip_space_primitive_covering_the_screen() {
        let mesh = background_triangle();

        assert_eq!(
            mesh.primitive_topology(),
            PrimitiveTopology::TriangleList,
            "the background must be drawn as plain triangles"
        );
        assert_eq!(
            mesh.count_vertices(),
            3,
            "a single oversized triangle needs exactly three vertices"
        );

        let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("the background triangle must store `f32x3` positions");
        };
        // (-1, -1), (3, -1) and (-1, 3) is the clip-space triangle that covers the
        // whole [-1, 1] square with a single primitive, at the far plane.
        assert_eq!(
            *positions,
            [[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]]
        );
    }

    #[test]
    fn corners_follow_the_theme() {
        let theme = BackgroundTheme {
            mode: BackgroundMode::Gradient,
            color: bevy_egui::egui::Color32::BLACK,
            gradient: Gradient {
                end_color: bevy_egui::egui::Color32::WHITE,
                direction: GradientDirection::Vertical,
            },
        };

        let corners = BackgroundCorners::from_theme(theme);
        assert_eq!(corners.top_left, corners.top_right);
        assert_eq!(corners.bottom_left, corners.bottom_right);
        assert_eq!(corners.top_left, Vec4::W);
        assert_eq!(corners.bottom_left, Vec4::ONE);
    }

    #[test]
    fn shader_binds_the_material_group_bevy_uses() {
        // The shader is loaded at runtime from `res/`, but its hard-coded bind
        // group must match `bevy_pbr`'s material group index.
        const SHADER: &str = include_str!("../../res/shaders/viewport_background.wgsl");
        let binding = format!(
            "@group({}) @binding(0)",
            bevy::pbr::MATERIAL_BIND_GROUP_INDEX
        );

        assert!(
            SHADER.contains(&binding),
            "viewport_background.wgsl must bind the uniform at `{binding}`"
        );
    }
}
