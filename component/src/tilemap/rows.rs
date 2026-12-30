//! The GPU half of tilemaps: their rows and their tile sets' images.
//!
//! A tilemap derives two rows: the sprite passes' row for one quad over its
//! painted chunks, in the 2D sprites' own source buffer (so the same join,
//! cull and sort place it among them), and its cells as words in a pool the
//! sprite shader reads.

use super::*;
use crate::Sprite2DSourceRow;

use helio_component::cooked_texture::TextureUse;
use helio_component::texture_assets::{LoadedTexture, resident_slot_staged, texture_asset_id};
use pulsar_scenedb::gpu::{
    GpuMirrorHandle, SceneGpuStore, clear_derived_row, structural_content_id, write_derived_row,
};
use pulsar_scenedb::handle_ledger::{ContentAddressed, HandleId};
use pulsar_scenedb::{AssetDependency, AssetId, AssetPayload};
use pulsar_scenedb_derive::SceneStore;
use std::sync::Arc;

/// A tile set's image, as it was loaded with the set.
#[derive(Clone)]
pub struct TileImage {
    id: AssetId,
    version: u64,
    image: Arc<LoadedTexture>,
    /// The file's size in texels, which the tiles are cut from (the GPU copy
    /// may be smaller; cells are addressed by share of the image).
    pub size: [u32; 2],
}

/// The image a loaded tile set needs.
pub fn tile_set_dependencies(loaded: &AssetPayload) -> Vec<AssetId> {
    loaded
        .downcast_ref::<LoadedTileSet>()
        .filter(|loaded| !loaded.set.image.is_empty())
        .map(|loaded| texture_asset_id(&loaded.set.image))
        .into_iter()
        .collect()
}

/// The tile set to draw, from its file and its image. A set whose image does
/// not load keeps its solid tiles and draws nothing.
pub fn compose_tile_set(
    loaded: &AssetPayload,
    needs: &[AssetDependency],
) -> Result<AssetPayload, String> {
    let loaded = loaded
        .downcast_ref::<LoadedTileSet>()
        .ok_or("not a tile set")?;
    let image = needs.first().and_then(|need| {
        let image = need.payload::<LoadedTexture>()?;
        image.prepare(TextureUse::Color).ok()?;
        let (width, height) = image::image_dimensions(image.source()).ok()?;
        Some(TileImage {
            id: need.id,
            version: need.version,
            image,
            size: [width, height],
        })
    });
    if image.is_none() {
        tracing::warn!("the tile set image '{}' did not load", loaded.set.image);
    }
    Ok(Arc::new(LoadedTileSet {
        set: loaded.set.clone(),
        image,
    }))
}

/// The words of a tilemap's cells, as `sprite_scene.wgsl` reads them: a header
/// of eight, a table of one word per chunk of the painted box (the chunk's
/// offset from the start, or zero), then each chunk's cells two to a word.
pub fn tile_words(map: &TileMap, set: &TileSet, image: [u32; 2]) -> Vec<u32> {
    let Some((min, max)) = map.chunk_bounds() else {
        return Vec::new();
    };
    let (wide, high) = ((max.0 - min.0 + 1) as usize, (max.1 - min.1 + 1) as usize);
    let [columns, rows] = set.grid(image);
    let pack = |low: u32, high: u32| (low & 0xFFFF) | (high.min(0xFFFF) << 16);
    let table = helio_pass_sprite_batch::TILEMAP_HEADER_WORDS;
    let mut words = vec![0u32; table + wide * high];
    words[0] = wide as u32;
    words[1] = high as u32;
    words[2] = columns;
    words[3] = columns * rows;
    words[4] = pack(set.tile_width, set.tile_height);
    words[5] = pack(set.margin, set.spacing);
    words[6] = pack(image[0], image[1]);
    for y in 0..high {
        for x in 0..wide {
            let Some(cells) = map.chunk(min.0 + x as i32, min.1 + y as i32) else {
                continue;
            };
            words[table + y * wide + x] = words.len() as u32;
            words.extend(
                cells
                    .chunks_exact(2)
                    .map(|pair| u32::from(pair[0]) | (u32::from(pair[1]) << 16)),
            );
        }
    }
    words
}

/// Names a tilemap's words by their content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileWordsKey(HandleId);

impl ContentAddressed for TileWordsKey {
    fn content_id(&self) -> HandleId {
        self.0
    }
}

/// A tilemap's cells in the sprite passes' pool
/// (`helio_pass_sprite_batch::TILEMAP_TILES`).
#[derive(SceneStore)]
pub struct TilemapWordsRow {
    pub key: TileWordsKey,
    #[gpu(buffer = "tilemap2d_tiles", mirror = Once, content_id = "key", patch)]
    pub words: Vec<u32>,
}

impl TilemapWordsRow {
    fn new(words: Vec<u32>) -> Self {
        let key = if words.is_empty() {
            TileWordsKey::default()
        } else {
            TileWordsKey(structural_content_id(&words))
        };
        Self { key, words }
    }
}

impl Tilemap2DComponent {
    /// The sprite passes' row for an owner at the 2D origin: one quad over the
    /// painted chunks, the tile set image at `texture_slot`. Zero while there
    /// is nothing to draw.
    pub fn to_row(&self, texture_slot: u32) -> helio_pass_sprite_batch::SpriteRow {
        let Some((min, max)) = self.local_rect().filter(|_| self.enabled) else {
            return bytemuck::Zeroable::zeroed();
        };
        if texture_slot == u32::MAX {
            return bytemuck::Zeroable::zeroed();
        }
        let size = [max[0] - min[0], max[1] - min[1]];
        let centre = [min[0] + size[0] * 0.5, min[1] + size[1] * 0.5];
        helio_pass_sprite_batch::SpriteRow::from(
            helio_pass_sprite_batch::SpriteInstance::new([0.0, 0.0], size)
                .with_depth(self.sort_key())
                .with_pivot_offset(centre)
                .with_color(self.tint)
                .with_camera_follow(1.0 - self.parallax)
                .with_atlas_layer(texture_slot)
                .with_canvas_class(helio_frame_api::canvas::class_word(
                    self.unlit,
                    self.light_layer.max(0) as u32,
                ))
                .as_tilemap(),
        )
    }
}

fn tilemap_dispatch(mirror: &GpuMirrorHandle, row: u32, data: *const (), is_new_insert: bool) {
    // SAFETY: SceneDB reaches this only through `Tilemap2DComponent`'s own
    // `ComponentId`, with a pointer to a live value.
    let tilemap = unsafe { &*(data as *const Tilemap2DComponent) };
    let mut slot = u32::MAX;
    let mut words = Vec::new();
    if tilemap.enabled
        && let Some(loaded) = tilemap.loaded.for_path(&tilemap.tile_set)
        && let Some(image) = &loaded.image
    {
        match resident_slot_staged(
            image.id,
            image.version,
            &image.image,
            TextureUse::Color,
            mirror,
        ) {
            Ok(held) => {
                slot = held;
                words = tile_words(&tilemap.map, &loaded.set, image.size);
            }
            Err(error) => tracing::warn!("a tile set image: {error}"),
        }
    }
    let source: Sprite2DSourceRow =
        bytemuck::pod_read_unaligned(bytemuck::bytes_of(&tilemap.to_row(slot)));
    write_derived_row(mirror, row, &source, is_new_insert);
    write_derived_row(mirror, row, &TilemapWordsRow::new(words), is_new_insert);
}

fn tilemap_clear(mirror: &GpuMirrorHandle, row: u32) {
    clear_derived_row::<Sprite2DSourceRow>(mirror, row);
    clear_derived_row::<TilemapWordsRow>(mirror, row);
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::gpu::GpuMirrorRegistration {
        component_id: pulsar_scenedb::component_id::<Tilemap2DComponent>,
        dispatch: tilemap_dispatch,
    }
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::gpu::GpuClearRegistration {
        component_id: pulsar_scenedb::component_id::<Tilemap2DComponent>,
        clear: tilemap_clear,
    }
}

/// Registers the tilemaps' own column (their source rows are the sprites').
pub fn register_tilemap_columns(store: &mut SceneGpuStore, device: &Arc<wgpu::Device>) {
    TilemapWordsRow::register_gpu_columns_growable(store, 16, device);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_a_header_a_chunk_table_and_two_cells_a_word() {
        let mut map = TileMap::default();
        map.set(0, 0, cell_of(1, false, false));
        map.set(1, 0, cell_of(2, false, false));
        // A second chunk, two to the right: the one between is absent.
        map.set(2 * CHUNK, 0, cell_of(0, false, false));
        let words = tile_words(&map, &TileSet::default(), [64, 32]);
        let table = helio_pass_sprite_batch::TILEMAP_HEADER_WORDS;
        assert_eq!(&words[..4], &[3, 1, 4, 8]);
        assert_eq!(words[table + 1], 0, "no cells there");
        let first = words[table] as usize;
        assert_eq!(first, table + 3);
        assert_eq!(words[first], 2 | (3 << 16));
        assert_eq!(words[table + 2] as usize, first + CHUNK_CELLS / 2);
        assert_eq!(words.len(), first + CHUNK_CELLS);
    }

    #[test]
    fn the_quad_covers_the_painted_chunks_about_the_owner() {
        let mut tilemap = Tilemap2DComponent::default();
        tilemap.map.set(-1, 0, cell_of(0, false, false));
        let row = tilemap.to_row(3);
        assert_eq!([row.size_x, row.size_y], [32.0, 32.0]);
        assert_eq!([row.pivot_offset_x, row.pivot_offset_y], [-16.0, 16.0]);
        assert_eq!(tilemap.to_row(u32::MAX), bytemuck::Zeroable::zeroed());
    }
}
