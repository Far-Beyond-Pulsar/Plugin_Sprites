//! 2D sprites as a feature: the overlay that culls, sorts and draws the
//! scene's sprites over the final image, and its texture feedback pass.

use helio_core::graph::ports::{Io, Ports};
use helio_feature_api::{pass_node, Feature, FeatureRegistrar};
use helio_frame_api::{FrameNode, Phase, Slot};
use helio_pass_sprite_cull::{CullPorts, SpriteCullPass};

pub use crate::background::WORLD_BACKGROUND;
use crate::{
    BatchPorts, BatchShape, SelectionPorts, SharedCulling, SpriteBatchPass, SpriteLayer, TargetUse,
};

/// Most sprites the overlay draws at once, unless the host says otherwise
/// ([`crate::SpriteSettings`]).
pub const MAX_VISIBLE_SPRITES: u32 = 16_384;

/// The 2D world culler's outputs, for its feedback node. Apart from the
/// overlay's ([`SharedCulling`]): a 2D frame has both.
#[derive(Clone, Default)]
struct WorldCulling(SharedCulling);

/// The scene's 2D sprites ([`crate`]): culled and sorted by their Z index on
/// the GPU, then drawn by their own orthographic camera (1 unit = 1 output
/// pixel, origin at the centre), so the 3D camera does not move them.
pub struct SpriteFeature;

const TABLE: BatchShape = BatchShape {
    target: TargetUse::Over,
    table: true,
    grid: false,
    lit_mask: false,
    depth: false,
};
const WORLD: BatchShape = BatchShape {
    target: TargetUse::Clear,
    grid: true,
    ..TABLE
};
const FEEDBACK: BatchShape = BatchShape {
    target: TargetUse::Unused,
    depth: true,
    ..TABLE
};
const LIT_MASK: BatchShape = BatchShape {
    target: TargetUse::Unused,
    lit_mask: true,
    ..TABLE
};

/// The pins of each sprite node: its passes' ports.
struct OverlayNode;
impl Ports for OverlayNode {
    fn declare(io: &mut Io) -> Self {
        CullPorts::declare(io, crate::SPRITE_INSTANCES);
        BatchPorts::declare(io, crate::SPRITE_INSTANCES, TABLE);
        Self
    }
}

struct WorldNode;
impl Ports for WorldNode {
    fn declare(io: &mut Io) -> Self {
        CullPorts::declare(io, crate::SPRITE2D_INSTANCES);
        BatchPorts::declare(io, crate::SPRITE2D_INSTANCES, WORLD);
        Self
    }
}

struct WorldFeedbackNode;
impl Ports for WorldFeedbackNode {
    fn declare(io: &mut Io) -> Self {
        BatchPorts::declare(io, crate::SPRITE2D_INSTANCES, FEEDBACK);
        Self
    }
}

struct LitMaskNode;
impl Ports for LitMaskNode {
    fn declare(io: &mut Io) -> Self {
        BatchPorts::declare(io, crate::SPRITE2D_INSTANCES, LIT_MASK);
        Self
    }
}

struct SelectionNode;
impl Ports for SelectionNode {
    fn declare(io: &mut Io) -> Self {
        SelectionPorts::declare(io, crate::SPRITE2D_INSTANCES);
        Self
    }
}

struct OverlayFeedbackNode;
impl Ports for OverlayFeedbackNode {
    fn declare(io: &mut Io) -> Self {
        BatchPorts::declare(io, crate::SPRITE_INSTANCES, FEEDBACK);
        Self
    }
}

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
        registrar.consumes(crate::SPRITE2D_INSTANCES);
        registrar.consumes(crate::WORLD2D_SETTINGS);
        registrar.consumes(crate::TILEMAP_TILES);
        registrar.consumes(crate::TILEMAP_TILE_RANGES);
        registrar.consumes(helio_frame_api::canvas::MASK_USERS);
        registrar.consumes(helio_frame_api::selection::OBJECT_SELECTED);
        registrar.consumes(helio_frame_api::selection::OBJECT_REMOTE_SELECTED);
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
            .with_ports::<OverlayNode>()
            .with_marker_after()
            .in_slot(Slot::Display, 10),
        );
        // A 2D world: the same culler and batcher over the 2D sprites' rows,
        // framed by the frame's own orthographic camera, clearing the image to
        // its background first. Only a preset that runs the canvas slot (the
        // 2D one) places it, so a 3D frame never draws it.
        registrar.node(
            pass_node(
                "sprite2d_world",
                "Canvas: 2D World",
                "Passes: Output",
                "A 2D world of sprites drawn straight into the image through the frame's orthographic camera: GPU culling, sorting by layer and order, batching.",
                |build| {
                    let device = build.env.device;
                    let queue = build.env.queue;
                    let frame = build.env.frame;
                    let layer = SpriteLayer {
                        rows: crate::SPRITE2D_INSTANCES,
                        world: true,
                        clear: Some(WORLD_BACKGROUND),
                    };
                    let batch = SpriteBatchPass::scene_overlay(
                        device,
                        queue,
                        frame.surface_format,
                        helio_mats::MaterialBindingConfig::for_device(device),
                    )
                    .with_layer(layer)
                    .with_grid(crate::WorldGrid::new(device, frame.surface_format));
                    let cull = SpriteCullPass::new(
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
                    .with_rows(crate::SPRITE2D_INSTANCES)
                    .follow_frame_view();
                    let mut batch = batch;
                    batch.use_gpu_culling(cull.draw_order_buf.clone(), cull.indirect_buf.clone());
                    // What the 2D world's feedback node draws.
                    build
                        .env
                        .shared(WorldCulling::default)
                        .0
                        .publish(cull.draw_order_buf.clone(), cull.indirect_buf.clone());
                    build.graph.add_pass(Box::new(cull));
                    build.graph.add_pass(Box::new(batch));
                    Ok(())
                },
            )
            .with_ports::<WorldNode>()
            .with_marker_after()
            .in_slot(Slot::Canvas, 0),
        );
        // The 2D frame runs no `Slot::Feedback`, so its texture feedback is in
        // the canvas slot, after the world it reads the culling of.
        registrar.node(
            pass_node(
                "sprite2d_feedback",
                "Feedback: 2D World Textures",
                "Passes: Feedback",
                "The 2D world's sprites again at a fraction of the resolution, noting which images they read (texture streaming's demand), at full detail while they are on screen. Draws no pixels.",
                |build| {
                    let layout = build
                        .env
                        .setting::<helio_mats::FeedbackLayout>()
                        .copied()
                        .unwrap_or_default();
                    if !layout.enabled {
                        return Ok(());
                    }
                    let device = build.env.device;
                    let queue = build.env.queue;
                    let frame = build.env.frame;
                    let culling = build.env.shared(WorldCulling::default).0.clone();
                    let batch = SpriteBatchPass::scene_feedback(
                        device,
                        queue,
                        frame.surface_format,
                        helio_mats::MaterialBindingConfig::for_device(device),
                        culling,
                        layout,
                    )
                    .with_layer(SpriteLayer {
                        rows: crate::SPRITE2D_INSTANCES,
                        world: true,
                        clear: None,
                    });
                    build.graph.add_pass(Box::new(batch));
                    Ok(())
                },
            )
            .with_ports::<WorldFeedbackNode>()
            .in_slot(Slot::Canvas, 1),
        );
        // Which of the 2D world's pixels its lighting leaves alone or lights
        // by another layer: the world's sprites again, into the canvas lit
        // mask. In the frame only while one is unlit or off light layer 0.
        registrar.node(
            pass_node(
                "sprite2d_lit_mask",
                "Canvas: 2D Lit Mask",
                "Passes: Output",
                "The 2D world's unlit and light-layer sprites, noted for the canvas lighting. Allocates and draws nothing while every sprite is lit on the first light layer.",
                |build| {
                    let device = build.env.device;
                    let queue = build.env.queue;
                    let culling = build.env.shared(WorldCulling::default).0.clone();
                    let batch = SpriteBatchPass::scene_lit_mask(
                        device,
                        queue,
                        helio_mats::MaterialBindingConfig::for_device(device),
                        culling,
                    )
                    .with_layer(SpriteLayer {
                        rows: crate::SPRITE2D_INSTANCES,
                        world: true,
                        clear: None,
                    });
                    build.graph.add_pass(Box::new(batch));
                    Ok(())
                },
            )
            .with_ports::<LitMaskNode>()
            .with_marker_after()
            .in_slot(Slot::Canvas, 3),
        );
        // The 2D world's sprites in the editor's selection mask, so the outline
        // finds a selected sprite's edge. Editor only; a preset without the
        // selection phase (a game's) never places it.
        registrar.node(
            pass_node(
                "sprite2d_selection_mask",
                "Selection: Sprite 2D Mask",
                "Passes: Output",
                "Draws the selected 2D sprites' quads into the selection mask, for the outline. Editor only.",
                |build| {
                    build.graph.add_pass(Box::new(crate::SpriteSelectionMaskPass::new(
                        build.env.device,
                        crate::SPRITE2D_INSTANCES,
                    )));
                    Ok(())
                },
            )
            .with_ports::<SelectionNode>()
            .drawer(Phase::SelectionMask, 0),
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
                overlay_feedback,
            )
            .with_ports::<OverlayFeedbackNode>()
            .in_slot(Slot::Feedback, 50),
        );
        // The overlay's sprites over a 2D world (its HUD), for the same reason.
        registrar.node(
            pass_node(
                "sprite2d_overlay_feedback",
                "Feedback: 2D Overlay Sprite Textures",
                "Passes: Feedback",
                "In a 2D world: the overlay's sprites, noting which images they read (texture streaming's demand). Draws no pixels.",
                overlay_feedback,
            )
            .with_ports::<OverlayFeedbackNode>()
            .in_slot(Slot::Canvas, 2),
        );
    }
}

/// Builds the overlay's texture feedback pass.
fn overlay_feedback(build: &mut helio_feature_api::NodeBuild<'_, '_>) -> Result<(), String> {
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
}
