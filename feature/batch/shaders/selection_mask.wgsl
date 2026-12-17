//!use sprite_instance
//!use scene_join_common
// ── Sprite selection mask ───────────────────────────────────────────────────
//
// The editor's selection outline (`helio_frame_api::Phase::SelectionMask`) for
// a 2D world: each sprite whose owner is selected draws its quad into the mask
// at one depth, so the outline pass finds its edge. One instance per sprite
// row, six vertices each; a row that is empty, not owned or not selected is
// moved off screen. The rows are the 2D world's placed rows
// (`sprite2d_instances`), and row `i` belongs to the owner `owners[i]` (the
// scene join keeps the source row index), so a selection change writes one row
// per object and no sprite work follows it.
//
// No parallax: the editor draws a sprite where its owner is.

struct SpriteCamera {
    view_proj: mat4x4<f32>,
    parallax: vec4<f32>,
}

@group(0) @binding(0) var<uniform> camera: SpriteCamera;
@group(0) @binding(1) var<storage, read> instances: array<SpriteInstance>;
@group(0) @binding(2) var<storage, read> owners: array<Owner>;
@group(0) @binding(3) var<storage, read> object_selected: array<u32>;
// Another participant's outline color per object (0x80RRGGBB), 0 for none.
@group(0) @binding(4) var<storage, read> object_remote_selected: array<u32>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    // Who selected it (`helio_frame_api::selection::MASK_OWNER`).
    @location(0) @interpolate(flat) value: u32,
}

/// The mask value of object `index`: 0 not selected, 1 the local selection
/// (which wins), else the remote participant's color.
fn selected_value(index: u32) -> u32 {
    if index < arrayLength(&object_selected) && object_selected[index] != 0u {
        return 1u;
    }
    if index < arrayLength(&object_remote_selected) {
        return object_remote_selected[index];
    }
    return 0u;
}

const OFF_SCREEN: vec4<f32> = vec4<f32>(2.0, 2.0, 2.0, 1.0);

fn corner(vertex: u32) -> vec2<f32> {
    switch vertex {
        case 0u: { return vec2<f32>(-0.5, -0.5); }
        case 1u: { return vec2<f32>(0.5, -0.5); }
        case 2u: { return vec2<f32>(-0.5, 0.5); }
        case 3u: { return vec2<f32>(-0.5, 0.5); }
        case 4u: { return vec2<f32>(0.5, -0.5); }
        default: { return vec2<f32>(0.5, 0.5); }
    }
}

@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) row: u32,
) -> VsOut {
    var out: VsOut;
    out.clip = OFF_SCREEN;
    out.value = 0u;
    if row >= arrayLength(&instances) || row >= arrayLength(&owners) {
        return out;
    }
    let inst = instances[row];
    if inst.size.x <= 0.0 || inst.size.y <= 0.0 {
        return out;
    }
    let owner = owners[row];
    if owner.enabled == 0u {
        return out;
    }
    let value = selected_value(owner.owner_index);
    if value == 0u {
        return out;
    }
    let c = cos(inst.rotation);
    let s = sin(inst.rotation);
    let local = corner(vertex) * inst.size;
    let rotated = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let clip = camera.view_proj * vec4<f32>(rotated + inst.position, 0.0, 1.0);
    // One depth for every selected sprite: nearer than the cleared mask
    // (reversed Z), so the outline sees them all as in front.
    out.clip = vec4<f32>(clip.xy, 0.5 * clip.w, clip.w);
    out.value = value;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) u32 {
    return in.value;
}
