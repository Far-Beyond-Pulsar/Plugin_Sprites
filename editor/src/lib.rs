//! Sprites (`pulsar.sprites`): the editor crate -- placing a sprite (the
//! hierarchy's quick-add, [`level_editor`]). It registers nothing itself:
//! the plugin's root crate (`sprites_plugin`, with its `editor` feature)
//! submits it through the level editor's extension points. The inspector
//! edits `SpriteComponent` through its reflected properties.

rust_i18n::i18n!("locales", fallback = "en");

/// The names the level editor shows for this plugin's entries.
pub mod labels;
pub mod layers;
pub mod layers_panel;
pub mod level2d;
pub mod level_editor;
mod tile_grid;
// What the asset tools need to read and write a tile set.
pub mod tile_paint;
pub mod tile_panel;
pub mod tile_set_assistant;
pub mod tile_set_editor;
