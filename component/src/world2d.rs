//! A 2D world's level-wide settings ([`World2DComponent`]): what a `.level2d`
//! is drawn on. A level holds at most one (World Settings creates it, in 2D
//! levels only); without one the world is drawn on the plugin's default dark
//! slate with its grid, as before the component existed.
//!
//! SceneDB derives a [`World2DSourceRow`] from the authored value; the
//! sprites' join packs the live one (enabled component on a visible owner)
//! into the first row of `"world2d_rows"`, which the 2D world's pass reads to
//! draw its background and grid. It is never read on the CPU, so it applies
//! in the editor, in a game, to scripts and to undo alike.

use engine_class_derive::{engine_class, world_component};
use pulsar_scenedb::gpu::{GpuMirrorHandle, SceneGpuStore};
use pulsar_scenedb_derive::SceneStore;

/// The class name scripts and level files use.
pub const WORLD2D_CLASS_NAME: &str = "World2DComponent";

/// Where the settings' source rows live.
pub const WORLD2D_SOURCES_BUFFER: &str = "world2d_sources";

#[engine_class(category = "Rendering", clone, debug, serialize, deserialize)]
#[category("2D World", category_color = "#A78BFA")]
#[serde(default)]
pub struct World2DComponent {
    #[property(category = "2D World")]
    pub enabled: bool,
    /// What the world is drawn on (linear light; drawn opaque).
    #[property(category = "2D World")]
    pub background: [f32; 4],
    /// Whether the world's grid is drawn over the background.
    #[property(category = "2D World")]
    pub show_grid: bool,
}

impl Default for World2DComponent {
    fn default() -> Self {
        Self {
            enabled: true,
            background: helio_pass_sprite_batch::WORLD_BACKGROUND,
            show_grid: true,
        }
    }
}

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

#[world_component]
impl World2DComponent {}

/// The level's settings component: `(instance, owner)`, if the level holds one.
pub fn level_world2d(
    world: &pulsar_scenedb::World,
) -> Option<(pulsar_scenedb::Entity, pulsar_scenedb::Entity)> {
    let instance = world
        .query::<&World2DComponent>()
        .map(|(instance, _)| instance)
        .next()?;
    Some((
        instance,
        pulsar_scene_model::attachments::owner_of(world, instance)?,
    ))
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
