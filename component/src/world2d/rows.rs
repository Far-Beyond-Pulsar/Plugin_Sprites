//! The GPU half of a 2D world's settings: their row.

use super::*;

use pulsar_scenedb::gpu::{GpuMirrorHandle, SceneGpuStore};
use pulsar_scenedb_derive::SceneStore;

/// Where the settings' source rows live.
pub const WORLD2D_SOURCES_BUFFER: &str = "world2d_sources";

impl World2DComponent {
    /// The pass's row: zero while disabled, which the join skips.
    pub fn to_row(&self) -> helio_pass_sprite_batch::World2DRow {
        if !self.enabled {
            return bytemuck::Zeroable::zeroed();
        }
        helio_pass_sprite_batch::World2DRow {
            background: self.background,
            flags: [1, u32::from(self.show_grid), 0, 0],
        }
    }
}

/// The source row SceneDB derives (the pass's row, bit for bit).
#[derive(SceneStore, bytemuck::Pod, bytemuck::Zeroable, Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[gpu(layout = packed, buffer = "world2d_sources")]
pub struct World2DSourceRow {
    #[gpu]
    pub background: [f32; 4],
    #[gpu]
    pub flags: [u32; 4],
}

impl World2DSourceRow {
    pub fn of(settings: &World2DComponent) -> Self {
        bytemuck::cast(settings.to_row())
    }
}

fn world2d_dispatch(mirror: &GpuMirrorHandle, row: u32, data: *const (), is_new_insert: bool) {
    // SAFETY: SceneDB reaches this only through `World2DComponent`'s own
    // `ComponentId`, with a pointer to a live value.
    let settings = unsafe { &*(data as *const World2DComponent) };
    pulsar_scenedb::gpu::write_derived_row(
        mirror,
        row,
        &World2DSourceRow::of(settings),
        is_new_insert,
    );
}

fn world2d_clear(mirror: &GpuMirrorHandle, row: u32) {
    pulsar_scenedb::gpu::clear_derived_row::<World2DSourceRow>(mirror, row);
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::gpu::GpuMirrorRegistration {
        component_id: pulsar_scenedb::component_id::<World2DComponent>,
        dispatch: world2d_dispatch,
    }
}

pulsar_scenedb::pulsar_reflection::inventory::submit! {
    pulsar_scenedb::gpu::GpuClearRegistration {
        component_id: pulsar_scenedb::component_id::<World2DComponent>,
        clear: world2d_clear,
    }
}

/// Registers the settings' source-row columns.
pub fn register_world2d_columns(store: &mut SceneGpuStore, device: &std::sync::Arc<wgpu::Device>) {
    World2DSourceRow::register_gpu_columns_growable(store, 4, device);
}

// The join reads rows of these sizes.
const _: () = assert!(
    size_of::<World2DSourceRow>() as u64 == helio_pass_sprite_batch::scene_rows::WORLD2D_ROW_BYTES
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_row_is_the_pass_row() {
        assert_eq!(
            std::mem::size_of::<World2DSourceRow>(),
            std::mem::size_of::<helio_pass_sprite_batch::World2DRow>()
        );
    }

    /// Without the component the pass draws today's background and grid; a new
    /// component says the same, so adding it changes nothing.
    #[test]
    fn a_new_component_draws_what_a_level_without_one_does() {
        let row = World2DComponent::default().to_row();
        assert_eq!(row.background, helio_pass_sprite_batch::WORLD_BACKGROUND);
        assert_eq!(row.flags, [1, 1, 0, 0]);
    }

    #[test]
    fn a_disabled_component_is_a_zero_row_and_the_colour_is_carried() {
        let mut settings = World2DComponent {
            background: [0.1, 0.2, 0.3, 1.0],
            show_grid: false,
            ..Default::default()
        };
        assert_eq!(settings.to_row().background, [0.1, 0.2, 0.3, 1.0]);
        assert_eq!(settings.to_row().flags, [1, 0, 0, 0]);
        settings.enabled = false;
        assert_eq!(settings.to_row(), bytemuck::Zeroable::zeroed());
    }
}
