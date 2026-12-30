//! 2D sprites (`pulsar.sprites`): the component crate of the plugin that
//! owns sprites.
//!
//! - The component ([`component`]): `SpriteComponent`, an image or a tint
//!   drawn over the 3D scene in a 2D screen space, placed by its owner.
//! - Its row ([`SpriteSourceRow`]): the sprite passes' row SceneDB derives
//!   from the authored value, with the image's texture store slot; the
//!   plugin's join places it at the owner (`helio_pass_sprite_batch::scene_rows`).
//! - What the engine runs for them: the plugin's Helio feature
//!   ([`render_features`]: `helio_pass_sprite_batch::SpriteFeature`), its
//!   scene rows ([`register_columns`], [`derivation`]) and how a sprite
//!   takes in a loaded image ([`register_texture_binding`]).
//!
//! This crate registers nothing itself but its type's SceneDB attachments
//! (GPU mirror and clear, handle ledger): the plugin's root crate
//! (`sprites_plugin`) submits the component class and every registration
//! above, in one place.

#[cfg(feature = "gpu")]
mod rows;
#[cfg(feature = "gpu")]
pub use rows::*;

pub mod animate;
pub mod component;
#[cfg(feature = "gpu")]
pub mod pick;
mod script;
pub mod sorting_layers;
pub mod sprite2d;
pub mod tilemap;
pub mod world2d;

pub use component::*;
pub use sorting_layers::*;
pub use sprite2d::*;
pub use tilemap::*;
pub use world2d::*;

/// Where the sprites' source rows live.
/// The file extension of a 2D level (`scene.level2d`), without the dot.
pub const LEVEL2D_EXTENSION: &str = "level2d";
