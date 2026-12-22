// The 2D world's background and grid, drawn under every sprite: the level's
// background colour (when the level has settings; otherwise the cleared
// default shows), then lines at powers of ten of world units, the spacing chosen
// so neighbouring lines stay about ten pixels or more apart, the finer set
// fading out as the view zooms away and the coarser one fading in. The two world
// axes are tinted. One fullscreen triangle; the lines are anti-aliased by their
// screen-space derivative.

struct Grid {
    centre: vec2<f32>,
    half: vec2<f32>,
    // The editor's translation snap step (0: none, as in a game).
    snap_step: f32,
    // 0 while the editor's grid toggle is off.
    shown: u32,
    pad: vec2<u32>,
}

// The level's 2D settings, the join's one packed row (`World2DRow`; all zero:
// none).
struct World2D {
    background: vec4<f32>,
    // [live, show_grid, 0, 0]
    flags: vec4<u32>,
}

@group(0) @binding(0) var<uniform> grid: Grid;
@group(0) @binding(1) var<storage, read> settings: array<World2D>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec2<f32>,
    // Opaque when the level names a background, transparent otherwise.
    @location(1) @interpolate(flat) background: vec4<f32>,
    @location(2) @interpolate(flat) show_grid: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    // A triangle covering the screen.
    let ndc = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    let level = settings[0];
    var out: VsOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.world = grid.centre + ndc * grid.half;
    out.background = vec4<f32>(0.0);
    out.show_grid = grid.shown;
    if level.flags.x != 0u {
        out.background = vec4<f32>(level.background.rgb, 1.0);
        out.show_grid = grid.shown & level.flags.y;
    }
    return out;
}

// Coverage (0..1) of the lines every `spacing` world units, one pixel wide.
fn lines(p: vec2<f32>, spacing: f32, per_pixel: vec2<f32>) -> f32 {
    let d = abs(fract(p / spacing - 0.5) - 0.5) * spacing / per_pixel;
    return 1.0 - min(min(d.x, d.y), 1.0);
}

// The grid's colour and coverage at `world`.
fn grid_lines(world: vec2<f32>, per_pixel: vec2<f32>) -> vec4<f32> {
    // World units across ten pixels, and the power of ten at or above it.
    let target_units = max(per_pixel.x, per_pixel.y) * 10.0;
    let exponent = ceil(log2(target_units) / log2(10.0));
    let fine = pow(10.0, exponent);
    // 0 where `fine` has just become wide enough, 1 as it is about to be
    // replaced by the next power of ten.
    let fade = 1.0 - clamp(log2(target_units) / log2(10.0) - (exponent - 1.0), 0.0, 1.0);
    let minor = lines(world, fine, per_pixel) * fade;
    let major = lines(world, fine * 10.0, per_pixel);

    // Linear colours on the slate background.
    let minor_colour = vec3<f32>(0.020, 0.026, 0.038);
    let major_colour = vec3<f32>(0.038, 0.048, 0.072);
    var colour = minor_colour;
    var alpha = minor * 0.9;
    // The snap step's lines, drawn once they are eight pixels or more apart.
    let step_pixels = grid.snap_step / max(per_pixel.x, per_pixel.y);
    if (step_pixels >= 8.0) {
        let snap = lines(world, grid.snap_step, per_pixel) * 0.9;
        if (snap > alpha) {
            colour = vec3<f32>(0.030, 0.052, 0.085);
            alpha = snap;
        }
    }
    if (major > alpha) {
        colour = major_colour;
        alpha = major;
    }
    // The axes: red along X, green along Y, a pixel and a half wide.
    let axis = 1.0 - min(abs(world) / (per_pixel * 1.5), vec2<f32>(1.0));
    if (axis.y > alpha) {
        colour = vec3<f32>(0.20, 0.045, 0.045);
        alpha = axis.y;
    }
    if (axis.x > alpha) {
        colour = vec3<f32>(0.045, 0.16, 0.06);
        alpha = axis.x;
    }
    return vec4<f32>(colour, alpha);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let per_pixel = max(fwidth(in.world), vec2<f32>(1e-6));
    var lines_colour = vec4<f32>(0.0);
    if in.show_grid != 0u {
        lines_colour = grid_lines(in.world, per_pixel);
    }
    if in.background.a == 0.0 {
        return lines_colour;
    }
    return vec4<f32>(mix(in.background.rgb, lines_colour.rgb, lines_colour.a), 1.0);
}
