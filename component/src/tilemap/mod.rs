//! A tilemap of a 2D world: a grid of tiles from one tile set, painted in the
//! level editor.
//!
//! The owner's transform places it like a sprite: X and Y position, roll and X
//! and Y scale. Cell `(0, 0)` has its lower left corner at the owner's origin.
//! A tilemap sorts among sprites by `sorting_layer` and `order_in_layer`, and
//! is lit, streamed, picked and outlined as they are.
//!
//! It is drawn by the sprite passes as one instance: a quad over its painted
//! chunks whose fragment shader reads the cell under each pixel
//! (`helio_pass_sprite_batch`, `sprite_scene.wgsl`). The cost of drawing it
//! follows the pixels it covers, not the number of cells, and an edit uploads
//! only the blocks it changed.

pub mod map;
pub mod tileset;

#[cfg(feature = "gpu")]
mod rows;
#[cfg(feature = "gpu")]
pub use rows::*;

pub use map::*;
pub use tileset::*;

use engine_class_derive::{engine_class, world_component};

use crate::ORDERS_PER_LAYER;

/// The class name scripts and level files use.
pub const TILEMAP2D_CLASS_NAME: &str = "Tilemap2DComponent";

#[engine_class(category = "Rendering", clone, debug, serialize, deserialize)]
#[category("Tilemap", category_color = "#A78BFA")]
#[category("Sort", category_color = "#C4B5FD")]
#[category("Lighting", category_color = "#F4C542")]
#[serde(default)]
pub struct Tilemap2DComponent {
    #[property(category = "Tilemap")]
    pub enabled: bool,
    /// The tiles the cells are painted with (a `.tileset` file).
    #[property(category = "Tilemap")]
    pub tile_set: TileSetPath,
    /// A cell's size in world units.
    #[property(category = "Tilemap")]
    pub cell_size: [f32; 2],
    /// Straight-alpha tint, multiplied with the tiles.
    #[property(category = "Tilemap")]
    pub tint: [f32; 4],
    /// The sorting layer: a higher layer draws over every lower one.
    #[property(min = -16000, max = 16000, category = "Sort")]
    pub sorting_layer: i32,
    /// Draw order inside the layer, among tilemaps and sprites alike.
    #[property(min = -512, max = 511, category = "Sort")]
    pub order_in_layer: i32,
    /// How far the map moves with the camera, as a sprite's `parallax`.
    #[property(min = -2.0, max = 2.0, step = 0.01, category = "Sort")]
    pub parallax: f32,
    /// Draw at full brightness, as a sprite's `unlit`.
    #[property(category = "Lighting")]
    pub unlit: bool,
    /// The light layer (0, 1 or 2), as a sprite's `light_layer`.
    #[property(min = 0, max = 2, category = "Lighting")]
    pub light_layer: i32,
    /// The painted cells.
    pub map: TileMap,
    /// The tile set `tile_set` names, as the world loaded it. Never authored.
    #[serde(skip)]
    pub loaded: BoundTileSet,
}

impl Default for Tilemap2DComponent {
    fn default() -> Self {
        Self {
            enabled: true,
            tile_set: Default::default(),
            cell_size: [1.0, 1.0],
            tint: [1.0, 1.0, 1.0, 1.0],
            sorting_layer: 0,
            order_in_layer: 0,
            parallax: 1.0,
            unlit: false,
            light_layer: 0,
            map: Default::default(),
            loaded: Default::default(),
        }
    }
}

impl Tilemap2DComponent {
    /// The back-to-front sort key, on the sprites' scale.
    pub fn sort_key(&self) -> f32 {
        let half = ORDERS_PER_LAYER / 2;
        let order = self.order_in_layer.clamp(-half, half - 1);
        (self.sorting_layer.clamp(-16_000, 16_000) * ORDERS_PER_LAYER + order) as f32
    }

    /// The cell size, never negative or not a number.
    pub fn cell(&self) -> [f32; 2] {
        self.cell_size
            .map(|size| if size.is_finite() { size.max(0.0) } else { 0.0 })
    }

    /// The cell a point of the owner's local space is in.
    pub fn cell_at(&self, x: f32, y: f32) -> Option<(i32, i32)> {
        let [w, h] = self.cell();
        if !(w > 0.0 && h > 0.0 && x.is_finite() && y.is_finite()) {
            return None;
        }
        Some(((x / w).floor() as i32, (y / h).floor() as i32))
    }

    /// The box of the painted chunks in the owner's local space,
    /// `([min x, min y], [max x, max y])`.
    pub fn local_rect(&self) -> Option<([f32; 2], [f32; 2])> {
        let [w, h] = self.cell();
        let (min, max) = self.map.chunk_bounds()?;
        if !(w > 0.0 && h > 0.0) {
            return None;
        }
        let at = |chunk: i32, size: f32| (chunk * CHUNK) as f32 * size;
        Some((
            [at(min.0, w), at(min.1, h)],
            [at(max.0 + 1, w), at(max.1 + 1, h)],
        ))
    }

    /// The cells that hold a solid tile; `None` while the tile set is not
    /// loaded.
    pub fn solid_cells(&self) -> Option<Vec<[i32; 2]>> {
        let loaded = self.loaded.for_path(&self.tile_set)?;
        Some(
            self.map
                .cells()
                .filter(|&(_, _, cell)| {
                    tile_of(cell).is_some_and(|tile| loaded.set.solid.contains(&tile))
                })
                .map(|(x, y, _)| [x, y])
                .collect(),
        )
    }

    /// Changes whenever [`Self::solid_cells`] may answer differently.
    pub fn solid_revision(&self) -> [u64; 2] {
        [self.map.revision(), self.loaded.version()]
    }
}

#[world_component]
impl Tilemap2DComponent {}

/// The tilemap of `owner` that a collider takes its cells from: the first
/// enabled one.
fn owner_tilemap(
    world: &pulsar_scenedb::World,
    owner: pulsar_scenedb::Entity,
) -> Option<&Tilemap2DComponent> {
    use pulsar_world_registry::pulsar_scene_model::attachments::enabled_components_of;
    enabled_components_of::<Tilemap2DComponent>(world, owner)
        .into_iter()
        .map(|(_, tilemap)| tilemap)
        .find(|tilemap| tilemap.enabled)
}

/// The owner's X and Y scale, by which its cells are drawn.
fn owner_scale(world: &pulsar_scenedb::World, owner: pulsar_scenedb::Entity) -> [f32; 2] {
    world
        .get::<pulsar_world_registry::pulsar_scene_model::Transform>(owner)
        .map(|transform| transform.load().scale)
        .map_or([1.0, 1.0], |scale| [scale[0] as f32, scale[1] as f32])
}

/// Changes whenever [`owner_solid_cells`] may answer differently; `None` for an
/// object without a tilemap.
pub fn owner_solid_revision(
    world: &pulsar_scenedb::World,
    owner: pulsar_scenedb::Entity,
) -> Option<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let tilemap = owner_tilemap(world, owner)?;
    let mut hash = DefaultHasher::new();
    tilemap.solid_revision().hash(&mut hash);
    tilemap.cell().map(f32::to_bits).hash(&mut hash);
    owner_scale(world, owner).map(f32::to_bits).hash(&mut hash);
    Some(hash.finish())
}

/// The solid cells of the owner's tilemap with the size they are drawn at. A
/// negative scale mirrors the cells, so their indices are mirrored with it.
pub fn owner_solid_cells(
    world: &pulsar_scenedb::World,
    owner: pulsar_scenedb::Entity,
) -> Option<([f32; 2], Vec<[i32; 2]>)> {
    let tilemap = owner_tilemap(world, owner)?;
    let scale = owner_scale(world, owner);
    let size = tilemap.cell();
    let size = [size[0] * scale[0].abs(), size[1] * scale[1].abs()];
    if !size.iter().all(|s| s.is_finite() && *s > 0.0) {
        return Some(([1.0, 1.0], Vec::new()));
    }
    let mut cells = tilemap.solid_cells()?;
    for (axis, scale) in scale.into_iter().enumerate() {
        if scale < 0.0 {
            cells
                .iter_mut()
                .for_each(|cell| cell[axis] = -1 - cell[axis]);
        }
    }
    Some((size, cells))
}

/// The world counts the tile set `tile_set` names as a reference of the
/// tilemap, whatever wrote the value, and binds it when it loads.
fn collect_tilemap_handles(
    value: *const (),
    out: &mut Vec<pulsar_scenedb::handle_ledger::HandleId>,
) {
    // SAFETY: SceneDB reaches this only through `Tilemap2DComponent`'s own
    // `ComponentId`, with a pointer to a live value.
    let tilemap = unsafe { &*(value as *const Tilemap2DComponent) };
    out.push(tile_set_asset_id(&tilemap.tile_set).handle());
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::handle_ledger::HandleLedgerRegistration {
        component_id: pulsar_scenedb::component_id::<Tilemap2DComponent>,
        collect_from_value: collect_tilemap_handles,
    }
}

/// Registers how a tilemap takes in its loaded tile set.
pub fn register_tile_set_binding() {
    pulsar_scenedb::register_binding::<Tilemap2DComponent>(
        TILE_SET_ASSET_KIND,
        |tilemap: &mut Tilemap2DComponent, view: &pulsar_scenedb::AssetView| {
            let path = tilemap.tile_set.clone();
            tilemap.loaded.bind(&path, view);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_found_from_points_and_the_rect_covers_their_chunks() {
        let mut tilemap = Tilemap2DComponent {
            cell_size: [2.0, 1.0],
            ..Default::default()
        };
        assert_eq!(tilemap.cell_at(-0.1, 0.5), Some((-1, 0)));
        assert_eq!(tilemap.local_rect(), None);
        tilemap.map.set(0, 0, cell_of(0, false, false));
        assert_eq!(tilemap.local_rect(), Some(([0.0, 0.0], [64.0, 32.0])));
    }

    #[test]
    fn a_saved_component_keeps_its_cells() {
        let mut tilemap = Tilemap2DComponent::default();
        tilemap.tile_set = "tiles/cave.tileset".into();
        tilemap.map.set(-5, 9, cell_of(2, true, false));
        let value = serde_json::to_value(&tilemap).unwrap();
        let read: Tilemap2DComponent = serde_json::from_value(value).unwrap();
        assert_eq!(read.map, tilemap.map);
        assert_eq!(read.tile_set, tilemap.tile_set);
    }
}
