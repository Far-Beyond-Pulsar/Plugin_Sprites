//! The GPU half of the 2D sprites: their source rows and their images.

use super::*;

use pulsar_scenedb::gpu::{GpuMirrorHandle, SceneGpuStore};
use pulsar_scenedb_derive::SceneStore;

/// Where the 2D sprites' source rows live.
pub const SPRITE2D_SOURCES_BUFFER: &str = "sprite2d_sources";

impl Sprite2DComponent {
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
}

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

// The join reads rows of these sizes.
const _: () = assert!(
    size_of::<Sprite2DSourceRow>() as u64
        == helio_pass_sprite_batch::scene_rows::SPRITE_SOURCE_ROW_BYTES
);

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
        assert!(
            at(1, -512) > at(0, 511),
            "a higher layer is over every order of a lower one"
        );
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
        let off = Sprite2DComponent {
            enabled: false,
            ..sprite
        };
        assert_eq!(off.to_row(9), bytemuck::Zeroable::zeroed());
    }
}
