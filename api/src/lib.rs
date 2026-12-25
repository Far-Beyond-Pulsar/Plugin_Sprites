//! The sprites plugin's contract: the picture a `SpriteComponent` shows, for
//! whoever plays one, without depending on the plugin.

use helio_component::asset_paths::TexturePath;

pulsar_world_registry::component_api! {
    /// The sprites of a level, one object at a time.
    pub struct Sprite for "SpriteComponent" {
        pub texture: TexturePath,
        /// How many frames its texture holds side by side.
        pub atlas_columns: i32,
        /// How many rows of them.
        pub atlas_rows: i32,
        /// The one it shows, from the top left along the rows.
        pub atlas_frame: i32,
    }
}
