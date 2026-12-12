// The 2D world's background grid, drawn under every sprite: lines at powers of
// ten of world units, the spacing chosen so neighbouring lines stay about ten
// pixels or more apart, the finer set fading out as the view zooms away and the
// coarser one fading in. The two world axes are tinted. One fullscreen triangle;
// the lines are anti-aliased by their screen-space derivative.

struct Grid {
    centre: vec2<f32>,
    half: vec2<f32>,
}

@group(0) @binding(0) var<uniform> grid: Grid;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    // A triangle covering the screen.
    let ndc = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: VsOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.world = grid.centre + ndc * grid.half;
    return out;
}

// Coverage (0..1) of the lines every `spacing` world units, one pixel wide.
fn lines(p: vec2<f32>, spacing: f32, per_pixel: vec2<f32>) -> f32 {
    let d = abs(fract(p / spacing - 0.5) - 0.5) * spacing / per_pixel;
    return 1.0 - min(min(d.x, d.y), 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let per_pixel = max(fwidth(in.world), vec2<f32>(1e-6));
    // World units across ten pixels, and the power of ten at or above it.
    let target_units = max(per_pixel.x, per_pixel.y) * 10.0;
    let exponent = ceil(log2(target_units) / log2(10.0));
    let fine = pow(10.0, exponent);
    // 0 where `fine` has just become wide enough, 1 as it is about to be
    // replaced by the next power of ten.
    let fade = 1.0 - clamp(log2(target_units) / log2(10.0) - (exponent - 1.0), 0.0, 1.0);
    let minor = lines(in.world, fine, per_pixel) * fade;
    let major = lines(in.world, fine * 10.0, per_pixel);

    // Linear colours on the slate background.
    let minor_colour = vec3<f32>(0.020, 0.026, 0.038);
    let major_colour = vec3<f32>(0.038, 0.048, 0.072);
    var colour = minor_colour;
    var alpha = minor * 0.9;
    if (major > alpha) {
        colour = major_colour;
        alpha = major;
    }
    // The axes: red along X, green along Y, a pixel and a half wide.
    let axis = 1.0 - min(abs(in.world) / (per_pixel * 1.5), vec2<f32>(1.0));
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
