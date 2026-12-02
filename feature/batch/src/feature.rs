//! 2D sprites as a feature: the overlay that culls, sorts and draws the
//! scene's sprites over the final image, and its texture feedback pass.

use helio_feature_api::{pass_node, Feature, FeatureRegistrar};
use helio_frame_api::{FrameNode, Slot};
use helio_pass_sprite_cull::SpriteCullPass;

use crate::{SharedCulling, SpriteBatchPass};

/// Most sprites the overlay draws at once, unless the host says otherwise
/// ([`crate::SpriteSettings`]).
pub const MAX_VISIBLE_SPRITES: u32 = 16_384;

/// The scene's 2D sprites ([`crate`]): culled and sorted by their Z index on
/// the GPU, then drawn by their own orthographic camera (1 unit = 1 output
/// pixel, origin at the centre), so the 3D camera does not move them.
pub struct SpriteFeature;

impl Feature for SpriteFeature {
    fn id(&self) -> &'static str {
        "helio.sprites2d"
    }

    fn register(&self, registrar: &mut FeatureRegistrar<'_>) {
        // What shader hot reload may swap without rebuilding the graph.
        registrar.swap_group(&[
            helio_core::graph::type_name_of::<SpriteCullPass>(),
            helio_core::graph::type_name_of::<SpriteBatchPass>(),
        ]);
        registrar.consumes(crate::SPRITE_INSTANCES);
        // The culler and the batcher hand each other buffers and are one unit.
        registrar.node(
            pass_node(
                "sprite_overlay",
                "Output: Sprites",
                "Passes: Output",
                "Game sprites over the final image: GPU culling and batching.",
                |build| {
                    let device = build.env.device;
                    let queue = build.env.queue;
                    let frame = build.env.frame;
                    let culling = build.env.shared(SharedCulling::default).clone();
                    // The pass draws over the full-resolution image.
                    let half = [frame.width as f32 * 0.5, frame.height as f32 * 0.5];
                    let mut batch = SpriteBatchPass::scene_overlay(
                        device,
                        queue,
                        frame.surface_format,
                        helio_mats::MaterialBindingConfig::for_device(device),
                    );
                    batch.set_camera([0.0, 0.0], Some(half));
                    let mut cull = SpriteCullPass::new(
                        device,
                        queue,
                        batch.instances_buffer(),
                        batch.alive_buffer(),
                        1,
                        build
                            .env
                            .setting::<crate::SpriteSettings>()
                            .copied()
                            .unwrap_or_default()
                            .max_visible,
                    )
                    .skip_while_empty();
                    cull.set_view_rect([0.0, 0.0], half);
                    batch.use_gpu_culling(cull.draw_order_buf.clone(), cull.indirect_buf.clone());
                    // What the feedback node below draws.
                    culling.publish(cull.draw_order_buf.clone(), cull.indirect_buf.clone());
                    build.graph.add_pass(Box::new(cull));
                    build.graph.add_pass(Box::new(batch));
                    Ok(())
                },
            )
            .with_marker_after()
            .in_slot(Slot::Display, 10),
        );
        // The overlay's texture feedback (`helio_mats::feedback`): the culled
        // sprites again, at a fraction of the resolution, into no target,
        // noting the table slots their images are read from. The overlay
        // records nothing, so a shader with side effects does not slow it.
        registrar.node(
            pass_node(
                "sprite_feedback",
                "Feedback: Sprite Textures",
                "Passes: Feedback",
                "The sprites again at a fraction of the resolution, noting which images they read (texture streaming's demand), at full detail while they are on screen. Draws no pixels; draws what the overlay culled the frame before.",
                |build| {
                    let layout = build
                        .env
                        .setting::<helio_mats::FeedbackLayout>()
                        .copied()
                        .unwrap_or_default();
                    // Off: no kind registers a feedback pass (`helio_mats::FeedbackLayout`).
                    if !layout.enabled {
                        return Ok(());
                    }
                    let device = build.env.device;
                    let queue = build.env.queue;
                    let frame = build.env.frame;
                    let culling = build.env.shared(SharedCulling::default).clone();
                    let half = [frame.width as f32 * 0.5, frame.height as f32 * 0.5];
                    let mut batch = SpriteBatchPass::scene_feedback(
                        device,
                        queue,
                        frame.surface_format,
                        helio_mats::MaterialBindingConfig::for_device(device),
                        culling,
                        layout,
                    );
                    batch.set_camera([0.0, 0.0], Some(half));
                    build.graph.add_pass(Box::new(batch));
                    Ok(())
                },
            )
            .in_slot(Slot::Feedback, 50),
        );
    }
}
