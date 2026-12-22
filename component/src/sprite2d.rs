//! A sprite of a 2D world (`.level2d`): the 2D counterpart of
//! [`SpriteComponent`](crate::SpriteComponent).
//!
//! A [`SpriteComponent`](crate::SpriteComponent) is drawn over a 3D scene, in
//! a screen space of its own that the 3D camera does not move. A
//! `Sprite2DComponent` lives in the 2D world: it is drawn through the frame's
//! orthographic camera (pan and zoom move it), in world units (1 unit is 1
//! pixel at zoom 1, X right, Y up), and sorted by its layer and order.
//!
//! The owner's transform places it: X and Y position, roll rotation, X and Y
//! scale. Z does not apply; draw order is `sorting_layer` then
//! `order_in_layer` ([`Sprite2DComponent::sort_key`]).
//!
//! Its row is the sprite passes' row (the same ABI as the overlay's), in the
//! 2D world's own buffer (`sprite2d_sources`, joined into
//! `sprite2d_instances`), so the 3D overlay and the 2D world never share rows.

use engine_class_derive::{engine_class, world_component};
use pulsar_scenedb::gpu::{GpuMirrorHandle, SceneGpuStore};
use pulsar_scenedb_derive::SceneStore;

/// The class name scripts and level files use.
pub const SPRITE2D_CLASS_NAME: &str = "Sprite2DComponent";

/// Where the 2D sprites' source rows live.
pub const SPRITE2D_SOURCES_BUFFER: &str = "sprite2d_sources";

/// Layers span this many orders each in the sort key; `order_in_layer` is
/// clamped to half of it on either side. An `f32` holds the key exactly up to
/// 2^24, so layers run over +-16 000.
pub const ORDERS_PER_LAYER: i32 = 1024;

#[engine_class(category = "Rendering", clone, debug, serialize, deserialize)]
#[category("Sprite 2D", category_color = "#A78BFA")]
#[category("Sort", category_color = "#C4B5FD")]
#[category("Sheet", category_color = "#DDD6FE")]
#[category("Lighting", category_color = "#F4C542")]
#[serde(default)]
pub struct Sprite2DComponent {
    #[property(category = "Sprite 2D")]
    pub enabled: bool,
    /// Image to draw (project-relative path). Empty: the tint alone.
    #[property(category = "Sprite 2D")]
    pub texture: helio_component::asset_paths::TexturePath,
    /// Hold the image compressed in video memory.
    #[property(category = "Sprite 2D")]
    pub texture_compressed: bool,
    /// The largest side, in texels, the GPU holds the image at; 0 for no limit.
    #[property(min = 0, max = 16384, category = "Sprite 2D")]
    pub texture_max_size: i32,
    /// Straight-alpha tint, multiplied with the image (or drawn alone).
    #[property(category = "Sprite 2D")]
    pub tint: [f32; 4],
    /// Width in world units, before the owner's X scale.
    #[property(min = 0.0, max = 16384.0, step = 1.0, category = "Sprite 2D")]
    pub width: f32,
    /// Height in world units, before the owner's Y scale.
    #[property(min = 0.0, max = 16384.0, step = 1.0, category = "Sprite 2D")]
    pub height: f32,
    /// The point of the image the owner's position names, as a fraction of its
    /// width and height from the lower left: `[0.5, 0.5]` is the centre,
    /// `[0.5, 0.0]` the bottom middle (a character's feet).
    #[property(category = "Sprite 2D")]
    pub pivot: [f32; 2],
    /// Mirror the image left to right.
    #[property(category = "Sprite 2D")]
    pub flip_x: bool,
    /// Mirror the image top to bottom.
    #[property(category = "Sprite 2D")]
    pub flip_y: bool,
    /// The sorting layer: a higher layer draws over every lower one.
    #[property(min = -16000, max = 16000, category = "Sort")]
    pub sorting_layer: i32,
    /// Draw order inside the layer: higher draws over lower.
    #[property(min = -512, max = 511, category = "Sort")]
    pub order_in_layer: i32,
    /// Draw at full brightness: the 2D lights and their ambient leave the
    /// sprite as it is. Where its edge blends over another sprite, the share
    /// of the pixel it covers is unlit.
    #[property(category = "Lighting")]
    pub unlit: bool,
    /// Which of the light layers (0, 1 or 2) the sprite is on: a light lights
    /// it only if it lights that layer. Apart from `sorting_layer`, which
    /// orders drawing. Every occluder still shadows every layer.
    #[property(min = 0, max = 2, category = "Lighting")]
    pub light_layer: i32,
    /// How far the sprite moves with the camera, as a share of the world:
    /// `1` is an ordinary sprite, `0` stays fixed on the screen (a sky), and
    /// between them a layer slides less than what is in front of it (a distant
    /// wall), which is what gives a scene depth when the camera pans.
    #[property(min = -2.0, max = 2.0, step = 0.01, category = "Sort")]
    pub parallax: f32,
    /// Frames across the image, for a sprite sheet (1: the whole image).
    #[property(min = 1, max = 256, category = "Sheet")]
    pub atlas_columns: i32,
    /// Frames down the image, for a sprite sheet (1: the whole image).
    #[property(min = 1, max = 256, category = "Sheet")]
    pub atlas_rows: i32,
    /// The sheet frame to show, row by row from the top left.
    #[property(min = 0, max = 65535, category = "Sheet")]
    pub atlas_frame: i32,
    /// Play the sheet at this many frames a second (0: show `atlas_frame`).
    #[property(min = 0.0, max = 240.0, step = 0.5, category = "Sheet")]
    pub frames_per_second: f32,
    /// How many frames of the sheet play, from the first (0: all of them).
    #[property(min = 0, max = 65535, category = "Sheet")]
    pub frame_count: i32,
    /// Frames the playback starts ahead, so copies of one sheet do not move
    /// in step.
    #[property(min = -65535, max = 65535, category = "Sheet")]
    pub frame_offset: i32,
    /// The image `texture` names, as the world loaded it. Never authored.
    #[serde(skip)]
    pub image: helio_component::texture_assets::BoundTexture,
}

impl Default for Sprite2DComponent {
    fn default() -> Self {
        Self {
            enabled: true,
            texture: Default::default(),
            texture_compressed: true,
            texture_max_size: 0,
            tint: [1.0, 1.0, 1.0, 1.0],
            width: 64.0,
            height: 64.0,
            pivot: [0.5, 0.5],
            flip_x: false,
            flip_y: false,
            sorting_layer: 0,
            order_in_layer: 0,
            parallax: 1.0,
            unlit: false,
            light_layer: 0,
            atlas_columns: 1,
            atlas_rows: 1,
            atlas_frame: 0,
            frames_per_second: 0.0,
            frame_count: 0,
            frame_offset: 0,
            image: Default::default(),
        }
    }
}

impl Sprite2DComponent {
    /// How this component wants its images held.
    pub fn texture_options(&self) -> helio_component::texture_options::TextureOptions {
        helio_component::texture_options::TextureOptions::new(
            self.texture_compressed,
            self.texture_max_size,
        )
    }

    /// The back-to-front sort key: the layer, then the order inside it.
    pub fn sort_key(&self) -> f32 {
        let half = ORDERS_PER_LAYER / 2;
        let order = self.order_in_layer.clamp(-half, half - 1);
        (self.sorting_layer.clamp(-16_000, 16_000) * ORDERS_PER_LAYER + order) as f32
    }

    /// The sprite passes' row for an owner at the 2D origin, the image at
    /// `texture_slot` (`u32::MAX`: none): size, sort key, the frame's UV
    /// rectangle (mirrored by the flips), the tint, and the pivot as the
    /// offset of the quad's centre from the owner ([`Self::pivot_offset`]).
    /// Zero while disabled.
    pub fn to_row(&self, texture_slot: u32) -> helio_pass_sprite_batch::SpriteRow {
        if !self.enabled {
            return bytemuck::Zeroable::zeroed();
        }
        let columns = self.atlas_columns.max(1);
        let rows = self.atlas_rows.max(1);
        let frame = self.atlas_frame.clamp(0, columns * rows - 1);
        let (column, row) = (frame % columns, frame / columns);
        let (du, dv) = (1.0 / columns as f32, 1.0 / rows as f32);
        let (mut u0, mut u1) = (column as f32 * du, (column + 1) as f32 * du);
        let (mut v0, mut v1) = (row as f32 * dv, (row + 1) as f32 * dv);
        if self.flip_x {
            std::mem::swap(&mut u0, &mut u1);
        }
        if self.flip_y {
            std::mem::swap(&mut v0, &mut v1);
        }
        helio_pass_sprite_batch::SpriteRow::from(
            helio_pass_sprite_batch::SpriteInstance::new(
                [0.0, 0.0],
                [self.width.max(0.0), self.height.max(0.0)],
            )
            .with_depth(self.sort_key())
            .with_pivot_offset(self.pivot_offset())
            .with_uv_rect([u0, v0, u1, v1])
            .with_color(self.tint)
            .with_camera_follow(1.0 - self.parallax)
            .with_atlas_layer(texture_slot)
            .with_canvas_class(self.canvas_class()),
        )
    }

    /// How the 2D lighting treats the sprite
    /// ([`helio_frame_api::canvas::class_word`]).
    pub fn canvas_class(&self) -> u32 {
        helio_frame_api::canvas::class_word(self.unlit, self.light_layer.max(0) as u32)
    }

    /// Where the quad's centre lies from the owner's origin, before the
    /// owner's scale and roll: the pivot moved to the origin.
    pub fn pivot_offset(&self) -> [f32; 2] {
        [
            (0.5 - self.pivot[0]) * self.width.max(0.0),
            (0.5 - self.pivot[1]) * self.height.max(0.0),
        ]
    }
}

#[world_component]
impl Sprite2DComponent {}

/// The box around `object`'s enabled 2D sprites in its local space, which the
/// viewport picks, frames and box-selects by: each sprite's quad (its size
/// about its pivot) and a thin slab in Z, so a ray along the 2D view's axis
/// meets it. `None` without a sprite.
pub fn sprite2d_local_bounds(
    world: &pulsar_scenedb::World,
    object: pulsar_scenedb::Entity,
) -> Option<(glam::Vec3, glam::Vec3)> {
    use pulsar_world_registry::pulsar_scene_model::attachments::enabled_components_of;
    let mut local: Option<(glam::Vec3, glam::Vec3)> = None;
    for (_, sprite) in enabled_components_of::<Sprite2DComponent>(world, object) {
        let [cx, cy] = sprite.pivot_offset();
        let (hx, hy) = (sprite.width.max(0.0) * 0.5, sprite.height.max(0.0) * 0.5);
        if !(hx > 0.0 && hy > 0.0) {
            continue;
        }
        let (min, max) = (
            glam::Vec3::new(cx - hx, cy - hy, -SLAB),
            glam::Vec3::new(cx + hx, cy + hy, SLAB),
        );
        local = Some(match local {
            Some((lo, hi)) => (lo.min(min), hi.max(max)),
            None => (min, max),
        });
    }
    local
}

/// Half the thickness of a 2D object's pick box in Z, world units.
const SLAB: f32 = 0.05;

/// A 2D sprite's source row: the sprite passes' row (bit for bit) at the 2D
/// origin, in the 2D world's own buffer. Its image is registered in the
/// scene's texture store as the row is derived (its slot in `atlas_layer`).
/// A disabled sprite's row is zero, which the join skips.
#[derive(SceneStore, bytemuck::Pod, bytemuck::Zeroable, Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[gpu(layout = packed, buffer = "sprite2d_sources")]
pub struct Sprite2DSourceRow {
    /// Position, size, rotation, depth, pivot offset, UV rectangle and tint.
    #[gpu]
    pub sprite: [f32; 16],
    /// The image's texture store slot and padding.
    #[gpu]
    pub texture: [u32; 4],
}

impl Sprite2DSourceRow {
    pub fn of(sprite: &Sprite2DComponent, texture_slot: u32) -> Self {
        bytemuck::pod_read_unaligned(bytemuck::bytes_of(&sprite.to_row(texture_slot)))
    }
}

fn sprite2d_dispatch(mirror: &GpuMirrorHandle, row: u32, data: *const (), is_new_insert: bool) {
    // SAFETY: SceneDB reaches this only through `Sprite2DComponent`'s own
    // `ComponentId`, with a pointer to a live value.
    let sprite = unsafe { &*(data as *const Sprite2DComponent) };
    let slot = if sprite.enabled {
        helio_component::texture_assets::texture_slot(
            &sprite.image,
            &sprite.texture,
            sprite.texture_options(),
            mirror,
            "sprite2d",
        )
    } else {
        u32::MAX
    };
    pulsar_scenedb::gpu::write_derived_row(
        mirror,
        row,
        &Sprite2DSourceRow::of(sprite, slot),
        is_new_insert,
    );
}

fn sprite2d_clear(mirror: &GpuMirrorHandle, row: u32) {
    pulsar_scenedb::gpu::clear_derived_row::<Sprite2DSourceRow>(mirror, row);
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::gpu::GpuMirrorRegistration {
        component_id: pulsar_scenedb::component_id::<Sprite2DComponent>,
        dispatch: sprite2d_dispatch,
    }
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::gpu::GpuClearRegistration {
        component_id: pulsar_scenedb::component_id::<Sprite2DComponent>,
        clear: sprite2d_clear,
    }
}

/// The world counts the image `texture` names as a reference of the sprite,
/// whatever wrote the value, and binds it when it loads.
fn collect_sprite2d_handles(
    value: *const (),
    out: &mut Vec<pulsar_scenedb::handle_ledger::HandleId>,
) {
    // SAFETY: SceneDB reaches this only through `Sprite2DComponent`'s own
    // `ComponentId`, with a pointer to a live value.
    let sprite = unsafe { &*(value as *const Sprite2DComponent) };
    helio_component::texture_assets::collect_texture(&sprite.texture, out);
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::handle_ledger::HandleLedgerRegistration {
        component_id: pulsar_scenedb::component_id::<Sprite2DComponent>,
        collect_from_value: collect_sprite2d_handles,
    }
}

/// How a 2D sprite takes in its loaded (or failed) image.
pub fn bind_sprite2d_texture(sprite: &mut Sprite2DComponent, view: &pulsar_scenedb::AssetView) {
    helio_component::texture_assets::bind_texture(
        &mut sprite.image,
        &sprite.texture,
        view,
        "sprite2d",
    );
}

/// Registers how a 2D sprite takes in a loaded image.
pub fn register_sprite2d_texture_binding() {
    pulsar_scenedb::register_binding::<Sprite2DComponent>(
        helio_component::texture_assets::TEXTURE_ASSET_KIND,
        bind_sprite2d_texture,
    );
}

/// Registers the 2D sprites' source-row columns.
pub fn register_sprite2d_columns(store: &mut SceneGpuStore, device: &std::sync::Arc<wgpu::Device>) {
    Sprite2DSourceRow::register_gpu_columns_growable(store, 64, device);
}

/// Gives a new 2D sprite the project's texture choice (the sprites'
/// settings; a 2D sprite and an overlay sprite hold images alike).
pub fn seed_new_sprite2d(value: &mut dyn std::any::Any) {
    if let Some(component) = value.downcast_mut::<Sprite2DComponent>() {
        let options = helio_component::texture_options::TextureOptions::from_project(
            crate::TEXTURE_SETTINGS_OWNER,
        );
        component.texture_compressed = options.compressed;
        component.texture_max_size = options.max_size as i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_row_is_the_pass_row() {
        assert_eq!(std::mem::size_of::<Sprite2DSourceRow>(), 20 * 4);
        assert_eq!(
            std::mem::size_of::<Sprite2DSourceRow>() as u64,
            helio_pass_sprite_batch::scene_rows::SPRITE_SOURCE_ROW_BYTES
        );
    }

    #[test]
    fn layers_sort_before_orders() {
        let at = |layer, order| {
            Sprite2DComponent {
                sorting_layer: layer,
                order_in_layer: order,
                ..Default::default()
            }
            .sort_key()
        };
        assert!(at(1, -512) > at(0, 511), "a higher layer is over every order of a lower one");
        assert!(at(0, 1) > at(0, 0));
        assert!(at(-1, 511) < at(0, -512));
    }

    /// The class word is the one the mask join and shaders read, and the
    /// default sprite's is zero (no mask is allocated for it).
    #[test]
    fn the_row_carries_the_lighting_class() {
        let default = Sprite2DComponent::default().to_row(0);
        assert_eq!(default.canvas_class, 0);
        let at = |unlit, light_layer| {
            Sprite2DComponent {
                unlit,
                light_layer,
                ..Default::default()
            }
            .to_row(0)
            .canvas_class
        };
        assert_eq!(at(true, 0), 1);
        assert_eq!(at(true, 2), 1, "unlit whatever the layer");
        assert_eq!(at(false, 1), 2);
        assert_eq!(at(false, 2), 4);
        assert_eq!(at(false, 40), 4);
        assert_eq!(at(false, -3), 0);
        let row = Sprite2DComponent {
            unlit: true,
            ..Default::default()
        }
        .to_row(0);
        let words: &[u32; 20] = bytemuck::cast_ref(&row);
        assert_eq!(
            words[helio_pass_sprite_batch::scene_rows::SPRITE_CLASS_WORD as usize],
            1,
            "where the mask-users table reads it"
        );
    }

    #[test]
    fn the_row_carries_pivot_flip_and_frame() {
        let sprite = Sprite2DComponent {
            width: 32.0,
            height: 16.0,
            pivot: [0.5, 0.0],
            flip_x: true,
            atlas_columns: 4,
            atlas_rows: 2,
            atlas_frame: 5,
            ..Default::default()
        };
        let row = sprite.to_row(9);
        assert_eq!([row.size_x, row.size_y], [32.0, 16.0]);
        // Feet at the origin: the quad's centre is half a height up.
        assert_eq!([row.pivot_offset_x, row.pivot_offset_y], [0.0, 8.0]);
        // Frame 5 of 4x2 is column 1, row 1; mirrored left to right.
        assert_eq!(row.uv_rect, [0.5, 0.5, 0.25, 1.0]);
        assert_eq!(row.atlas_layer, 9);
        let off = Sprite2DComponent { enabled: false, ..sprite };
        assert_eq!(off.to_row(9), bytemuck::Zeroable::zeroed());
    }
}
