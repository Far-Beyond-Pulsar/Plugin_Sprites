//! GPU-instanced 2D sprite batcher with texture atlasing.
//!
//! Sprites live in a persistent, handle-addressed pool
//! ([`SpriteBatchPass::insert_sprite`] / [`update_sprite`](SpriteBatchPass::update_sprite) /
//! [`remove_sprite`](SpriteBatchPass::remove_sprite)) — not a per-frame push
//! list. This matters for what gets uploaded to the GPU each frame, matching
//! the dirty-range convention the rest of the engine uses for its scene
//! buffers (`helio_core::GrowableBuffer`): instance data (and the parallel
//! alive-flags buffer) is only re-uploaded for the byte range actually
//! touched by `insert_sprite`/`update_sprite`/`remove_sprite` since the last
//! `prepare()` — `O(1)` (no upload at all) if nothing changed.
//!
//! Culling and depth-sorting the pool into a draw order is **not** done
//! here, and not on the CPU at all — pair this pass with
//! `helio-pass-sprite-cull`'s `SpriteCullPass`, added to the graph *before*
//! this one, and wire its outputs in via [`SpriteBatchPass::use_gpu_culling`].
//! That pass culls + radix-sorts the whole pool on the GPU every frame
//! (regardless of pool size — 10, 10 thousand, or 10 million sprites cost
//! the CPU the same: zero), and this pass's `execute()` issues one
//! `draw_indexed_indirect` reading the GPU-computed instance count, never
//! learning the visible count on the CPU at all. See that crate's module doc
//! comment for the full design (and why it's a separate crate: no Cargo
//! dependency either way, just `Arc<wgpu::Buffer>` handles passed between
//! them, matching how `helio-pass-shadow-cull`/`helio-pass-shadow` are wired).
//!
//! The pass renders via vertex-pulling (a `var<storage, read> instances` array
//! indexed through a separate `draw_order` array), not
//! `VertexStepMode::Instance` — see the shader's module doc comment for why.
//!
//! # Scene overlay
//!
//! [`SpriteBatchPass::scene_overlay`] draws a scene's authored 2D sprites
//! (SceneDB's `"sprite_instances"`, each row's image a slot of the scene's
//! bindless texture table) over whatever the target already holds: the
//! default graphs' final 2D overlay, after post-processing. It keeps its own
//! orthographic camera, so the 3D camera does not move it, and it records
//! no draw while the scene holds no sprite.
//!
//! This pass has no dependency on `helio` / `helio-presets` — it only
//! needs `helio-core` (for the [`RenderPass`] trait and graph plumbing) and
//! `helio-core` (for [`ResourceRegistry`](helio_core::ResourceRegistry)), matching
//! every other pass crate. It never touches `PassContext::scene`, so it is
//! usable inside a `RenderGraph` that carries no 3D scene data at all.

mod background;
#[cfg(feature = "gpu")]
pub mod feature;
#[cfg(feature = "gpu")]
pub mod scene_rows;
#[cfg(feature = "gpu")]
mod selection;
#[cfg(feature = "gpu")]
pub mod settings;
#[cfg(feature = "gpu")]
mod world_grid;
#[cfg(feature = "gpu")]
pub use feature::SpriteFeature;
#[cfg(feature = "gpu")]
pub use selection::SpriteSelectionMaskPass;
#[cfg(feature = "gpu")]
pub use settings::{SpriteSettings, SPRITES};
#[cfg(feature = "gpu")]
pub use world_grid::WorldGrid;
#[cfg(feature = "gpu")]
mod pass;

pub use background::WORLD_BACKGROUND;
#[cfg(feature = "gpu")]
pub use pass::*;
