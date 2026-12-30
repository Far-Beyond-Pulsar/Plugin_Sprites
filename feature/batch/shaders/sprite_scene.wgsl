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
// Tilemaps: every map's words, and each row's `(offset, length)` in them.
@group(0) @binding(5) var<storage, read> tilemap_words: array<u32>;
@group(0) @binding(6) var<storage, read> tilemap_ranges: array<vec2<u32>>;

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
    // A tilemap's row plus one; 0 for a sprite.
    @location(4) @interpolate(flat) tilemap: u32,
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
    out.tilemap = select(0u, draw_order[instance_index] + 1u, inst.tilemap != 0u);
    return out;
}

fn sample_sprite_texture(texture_index: u32, uv: vec2<f32>) -> vec4<f32> {
    return scene_texture_sample_level(texture_index, uv, 0.0);
}

// ── Tilemaps ────────────────────────────────────────────────────────────────
//
// A tilemap is one quad over its painted chunks. Its words: a header of eight
// (chunks across, chunks up, tiles across the image, tiles in it, the tile
// size `w | h << 16`, `margin | spacing << 16`, the image size `w | h << 16`,
// zero), a table of one word per chunk (its offset from the map's first word,
// or 0 for none), then each chunk's 32 x 32 cells, two to a word, rows from
// the bottom. A cell is the tile's number plus one (0: empty) with the flip
// flags in its top two bits.

const TILEMAP_HEADER: u32 = 8u;
const TILEMAP_CHUNK: u32 = 32u;

fn unpack_pair(word: u32) -> vec2<f32> {
    return vec2<f32>(f32(word & 0xffffu), f32(word >> 16u));
}

// The point of the tile set image the cell under `quad_uv` shows; `w` 0 where
// there is no tile.
fn tilemap_image_uv(row: u32, quad_uv: vec2<f32>) -> vec4<f32> {
    let none = vec4<f32>(0.0);
    if row >= arrayLength(&tilemap_ranges) {
        return none;
    }
    let range = tilemap_ranges[row];
    let base = range.x;
    if range.y < TILEMAP_HEADER {
        return none;
    }
    let chunks = vec2<u32>(tilemap_words[base], tilemap_words[base + 1u]);
    let cells = chunks * TILEMAP_CHUNK;
    // Cells count up from the lower left; the quad's `v` runs down.
    let at = vec2<f32>(quad_uv.x, 1.0 - quad_uv.y) * vec2<f32>(cells);
    let cell = min(vec2<u32>(max(at, vec2<f32>(0.0))), max(cells, vec2<u32>(1u)) - 1u);
    let chunk = cell / TILEMAP_CHUNK;
    let offset = tilemap_words[base + TILEMAP_HEADER + chunk.y * chunks.x + chunk.x];
    if offset == 0u {
        return none;
    }
    let local = cell % TILEMAP_CHUNK;
    let index = local.y * TILEMAP_CHUNK + local.x;
    let value = (tilemap_words[base + offset + index / 2u] >> (16u * (index & 1u))) & 0xffffu;
    let number = value & 0x3fffu;
    let columns = tilemap_words[base + 2u];
    if number == 0u || number > tilemap_words[base + 3u] || columns == 0u {
        return none;
    }
    let tile = number - 1u;
    // Where in the tile, `v` down as the image's.
    var inside = clamp(at - vec2<f32>(cell), vec2<f32>(0.0), vec2<f32>(1.0));
    inside.y = 1.0 - inside.y;
    if (value & 0x8000u) != 0u {
        inside.x = 1.0 - inside.x;
    }
    if (value & 0x4000u) != 0u {
        inside.y = 1.0 - inside.y;
    }
    let size = unpack_pair(tilemap_words[base + 4u]);
    let spacing = unpack_pair(tilemap_words[base + 5u]);
    let image = unpack_pair(tilemap_words[base + 6u]);
    let corner = vec2<f32>(spacing.x)
        + vec2<f32>(f32(tile % columns), f32(tile / columns)) * (size + vec2<f32>(spacing.y));
    // Half a texel in from the edges, so filtering never reads a neighbour.
    let texel = corner + clamp(inside * size, vec2<f32>(0.5), size - vec2<f32>(0.5));
    return vec4<f32>(texel / image, 0.0, 1.0);
}

// What the sprite or tilemap shows at this pixel, before the tint.
fn sprite_texel(in: VOut) -> vec4<f32> {
    var uv = in.uv;
    if in.tilemap != 0u {
        let cell = tilemap_image_uv(in.tilemap - 1u, in.uv);
        if cell.w == 0.0 {
            return vec4<f32>(0.0);
        }
        uv = cell.xy;
    }
    if in.texture == NO_TEXTURE {
        return vec4<f32>(1.0);
    }
    return sample_sprite_texture(in.texture, uv);
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let c = sprite_texel(in) * in.color;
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
    let coverage = in.color.a * sprite_texel(in).a;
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
