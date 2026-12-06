// Viewport background: one clip-space triangle shaded with four corner colors.
//
// The vertex stage writes clip space directly, so the camera is irrelevant: the
// triangle is given at the far plane (reverse-Z, where 0.0 is the far plane) and
// any scene geometry wins the `GreaterEqual` depth test against it.

struct BackgroundCorners {
    top_left: vec4<f32>,
    top_right: vec4<f32>,
    bottom_left: vec4<f32>,
    bottom_right: vec4<f32>,
};

// Bevy 0.20 inserts the material bind group layout at index 3 for mesh
// materials (`bevy_pbr::MATERIAL_BIND_GROUP_INDEX`); the `#{...}` substitution
// used by Bevy's own WESL shaders is not available to plain `.wgsl` sources.
@group(3) @binding(0) var<uniform> corners: BackgroundCorners;

struct Vertex {
    @location(0) position: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    // Reverse-Z: z = 0.0 is the far plane, so everything else draws on top.
    out.clip_position = vec4<f32>(vertex.position.xy, 0.0, 1.0);
    // Clip space has +Y pointing up; flip it so `uv.y` grows downwards like a
    // screen does, which is the order the corner colors are supplied in.
    out.uv = vertex.position.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let top = mix(corners.top_left, corners.top_right, in.uv.x);
    let bottom = mix(corners.bottom_left, corners.bottom_right, in.uv.x);
    // A solid background is simply four equal corners, so one code path covers
    // both the solid and the gradient mode.
    return vec4<f32>(mix(top, bottom, in.uv.y).rgb, 1.0);
}
