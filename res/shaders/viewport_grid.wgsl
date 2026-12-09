// Ground grid: an infinite Blender-style grid on the z = 0 plane.
//
// One clip-space triangle covers the whole target. Each fragment turns its own
// screen position into a world-space ray, intersects the z = 0 plane and shades
// the grid at the point it found. The line widths and the fade are measured with
// `fwidth` - the size of one pixel in cell units - so the lines keep a constant
// width on screen and a level only fades out where its cells become smaller than
// a pixel. A top or parallel view therefore keeps the grid sharp across the whole
// view, while a grazing view dissolves it towards the horizon instead of aliasing.
//
// Bevy 0.20 inserts the material bind group layout at index 3 for mesh materials
// (`bevy_pbr::MATERIAL_BIND_GROUP_INDEX`); the `#{...}` substitution used by
// Bevy's own WESL shaders is not available to plain `.wgsl` sources.

struct GridUniform {
    // World point -> clip space: places the fragment at the real depth of the plane.
    clip_from_world: mat4x4<f32>,
    // Its inverse: turns a screen position back into a world-space ray.
    world_from_clip: mat4x4<f32>,
    // Camera position in world space (`w` unused, kept for the 16-byte alignment).
    camera_position: vec4<f32>,
    // View direction; `w` is 1.0 for a parallel projection.
    forward: vec4<f32>,
    // x = minor cell size in world units, y = minor cells per major line.
    cells: vec4<f32>,
    // x = minor line width, y = major line width, z = axis line width, in pixels.
    widths: vec4<f32>,
    // Linear colours; `a` is the opacity of that level.
    minor_color: vec4<f32>,
    major_color: vec4<f32>,
    axis_x_color: vec4<f32>,
    axis_y_color: vec4<f32>,
};

@group(3) @binding(0) var<uniform> grid: GridUniform;

// A cell smaller than FADE_START pixels starts to fade; at FADE_END (one pixel per
// cell) the level is gone, which is what keeps the far grid from aliasing.
const FADE_START: f32 = 0.35;
const FADE_END: f32 = 1.0;

// Fraction of the fading distance where the grid starts to disappear; at the
// fading distance itself it is gone.
const FADE_DISTANCE_START: f32 = 0.5;

// Softness of a line edge, in pixels: 1.0 is a crisp one-pixel line.
const LINE_FEATHER: f32 = 1.0;

// A ray closer than this to the plane's direction never hits it.
const PARALLEL_EPSILON: f32 = 1e-5;

// Farthest intersection still shaded, in world units. Beyond it the plane
// position is no longer representable and the fade has removed the lines anyway.
const MAX_DISTANCE: f32 = 1e6;

struct Vertex {
    @location(0) position: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    // Clip-space position of the pixel, i.e. its place on the near plane.
    @location(0) ndc: vec2<f32>,
};

struct FragmentOutput {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    // Reverse-Z: z = 0.0 is the far plane. The rasterized depth is discarded - the
    // fragment stage writes the depth of the plane point instead - but the vertex
    // has to stay inside the frustum, or the triangle would be clipped away.
    out.clip_position = vec4<f32>(vertex.position.xy, 0.0, 1.0);
    out.ndc = vertex.position.xy;
    return out;
}

// The point of the z = 0 plane the pixel at `ndc` looks at.
//
// `w` is the distance along the view to that point: 0 marks a missed ray (the pixel
// looks above the horizon, or the plane is behind it). The distance is what the
// fading distance is compared against.
fn plane_hit(ndc: vec2<f32>) -> vec4<f32> {
    // Unproject the near plane: with Bevy's reverse-Z the far plane sits at
    // infinity, so z = 1.0 is the only depth with a usable `w`.
    let near = grid.world_from_clip * vec4<f32>(ndc, 1.0, 1.0);
    let w = select(near.w, 1.0, abs(near.w) < 1e-8);
    let near_point = near.xyz / w;

    // A parallel projection sends every pixel along the same direction, from its
    // own place on the plane through the camera. Only the depth along the view is
    // removed from the unprojected point: it depends on the projection's near/far
    // values, and sliding the origin along the view must not move the point where
    // the ray meets the ground - taking the camera's height instead of the pixel's
    // own `z` shears the plane, which visibly tilts the grid of a grazing view.
    let parallel = grid.forward.w > 0.5;
    let along = dot(near_point - grid.camera_position.xyz, grid.forward.xyz);
    let on_camera_plane = near_point - grid.forward.xyz * along;
    let origin = select(grid.camera_position.xyz, on_camera_plane, parallel);
    let direction = select(
        normalize(near_point - grid.camera_position.xyz),
        grid.forward.xyz,
        parallel,
    );

    if (abs(direction.z) < PARALLEL_EPSILON) {
        return vec4<f32>(0.0);
    }
    let t = -origin.z / direction.z;
    if (!(t > 0.0) || t > MAX_DISTANCE) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(origin + direction * t, t);
}

// Coverage of the lines of a grid of `spacing` world units at `position`.
//
// `fwidth(coord)` is one pixel in cell units, so the distance to the nearest line
// divided by it is that distance in pixels: the line keeps a constant width at any
// zoom.
fn grid_line(position: vec2<f32>, spacing: f32, width: f32) -> f32 {
    let coord = position / spacing;
    let pixel_size = fwidth(coord);
    let pixels = abs(fract(coord - 0.5) - 0.5) / max(pixel_size, vec2<f32>(1e-8));
    let distance = min(pixels.x, pixels.y);
    return 1.0 - smoothstep(0.0, width * LINE_FEATHER, distance);
}

// How much of the grid survives at a pixel whose cells are `spacing` apart.
//
// The density of the *minor* cells drives this, so every level fades in step: the
// major lines dissolve at the same distance as the minor ones instead of lingering
// long after them.
fn screen_fade(position: vec2<f32>, spacing: f32) -> f32 {
    let pixel_size = fwidth(position / spacing);
    let density = max(pixel_size.x, pixel_size.y);
    return 1.0 - smoothstep(FADE_START, FADE_END, density);
}

// Coverage of the axis line `distance` world units away from it.
fn axis_line(distance: f32, width: f32) -> f32 {
    let pixels = abs(distance) / max(fwidth(distance), 1e-8);
    return 1.0 - smoothstep(0.0, width * LINE_FEATHER, pixels);
}

// `top` composited over `base`; both are non-premultiplied.
fn over(base: vec4<f32>, top: vec4<f32>) -> vec4<f32> {
    let alpha = top.a + base.a * (1.0 - top.a);
    if (alpha < 1e-5) {
        return vec4<f32>(0.0);
    }
    let rgb = (top.rgb * top.a + base.rgb * base.a * (1.0 - top.a)) / alpha;
    return vec4<f32>(rgb, alpha);
}

// Opacity `below` keeps when `above` covers the same pixel.
//
// A level *replaces* the fainter one, it does not add to it: where a major line is
// drawn the minor line under it is not blended in, and where an axis line is drawn
// neither grey is. That way the colour the user picked is the colour that is drawn,
// instead of a mix of the major colour with the minor one.
fn replaces(below: f32, above: f32) -> f32 {
    return below * (1.0 - above);
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let hit = plane_hit(in.ndc);
    let position = hit.xy;

    // Every derivative is taken unconditionally, before the miss is turned into a
    // transparent fragment, so the neighbouring pixels keep useful values.
    //
    // One fade drives every level: the screen-space density of the *minor* cells
    // (so the major lines dissolve with them) and the fading distance (so the whole
    // grid stops at the same place along the view).
    let fade = screen_fade(position, grid.cells.x)
        * (1.0 - smoothstep(grid.cells.z * FADE_DISTANCE_START, grid.cells.z, hit.w));

    let minor = grid_line(position, grid.cells.x, grid.widths.x) * fade;
    // `subdivision = 1` means a single-level grid: the major lines would land on
    // the minor ones and double their opacity, so they are dropped instead.
    let major_spacing = grid.cells.x * max(grid.cells.y, 1.0);
    let major_coverage = grid_line(position, major_spacing, grid.widths.y) * fade;
    let major = select(0.0, major_coverage, grid.cells.y > 1.5);
    // The X axis is the line y = 0, the Y axis the line x = 0.
    let x_axis = axis_line(position.y, grid.widths.z) * fade;
    let y_axis = axis_line(position.x, grid.widths.z) * fade;

    // Every level replaces the one below it, so the drawn colour is the colour the
    // user picked: a major line hides the minor line it sits on, and an axis line
    // hides both greys.
    let axis = max(x_axis, y_axis);
    let minor_alpha = replaces(minor, max(major, axis));
    let major_alpha = replaces(major, axis);

    var color = vec4<f32>(0.0);
    color = over(color, vec4<f32>(grid.minor_color.rgb, grid.minor_color.a * minor_alpha));
    color = over(color, vec4<f32>(grid.major_color.rgb, grid.major_color.a * major_alpha));
    color = over(color, vec4<f32>(grid.axis_x_color.rgb, grid.axis_x_color.a * x_axis));
    color = over(color, vec4<f32>(grid.axis_y_color.rgb, grid.axis_y_color.a * y_axis));

    // A missed ray reports a distance of 0; a real hit is always in front.
    let visible = hit.w > 0.0;

    var out: FragmentOutput;
    out.color = select(vec4<f32>(0.0), color, visible);
    // The real depth of the plane point, so opaque geometry occludes the grid (and
    // geometry below the plane is hidden by it) instead of the grid being painted
    // at the far plane. A missed ray reports the far plane and blends nothing.
    let clip = grid.clip_from_world * vec4<f32>(hit.xyz, 1.0);
    out.depth = select(0.0, clip.z / clip.w, visible);
    return out;
}
