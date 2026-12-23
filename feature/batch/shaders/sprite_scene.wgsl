enable wgpu_binding_array;
//!use sprite_instance
//!use texture_demand
//!use scene_texture_table
//!use canvas_mask

// ── Sprite Batch: scene overlay ─────────────────────────────────────────────
//
// `sprite.wgsl` for authored scene sprites (`SpriteBatchPass::scene_overlay`):
// the same vertex-pulled quads, with each sprite's image sampled from the
// scene's bindless texture table (group 1, the slot the sprite's row carries
// in `atlas_layer`) instead of the pass's own atlas array. `0xffffffff`: no
// image, the tint alone.

struct SpriteCamera {
    view_proj: mat4x4<f32>,
    // `x`: 1 when sprites follow the camera by their parallax (a game), 0 when
    // they do not (the editor, where a sprite sits where its owner is).
    parallax: vec4<f32>,
}
@group(0) @binding(0) var<uniform> camera: SpriteCamera;

@group(0) @binding(3) var<storage, read> instances: array<SpriteInstance>;
@group(0) @binding(4) var<storage, read> draw_order: array<u32>;

//!declare scene_texture_table(1, 0)
// The feedback pass's (`SpriteBatchPass::scene_feedback`; the shading program
// drops this, `helio_mats::without_texture_demand`): the mip each table slot is
// read at this frame (`texture_demand.wgsl`).
//!declare texture_demand(1, 0)

const NO_TEXTURE: u32 = 0xffffffffu;

struct VertexIn {
    @location(0) quad_pos: vec2<f32>,
    @location(1) quad_uv: vec2<f32>,
}

struct VOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) texture: u32,
    // The lit-mask class word (`fs_lit_mask` alone reads it).
    @location(3) @interpolate(flat) canvas_class: u32,
}

@vertex
fn vs_main(v: VertexIn, @builtin(instance_index) instance_index: u32) -> VOut {
    let inst = instances[draw_order[instance_index]];

    let c = cos(inst.rotation);
    let s = sin(inst.rotation);
    let local = v.quad_pos * inst.size;
    let rotated = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    // A sprite that follows the camera (a distant layer) is moved by its
    // share of the camera's centre: the orthographic camera's clip position
    // is `(world - centre) * scale`, so the centre is read back from its matrix.
    let cam_scale = vec2<f32>(camera.view_proj[0][0], camera.view_proj[1][1]);
    let cam_centre = -vec2<f32>(camera.view_proj[3][0], camera.view_proj[3][1]) / cam_scale;
    // `inst.position` and `cam_centre` are relative to the frame's origin
    // (`parallax.yz`); following is a share of the camera's absolute position.
    let world = rotated + inst.position
        + (cam_centre + camera.parallax.yz) * inst.camera_follow * camera.parallax.x;

    var out: VOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world, 0.0, 1.0);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, v.quad_uv);
    out.color = inst.color;
    out.texture = inst.atlas_layer;
    out.canvas_class = inst.canvas_class;
    return out;
}

fn sample_sprite_texture(texture_index: u32, uv: vec2<f32>) -> vec4<f32> {
    return scene_texture_sample_level(texture_index, uv, 0.0);
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    var texel = vec4<f32>(1.0);
    if in.texture != NO_TEXTURE {
        texel = sample_sprite_texture(in.texture, in.uv);
    }
    let c = texel * in.color;
    if c.a < 0.001 {
        discard;
    }
    return c;
}

// The canvas lit mask pass's fragment (`SpriteBatchPass::scene_lit_mask`): the
// sprite's class where `fs_main` draws it, with the same coverage, so a blended
// edge is lit in proportion (`canvas_mask.wgsl`).
@fragment
fn fs_lit_mask(in: VOut) -> @location(0) vec4<f32> {
    var coverage = in.color.a;
    if in.texture != NO_TEXTURE {
        coverage *= sample_sprite_texture(in.texture, in.uv).a;
    }
    if coverage < 0.001 {
        discard;
    }
    return canvas_mask_fragment(in.canvas_class, coverage);
}

// The feedback pass's fragment (`SpriteBatchPass::scene_feedback`): the sprite is
// an overlay drawn wherever its quad covers a pixel, with no depth test, so a
// fragment of the quad is visible and needs no guard (`texture_feedback.wgsl`).
// It reads its image at level 0 (`sample_sprite_texture`), so that is the level
// it notes, which keeps the image at full detail while the sprite is on screen.
// A sprite whose tint is transparent draws nothing, as `fs_main` discards it.
@fragment
fn fs_feedback(in: VOut) {
    if in.texture != NO_TEXTURE && in.color.a >= 0.001 {
        _ = sample_sprite_texture(in.texture, in.uv);
    }
}
