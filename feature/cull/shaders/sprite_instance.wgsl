// A sprite's row (`helio_pass_sprite_cull::SPRITE_INSTANCE_SNIPPET`, marker
// `sprite_instance`): `helio_pass_sprite_batch::SpriteInstance` field for
// field, 80 bytes. The batch's draw shaders, the cull and the simulation
// declare their own bindings of `array<SpriteInstance>` and take the row
// from here; none declares the row.

struct SpriteInstance {
    position: vec2<f32>,    // world-space centre
    size: vec2<f32>,        // width/height before rotation
    rotation: f32,          // radians about the centre
    depth: f32,             // back-to-front sort key (larger draws later)
    pivot_offset: vec2<f32>, // quad centre from the owner's origin (a 2D placement reads it; `uv_rect`'s 16-byte alignment)
    uv_rect: vec4<f32>,     // [u0, v0, u1, v1] within `atlas_layer`
    color: vec4<f32>,       // straight-alpha RGBA tint
    atlas_layer: u32,       // atlas layer, or the scene's texture slot
    camera_follow: f32,     // share of the 2D camera's position the sprite follows (0: fixed in the world; 1: fixed on screen)
    canvas_class: u32,      // canvas lit-mask class word (`helio_frame_api::canvas::class_word`)
    tilemap: u32,           // non-zero: a tilemap, whose cells the scene shader reads by the row's number
}
