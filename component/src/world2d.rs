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

#[cfg(feature = "gpu")]
mod rows;
#[cfg(feature = "gpu")]
pub use rows::*;

use engine_class_derive::{engine_class, world_component};

/// The class name scripts and level files use.
pub const WORLD2D_CLASS_NAME: &str = "World2DComponent";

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

