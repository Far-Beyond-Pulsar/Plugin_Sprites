//! How a sprite holds its image and becomes the sprite pass's row.

use super::*;


impl SpriteComponent {
    /// The sprite passes' row for an owner at the 2D origin, with the image
    /// at `texture_slot` (`u32::MAX`: none): its size, the `z_index` as its
    /// sort depth, the frame's UV rectangle and the tint. The environment
    /// join writes the position and adds the owner's roll and scale. Zero
    /// while disabled.
    pub fn to_row(&self, texture_slot: u32) -> helio_pass_sprite_batch::SpriteRow {
        if !self.enabled {
            return bytemuck::Zeroable::zeroed();
        }
        let columns = self.atlas_columns.max(1);
        let rows = self.atlas_rows.max(1);
        let frame = self.atlas_frame.clamp(0, columns * rows - 1);
        let (column, row) = (frame % columns, frame / columns);
        let (du, dv) = (1.0 / columns as f32, 1.0 / rows as f32);
        helio_pass_sprite_batch::SpriteRow::from(
            helio_pass_sprite_batch::SpriteInstance::new(
                [0.0, 0.0],
                [self.width.max(0.0), self.height.max(0.0)],
            )
            .with_depth(self.z_index as f32)
            .with_uv_rect([
                column as f32 * du,
                row as f32 * dv,
                (column + 1) as f32 * du,
                (row + 1) as f32 * dv,
            ])
            .with_color(self.tint)
            .with_atlas_layer(texture_slot),
        )
    }
}

/// The world counts the image `texture` names as a reference of the sprite,
/// whatever wrote the value, and binds it when it loads.
fn collect_sprite_handles(
    value: *const (),
    out: &mut Vec<pulsar_scenedb::handle_ledger::HandleId>,
) {
    // SAFETY: SceneDB reaches this only through `SpriteComponent`'s own
    // `ComponentId`, with a pointer to a live value.
    let sprite = unsafe { &*(value as *const SpriteComponent) };
    helio_component::texture_assets::collect_texture(&sprite.texture, out);
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::handle_ledger::HandleLedgerRegistration {
        component_id: pulsar_scenedb::component_id::<SpriteComponent>,
        collect_from_value: collect_sprite_handles,
    }
}

/// How a sprite takes in its loaded (or failed) image.
pub fn bind_sprite_texture(sprite: &mut SpriteComponent, view: &pulsar_scenedb::AssetView) {
    helio_component::texture_assets::bind_texture(
        &mut sprite.image,
        &sprite.texture,
        view,
        "sprite",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_carries_the_z_index_frame_and_tint() {
        let sprite = SpriteComponent {
            tint: [1.0, 0.0, 0.0, 0.5],
            width: 32.0,
            height: 16.0,
            z_index: -3,
            atlas_columns: 4,
            atlas_rows: 2,
            atlas_frame: 5,
            ..Default::default()
        };
        let row = sprite.to_row(7);
        assert_eq!([row.size_x, row.size_y], [32.0, 16.0]);
        assert_eq!(row.depth, -3.0);
        assert_eq!(row.uv_rect, [0.25, 0.5, 0.5, 1.0]);
        assert_eq!(row.color, [1.0, 0.0, 0.0, 0.5]);
        assert_eq!(row.atlas_layer, 7);
        let off = SpriteComponent {
            enabled: false,
            ..sprite
        };
        assert_eq!(off.to_row(7), bytemuck::Zeroable::zeroed());
    }
}
