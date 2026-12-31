//! A sprite of a 2D world (`.level2d`): the 2D counterpart of
//! [`SpriteComponent`](crate::SpriteComponent).
//!
//! A [`SpriteComponent`](crate::SpriteComponent) is drawn over a 3D scene, in
//! a screen space of its own that the 3D camera does not move. A
//! `Sprite2DComponent` lives in the 2D world: it is drawn through the frame's
//! orthographic camera (pan and zoom move it), in world units (X right, Y up;
//! the units 2D physics measures in), and sorted by its layer and order. A new
//! sprite is one unit square, the size of a new 2D collider.
//!
//! The owner's transform places it: X and Y position, roll rotation, X and Y
//! scale. Z does not apply; draw order is `sorting_layer` then
//! `order_in_layer` ([`Sprite2DComponent::sort_key`]).
//!
//! Its row is the sprite passes' row (the same ABI as the overlay's), in the
//! 2D world's own buffer (`sprite2d_sources`, joined into
//! `sprite2d_instances`), so the 3D overlay and the 2D world never share rows.

#[cfg(feature = "gpu")]
mod rows;
#[cfg(feature = "gpu")]
pub use rows::*;

use engine_class_derive::{engine_class, world_component};

/// The class name scripts and level files use.
pub const SPRITE2D_CLASS_NAME: &str = "Sprite2DComponent";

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
    #[property(min = 0.0, max = 16384.0, step = 0.1, category = "Sprite 2D")]
    pub width: f32,
    /// Height in world units, before the owner's Y scale.
    #[property(min = 0.0, max = 16384.0, step = 0.1, category = "Sprite 2D")]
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
            width: 1.0,
            height: 1.0,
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

/// The box around `object`'s enabled 2D sprites and tilemaps in its local
/// space, which the viewport picks, frames and box-selects by: each sprite's
/// quad (its size about its pivot), each tilemap's painted chunks, and a thin
/// slab in Z, so a ray along the 2D view's axis meets it. `None` without one.
pub fn sprite2d_local_bounds(
    world: &pulsar_scenedb::World,
    object: pulsar_scenedb::Entity,
) -> Option<(glam::Vec3, glam::Vec3)> {
    use pulsar_world_registry::pulsar_scene_model::attachments::enabled_components_of;
    let sprites = enabled_components_of::<Sprite2DComponent>(world, object)
        .into_iter()
        .filter_map(|(_, sprite)| {
            let [cx, cy] = sprite.pivot_offset();
            let (hx, hy) = (sprite.width.max(0.0) * 0.5, sprite.height.max(0.0) * 0.5);
            (hx > 0.0 && hy > 0.0).then_some(([cx - hx, cy - hy], [cx + hx, cy + hy]))
        });
    let tilemaps = enabled_components_of::<crate::Tilemap2DComponent>(world, object)
        .into_iter()
        .filter_map(|(_, tilemap)| tilemap.local_rect());
    sprites.chain(tilemaps).fold(None, |held, (min, max)| {
        let (min, max) = (
            glam::Vec3::new(min[0], min[1], -SLAB),
            glam::Vec3::new(max[0], max[1], SLAB),
        );
        Some(match held {
            Some((lo, hi)) => (min.min(lo), max.max(hi)),
            None => (min, max),
        })
    })
}

/// Half the thickness of a 2D object's pick box in Z, world units.
const SLAB: f32 = 0.05;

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
