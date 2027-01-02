//! Sprites' scene rows (a row join, see `helio_scene_join::RowJoin`): each
//! sprite with a size, at its owner's X and Y (2D), turned by its roll,
//! scaled by its X and Y scale; each keeps its source row (the sprite passes
//! cull every row).
use helio_frame_api::canvas::{LAYER_USERS, MASK_USERS};
use helio_scene_join::{placement::*, BufferKey, Placement, RowJoin, RowJoinKeys, RowTable};

/// A 2D sprite at its owner's X and Y, turned by its roll (`rows_sprites.wgsl`):
/// it reads the owner's transform but writes world-space 2D positions.
const SPRITE_PLACEMENT: Placement =
    Placement::new("sprites", include_str!("rows_sprites.wgsl")).reads_owner();

/// A 2D world's sprite: the same placement plus its pivot offset
/// (`rows_sprites2d.wgsl`).
const SPRITE2D_PLACEMENT: Placement =
    Placement::new("sprites2d", include_str!("rows_sprites2d.wgsl")).from_owner();

/// `SpriteSourceRow`: the sprite passes' row (`SpriteRow`) at
/// the 2D origin.
pub const SPRITE_SOURCE_ROW_BYTES: u64 = size_of::<crate::SpriteRow>() as u64;
/// A sprite source row's width word: zero for a disabled sprite.
const SPRITE_SIZE_WORD: u32 = 2;

pub const SPRITES_KEY: BufferKey = BufferKey::of(crate::SPRITE_ROWS);
/// The 2D world's placed rows.
pub const SPRITES2D_KEY: BufferKey = BufferKey::of(crate::SPRITE2D_ROWS);
/// The 2D world's settings row, packed.
pub const WORLD2D_KEY: BufferKey = BufferKey::of(crate::WORLD2D_ROWS);

/// `World2DRow`.
pub const WORLD2D_ROW_BYTES: u64 = size_of::<crate::World2DRow>() as u64;
/// The row's live word: zero for a disabled component.
const WORLD2D_LIVE_WORD: u32 = 4;

/// A sprite source row's canvas class word (`SpriteRow::canvas_class`).
pub const SPRITE_CLASS_WORD: u32 = 18;

fn class_table(label: &'static str, key: &'static str, source: BufferKey, bits: u32) -> RowTable {
    RowTable::new(
        label,
        BufferKey::of(key),
        source,
        SPRITE_SOURCE_ROW_BYTES,
        1,
        GATE_HIDDEN,
    )
    .slice(SPRITE_CLASS_WORD, 1)
    .gated_on_bits(SPRITE_CLASS_WORD, bits)
    .packed(1)
}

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
        RowTable::new(
            label,
            key,
            source,
            SPRITE_SOURCE_ROW_BYTES,
            (size_of::<crate::SpriteRow>() / 4) as u32,
            GATE_HIDDEN,
        )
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
            // Whether anything on the world needs the canvas lit mask, and
            // which light layers past the first it uses
            // (`helio_frame_api::canvas`): one row, the class word of a
            // sprite that has one, gated on the word (or its layer's bit).
            class_table(
                "Canvas Mask Users",
                MASK_USERS.name(),
                sources.world,
                u32::MAX,
            ),
            class_table(
                "Canvas Layer 1 Users",
                LAYER_USERS[0].name(),
                sources.world,
                2,
            ),
            class_table(
                "Canvas Layer 2 Users",
                LAYER_USERS[1].name(),
                sources.world,
                4,
            ),
            // Level-wide: the one live settings row is packed into row 0.
            RowTable::new(
                "World 2D Settings",
                WORLD2D_KEY,
                sources.world_settings,
                WORLD2D_ROW_BYTES,
                (WORLD2D_ROW_BYTES / 4) as u32,
                GATE_HIDDEN,
            )
            .gated_on(WORLD2D_LIVE_WORD)
            .packed(1),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The placement hooks compile and validate with the join they are
    /// appended to (no GPU needed).
    #[test]
    fn the_placement_shaders_validate_with_the_join() {
        for placement in [None, Some(&SPRITE_PLACEMENT), Some(&SPRITE2D_PLACEMENT)] {
            let source = helio_scene_join::placement_source(placement);
            let module = naga::front::wgsl::parse_str(&source).expect("parse");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("validate");
        }
    }

    /// The 2D world is framed by the frame camera, which is relative to the
    /// frame's origin, so its rows are too, and are placed again when the
    /// origin moves. The overlay's framing is fixed on the screen.
    #[test]
    fn the_2d_world_is_placed_relative_to_the_frame_origin() {
        const { assert!(SPRITE2D_PLACEMENT.follows_origin) };
        const { assert!(!SPRITE_PLACEMENT.follows_origin) };
    }
}
