//! Sprites' scene rows (a row join, see `helio_scene_join::RowJoin`): each
//! sprite with a size, at its owner's X and Y (2D), turned by its roll,
//! scaled by its X and Y scale; each keeps its source row (the sprite passes
//! cull every row).
use helio_scene_join::{placement::*, BufferKey, Placement, RowJoin, RowJoinKeys, RowTable};

/// A 2D sprite at its owner's X and Y, turned by its roll (`rows_sprites.wgsl`):
/// it reads the owner's transform but writes world-space 2D positions.
const SPRITE_PLACEMENT: Placement =
    Placement::new("sprites", include_str!("rows_sprites.wgsl")).reads_owner();

/// A 2D world's sprite: the same placement plus its pivot offset
/// (`rows_sprites2d.wgsl`).
const SPRITE2D_PLACEMENT: Placement =
    Placement::new("sprites2d", include_str!("rows_sprites2d.wgsl")).reads_owner();

/// `SpriteSourceRow`: the sprite passes' row (`SpriteRow`, 20 words) at
/// the 2D origin.
pub const SPRITE_SOURCE_ROW_BYTES: u64 = 20 * 4;
/// A sprite source row's width word: zero for a disabled sprite.
const SPRITE_SIZE_WORD: u32 = 2;

pub const SPRITES_KEY: BufferKey = BufferKey::of(crate::SPRITE_ROWS);
/// The 2D world's placed rows.
pub const SPRITES2D_KEY: BufferKey = BufferKey::of(crate::SPRITE2D_ROWS);
/// The 2D world's settings row, packed.
pub const WORLD2D_KEY: BufferKey = BufferKey::of(crate::WORLD2D_ROWS);

/// `World2DRow`: 8 words.
pub const WORLD2D_ROW_BYTES: u64 = 8 * 4;
/// The row's live word: zero for a disabled component.
const WORLD2D_LIVE_WORD: u32 = 4;

/// Where the sprites' source rows live: the overlay's and the 2D world's.
#[derive(Clone, Copy)]
pub struct SpriteSources {
    pub overlay: BufferKey,
    pub world: BufferKey,
    pub world_settings: BufferKey,
}

/// Sprites' row join, from the source rows of the overlay's sprites and of the
/// 2D world's: two tables, so each layer is drawn by its own pass.
pub fn scene_rows(device: &wgpu::Device, keys: RowJoinKeys, sources: SpriteSources) -> RowJoin {
    let table = |label, key, source, placement| {
        RowTable::new(label, key, source, SPRITE_SOURCE_ROW_BYTES, 20, GATE_HIDDEN)
            .placed_by(placement)
            .gated_on(SPRITE_SIZE_WORD)
    };
    RowJoin::new(
        device,
        "SpriteRows",
        keys,
        vec![
            table(
                "Sprite Rows",
                SPRITES_KEY,
                sources.overlay,
                SPRITE_PLACEMENT,
            ),
            table(
                "Sprite 2D Rows",
                SPRITES2D_KEY,
                sources.world,
                SPRITE2D_PLACEMENT,
            ),
            // Level-wide: the one live settings row is packed into row 0.
            RowTable::new(
                "World 2D Settings",
                WORLD2D_KEY,
                sources.world_settings,
                WORLD2D_ROW_BYTES,
                8,
                GATE_HIDDEN,
            )
            .gated_on(WORLD2D_LIVE_WORD)
            .packed(1),
        ],
    )
}
