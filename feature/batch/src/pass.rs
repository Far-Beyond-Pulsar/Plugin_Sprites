//! The batcher itself: the sprite pool, its passes and their GPU state.

use crate::WorldGrid;
use bytemuck::{Pod, Zeroable};
use helio_core::frame_values::{EditorGuides, EDITOR_GUIDES};
use helio_core::graph::ports::{Access, Buffer, Io, Opt, Port, PortDecl, Texture, Value};
use helio_core::graph::{host, DescriptorContext};
use helio_core::{BufferContract, PassContext, PortReads, PrepareContext, RenderPass, Result};
use helio_frame_api::canvas::LIT_MASK;
use helio_frame_api::gbuffer;
use helio_mats::{MaterialTable, MATERIAL_TABLE};
use std::sync::{Arc, Mutex};
use wgpu::util::DeviceExt;

/// A stable reference to a sprite in a [`SpriteBatchPass`]'s pool. Returned by
/// [`SpriteBatchPass::insert_sprite`]; opaque, not orderable across passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpriteHandle(u32);
impl SpriteHandle {
    /// Construct a handle for a SceneDB row slot.
    pub const fn from_index(index: u32) -> Self {
        Self(index)
    }

    pub const fn index(self) -> u32 {
        self.0
    }
}

/// A single sprite's transform, atlas region, and tint.
///
/// Field order/padding here is not incidental: it must byte-match the
/// `SpriteInstance` struct in `shaders/sprite.wgsl` exactly, including WGSL's
/// storage-buffer alignment rules (`vec4<f32>` requires 16-byte alignment,
/// which Rust's `[f32; 4]` does *not* impose on its own — the `_pad_*` fields
/// exist purely to reproduce that padding on the CPU side).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SpriteInstance {
    /// World-space center, in world units (1 unit == 1 pixel at zoom 1.0).
    pub position: [f32; 2],
    /// Width/height in world units, before rotation.
    pub size: [f32; 2],
    /// Rotation about the sprite's own center, radians.
    pub rotation: f32,
    /// Back-to-front sort key (larger draws later, i.e. on top). Not a
    /// hardware depth value: alpha-blended sprites can't rely on a depth test
    /// for correct compositing (blending is order-dependent regardless of
    /// what a depth buffer says), so the paired GPU cull pass
    /// (`helio-pass-sprite-cull`) radix-sorts the draw-order index list by
    /// this field instead of enabling `DepthStencilState`. A common
    /// convention is "world Y" for a top-down/2.5D look (larger Y = further
    /// back = drawn first), but any scalar works.
    pub depth: f32,
    /// Where the quad's centre lies from its owner's origin, in the sprite's
    /// own unscaled units: the offset of a pivot that is not the centre. A
    /// 2D world's placement adds it, turned by the roll and scaled; the
    /// overlay's rows leave it zero.
    pub pivot_offset: [f32; 2],
    /// Atlas UV rectangle: `[u0, v0, u1, v1]`, each in `0..1`, within
    /// `atlas_layer`.
    pub uv_rect: [f32; 4],
    /// Straight-alpha RGBA tint, multiplied against the sampled atlas texel.
    pub color: [f32; 4],
    /// Index into the atlas texture array — see
    /// [`SpriteBatchPass::add_atlas_layer`].
    pub atlas_layer: u32,
    /// How much of the camera's 2D position the sprite follows, added to its
    /// place: `0` is an ordinary sprite (fixed in the world), `1` stays put on
    /// the screen, between them is a distant layer that slides less than the
    /// world (parallax `1 - camera_follow`). Zero is the default so a row that
    /// never sets it, an all-zero one included, behaves as before.
    pub camera_follow: f32,
    /// How a 2D world's lighting treats the sprite
    /// ([`helio_frame_api::canvas::class_word`]): zero, the default, is lit
    /// on light layer 0.
    pub canvas_class: u32,
    /// Non-zero: the quad is a tilemap, whose cells [`TILEMAP_TILES`] holds
    /// for the same row ([`SpriteInstance::as_tilemap`]).
    tilemap: u32,
}

impl SpriteInstance {
    pub fn new(position: [f32; 2], size: [f32; 2]) -> Self {
        Self {
            position,
            size,
            rotation: 0.0,
            depth: 0.0,
            pivot_offset: [0.0; 2],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
            atlas_layer: 0,
            camera_follow: 0.0,
            canvas_class: 0,
            tilemap: 0,
        }
    }

    /// The quad is a tilemap: the fragment shader reads the cell under each
    /// pixel from the row's words in [`TILEMAP_TILES`].
    pub fn as_tilemap(mut self) -> Self {
        self.tilemap = 1;
        self
    }

    pub fn with_rotation(mut self, radians: f32) -> Self {
        self.rotation = radians;
        self
    }

    pub fn with_depth(mut self, depth: f32) -> Self {
        self.depth = depth;
        self
    }

    pub fn with_uv_rect(mut self, uv_rect: [f32; 4]) -> Self {
        self.uv_rect = uv_rect;
        self
    }

    pub fn with_pivot_offset(mut self, offset: [f32; 2]) -> Self {
        self.pivot_offset = offset;
        self
    }

    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }

    pub fn with_atlas_layer(mut self, layer: u32) -> Self {
        self.atlas_layer = layer;
        self
    }

    /// The lit-mask class word ([`Self::canvas_class`]).
    pub fn with_canvas_class(mut self, class_word: u32) -> Self {
        self.canvas_class = class_word;
        self
    }

    /// The share of the camera's position the sprite follows
    /// ([`Self::camera_follow`]).
    pub fn with_camera_follow(mut self, follow: f32) -> Self {
        self.camera_follow = follow;
        self
    }
}

/// SceneDB-owned persistent sprite row. The packed ABI intentionally matches
/// [`SpriteInstance`] and `shaders/sprite.wgsl`; cull/sort/indirect buffers
/// remain renderer-derived state.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SpriteRow {
    pub position_x: f32,
    pub position_y: f32,
    pub size_x: f32,
    pub size_y: f32,
    pub rotation: f32,
    pub depth: f32,
    /// `SpriteInstance::pivot_offset`.
    pub pivot_offset_x: f32,
    pub pivot_offset_y: f32,
    pub uv_rect: [f32; 4],
    pub color: [f32; 4],
    pub atlas_layer: u32,
    pub _pad_tail_0: u32,
    /// `SpriteInstance::canvas_class`.
    pub canvas_class: u32,
    pub _pad_tail_2: u32,
}

// SAFETY: a `#[repr(C)]` bytemuck `Pod` row: no padding bytes, any bit
// pattern valid. Lets an engine's SceneDB component embed it.
unsafe impl pulsar_scenedb::Pod for SpriteRow {}

/// The buffer the renderer reads [`SpriteRow`]s from. Engines produce it
/// (a SceneDB component stored under this key, or a scene derivation).
pub const SPRITE_INSTANCES: helio_core::BufferContract<SpriteRow> =
    helio_core::BufferContract::new(SPRITE_ROWS);

/// Words before a tilemap's chunk table.
pub const TILEMAP_HEADER_WORDS: usize = 8;

/// Tilemaps' cells: a pool of words shared by every tilemap, each row's range
/// in [`TILEMAP_TILE_RANGES`]. A tilemap's row in [`SPRITE2D_INSTANCES`] has
/// the same number. `sprite_scene.wgsl` documents the words.
pub const TILEMAP_TILES: helio_core::PoolContract<u32> =
    helio_core::PoolContract::new("tilemap2d_tiles");
/// Each row's `(offset, length)` in [`TILEMAP_TILES`].
pub const TILEMAP_TILE_RANGES: helio_core::BufferContract<[u32; 2]> =
    helio_core::BufferContract::new("tilemap2d_tiles::handles");

/// The scene buffer a 2D world's sprites are drawn from: the same row, in its
/// own layer ([`SpriteLayer::world`]).
pub const SPRITE2D_ROWS: &str = "sprite2d_instances";

/// The 2D world's rows: [`SpriteRow`]s, placed by their owners' X and Y.
pub const SPRITE2D_INSTANCES: helio_core::BufferContract<SpriteRow> =
    helio_core::BufferContract::new(SPRITE2D_ROWS);

/// A 2D world's level settings as its pass reads them: the packed first row of
/// [`WORLD2D_ROWS`] (all zero: none, so the default background and grid).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct World2DRow {
    /// Linear background colour.
    pub background: [f32; 4],
    /// `[live, show_grid, 0, 0]`.
    pub flags: [u32; 4],
}

/// The scene buffer a 2D world's settings are read from.
pub const WORLD2D_ROWS: &str = "world2d_rows";

/// The 2D world's settings row.
pub const WORLD2D_SETTINGS: helio_core::BufferContract<World2DRow> =
    helio_core::BufferContract::new(WORLD2D_ROWS);

impl From<SpriteInstance> for SpriteRow {
    fn from(value: SpriteInstance) -> Self {
        Self {
            position_x: value.position[0],
            position_y: value.position[1],
            size_x: value.size[0],
            size_y: value.size[1],
            rotation: value.rotation,
            depth: value.depth,
            pivot_offset_x: value.pivot_offset[0],
            pivot_offset_y: value.pivot_offset[1],
            uv_rect: value.uv_rect,
            color: value.color,
            atlas_layer: value.atlas_layer,
            // The sprite's `camera_follow`, as bits.
            _pad_tail_0: value.camera_follow.to_bits(),
            canvas_class: value.canvas_class,
            _pad_tail_2: value.tilemap,
        }
    }
}

impl From<SpriteRow> for SpriteInstance {
    fn from(value: SpriteRow) -> Self {
        Self {
            position: [value.position_x, value.position_y],
            size: [value.size_x, value.size_y],
            rotation: value.rotation,
            depth: value.depth,
            pivot_offset: [value.pivot_offset_x, value.pivot_offset_y],
            uv_rect: value.uv_rect,
            color: value.color,
            atlas_layer: value.atlas_layer,
            camera_follow: f32::from_bits(value._pad_tail_0),
            canvas_class: value.canvas_class,
            tilemap: value._pad_tail_2,
        }
    }
}
const INSTANCE_STRIDE: u64 = std::mem::size_of::<SpriteInstance>() as u64;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadVertex {
    pos: [f32; 2],
    uv: [f32; 2],
}

// Y-up world space; v=0 at the top of the quad to match texture-space UVs.
const QUAD_VERTICES: [QuadVertex; 4] = [
    QuadVertex {
        pos: [-0.5, -0.5],
        uv: [0.0, 1.0],
    },
    QuadVertex {
        pos: [0.5, -0.5],
        uv: [1.0, 1.0],
    },
    QuadVertex {
        pos: [-0.5, 0.5],
        uv: [0.0, 0.0],
    },
    QuadVertex {
        pos: [0.5, 0.5],
        uv: [1.0, 0.0],
    },
];
const QUAD_INDICES: [u16; 6] = [0, 1, 2, 2, 1, 3];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SpriteCamera {
    view_proj: [[f32; 4]; 4],
    /// `x`: 1 when sprites follow the camera by their parallax (a game), 0 in
    /// the editor.
    parallax: [f32; 4],
}

const ATLAS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// GPU-instanced 2D sprite batch pass.
///
/// Owns its own orthographic camera (recomputed from the render target size
/// every frame — call [`SpriteBatchPass::set_camera`] to override
/// framing/zoom/pan) and starts with a 1×1 white fallback atlas layer, so it
/// renders solid-colored quads out of the box; call
/// [`SpriteBatchPass::add_atlas_layer`] to load real sprite sheets.
pub struct SpriteBatchPass {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    bind_group: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,

    atlas_texture: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    /// `true` until the first [`SpriteBatchPass::add_atlas_layer`] call — the
    /// pass is still serving the 1×1 white fallback and hasn't committed to
    /// a real atlas width/height yet.
    atlas_using_fallback: bool,
    atlas_width: u32,
    atlas_height: u32,
    atlas_layer_count: u32,
    atlas_layer_capacity: u32,

    quad_vertex_buf: wgpu::Buffer,
    quad_index_buf: wgpu::Buffer,

    // ── Persistent, handle-addressed instance pool (delta-uploaded) ───────
    slots: Vec<SpriteInstance>,
    slot_alive: Vec<u32>,
    free_list: Vec<u32>,
    /// `[start, end)` slot range touched since the last upload, or `None` if
    /// clean. `prepare()` uploads exactly this byte range (both instance data
    /// and alive flags) and nothing else.
    dirty_range: Option<(usize, usize)>,
    instances_buf: Arc<wgpu::Buffer>,
    instances_capacity: usize,
    /// Parallel `slot_alive` flags (0/1 per slot) mirrored on the GPU, read
    /// by the paired cull pass.
    alive_buf: Arc<wgpu::Buffer>,
    alive_capacity: usize,
    scene_instances_buf: Option<wgpu::Buffer>,
    scene_instances_epoch: Option<u64>,
    /// The tilemaps' words and ranges, and the epochs they were bound at.
    scene_tiles: [Option<(wgpu::Buffer, u64)>; 2],
    /// Bound while there are no tilemaps.
    no_tiles: wgpu::Buffer,

    // ── GPU cull/sort wiring (provided by `helio-pass-sprite-cull`) ───────
    gpu_culling: Option<GpuCulling>,

    camera_buf: wgpu::Buffer,
    camera_dirty: bool,
    /// Whether the host is the editor, where sprites ignore their parallax.
    editor: bool,
    last_width: u32,
    last_height: u32,
    /// Half-extent of the orthographic view, in world units. `None` means
    /// "derive from the render target's pixel size" (1 world unit = 1 pixel).
    camera_half_extent: Option<[f32; 2]>,
    camera_center: [f32; 2],
    clear_color: Option<wgpu::Color>,
    /// The background and grid drawn under the sprites of a world layer ([`WorldGrid`]).
    grid: Option<WorldGrid>,
    decls: Vec<PortDecl>,
    io: BatchPorts,
    control: SpriteControl,
    /// The scene rows buffer this pass draws ([`SpriteLayer::rows`]).
    rows: BufferContract<SpriteRow>,
    /// Whether the camera is the frame's view, read each frame
    /// ([`SpriteLayer::world`]), instead of the fixed overlay framing.
    follows_view: bool,
    /// The frame origin the camera and the rows of a followed view are
    /// relative to (zero for the fixed overlay framing).
    frame_origin: [f32; 2],
    /// Set by [`SpriteBatchPass::scene_overlay`] and
    /// [`SpriteBatchPass::scene_feedback`].
    scene_overlay: Option<SceneOverlay>,
    /// The feedback pass's view of the overlay's culler outputs, which the
    /// overlay publishes ([`SpriteBatchPass::scene_feedback`]).
    shared_culling: Option<SharedCulling>,
    /// The canvas lit mask pass ([`SpriteBatchPass::scene_lit_mask`]).
    lit_mask: bool,
}

/// The scene buffer the overlay's sprites are drawn from.
pub const SPRITE_ROWS: &str = "sprite_instances";

/// What a host that drives a pass it added to a graph holds: its changes are
/// applied at the pass's next prepare.
#[derive(Clone, Default)]
pub struct SpriteControl(Arc<Mutex<Vec<SpriteCommand>>>);

#[derive(Clone, Copy)]
enum SpriteCommand {
    Update(SpriteHandle, SpriteInstance),
    Camera([f32; 2], Option<[f32; 2]>),
}

impl SpriteControl {
    /// [`SpriteBatchPass::update_sprite`], from outside the graph.
    pub fn update_sprite(&self, handle: SpriteHandle, instance: SpriteInstance) {
        self.push(SpriteCommand::Update(handle, instance));
    }

    /// [`SpriteBatchPass::set_camera`], from outside the graph.
    pub fn set_camera(&self, center: [f32; 2], half_extent: Option<[f32; 2]>) {
        self.push(SpriteCommand::Camera(center, half_extent));
    }

    fn push(&self, command: SpriteCommand) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(command);
    }

    fn take(&self) -> Vec<SpriteCommand> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// How a batcher uses the frame's target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetUse {
    /// Draws over what is there: the overlay.
    #[default]
    Over,
    /// Clears it and draws: a world's background.
    Clear,
    /// Draws elsewhere (the lit mask) or nowhere (feedback).
    Unused,
}

/// What a batcher reads and writes, by what it is for.
#[derive(Clone, Copy, Debug, Default)]
pub struct BatchShape {
    /// The frame's target, which the graph must know the pass draws.
    pub target: TargetUse,
    /// The scene's texture table: every scene variant.
    pub table: bool,
    /// The world's settings and the editor's guides, for the grid.
    pub grid: bool,
    /// The canvas lit mask, contributed.
    pub lit_mask: bool,
    /// The frame's depth, attached read-only by the feedback pass.
    pub depth: bool,
}

/// The batcher's ports.
#[derive(Clone, Copy)]
pub struct BatchPorts {
    rows: Port<Buffer>,
    table: Option<Opt<Value<MaterialTable>>>,
    world_settings: Option<Port<Buffer>>,
    guides: Option<Port<Value<EditorGuides>>>,
    lit_mask: Option<Port<Texture>>,
    depth: Option<Port<Texture>>,
    /// The tilemaps' words and ranges: every scene variant.
    tiles: Option<(Port<Buffer>, Port<Buffer>)>,
}

impl BatchPorts {
    pub fn declare(io: &mut Io, rows: BufferContract<SpriteRow>, shape: BatchShape) -> Self {
        // Drawn through `DescriptorContext::target`, so no handle is kept.
        match shape.target {
            TargetUse::Over => {
                let _ = io.host_target("target", host::TARGET);
            }
            TargetUse::Clear => {
                let _ = io.host_write("target", host::TARGET);
            }
            TargetUse::Unused => {}
        }
        Self {
            rows: io.scene(rows),
            table: shape
                .table
                .then(|| io.maybe("material_textures", MATERIAL_TABLE)),
            world_settings: shape.grid.then(|| io.scene(WORLD2D_SETTINGS)),
            guides: shape.grid.then(|| io.host("editor_guides", EDITOR_GUIDES)),
            lit_mask: shape
                .lit_mask
                .then(|| io.contribute("lit_mask", LIT_MASK, Access::ColorAttachment)),
            depth: shape.depth.then(|| io.read("depth", gbuffer::DEPTH)),
            tiles: shape
                .table
                .then(|| (io.scene(TILEMAP_TILES), io.scene(TILEMAP_TILE_RANGES))),
        }
    }
}

fn declare(rows: BufferContract<SpriteRow>, shape: BatchShape) -> (Vec<PortDecl>, BatchPorts) {
    let mut io = Io::default();
    let ports = BatchPorts::declare(&mut io, rows, shape);
    (io.into_ports(), ports)
}

/// Where a scene sprite pass draws from and how it frames them.
#[derive(Clone, Copy, Debug)]
pub struct SpriteLayer {
    /// The scene rows buffer of [`SpriteRow`]s ([`SPRITE_INSTANCES`] for the
    /// overlay).
    pub rows: BufferContract<SpriteRow>,
    /// The camera is the frame's own orthographic view (a 2D world, panned and
    /// zoomed by the host's camera) instead of the fixed overlay framing
    /// (1 unit = 1 output pixel around the origin).
    pub world: bool,
    /// What the pass clears the target to before drawing; `None` draws over
    /// what is there.
    pub clear: Option<[f32; 4]>,
}

impl SpriteLayer {
    /// The overlay over the final image: the default.
    pub const OVERLAY: Self = Self {
        rows: SPRITE_INSTANCES,
        world: false,
        clear: None,
    };
}

/// The scene overlay variant's own state: a pipeline sampling the scene's
/// texture table (group 1). The pass is a graph member only while the scene
/// holds a sprite.
struct SceneOverlay {
    /// What the pass is for: drawing the sprites, or the texture feedback pass
    /// that notes which images they read ([`SpriteBatchPass::scene_feedback`]).
    role: helio_mats::ProgramRole,
    /// The feedback pass's resolution (`helio_mats::FeedbackLayout`, the table's).
    feedback_layout: helio_mats::FeedbackLayout,
    pipeline: wgpu::RenderPipeline,
    textures_bgl: wgpu::BindGroupLayout,
    textures_bg: Option<wgpu::BindGroup>,
    textures_version: Option<u64>,
    material_binding: helio_mats::MaterialBindingConfig,
}

/// Outputs of a paired `helio-pass-sprite-cull` `SpriteCullPass`, wired in
/// via [`SpriteBatchPass::use_gpu_culling`]. `draw_order_buf` is the GPU-sorted
/// list of slot indices to draw; `indirect_buf` holds
/// `DrawIndexedIndirectArgs` whose `instance_count` the cull pass writes every
/// frame — the CPU never learns the visible count.
#[derive(Clone)]
struct GpuCulling {
    draw_order_buf: Arc<wgpu::Buffer>,
    indirect_buf: Arc<wgpu::Buffer>,
}

/// The culler's outputs, shared by the overlay and its feedback pass: the
/// overlay's graph node builds the culler and publishes its buffers here, and
/// the feedback node's pass takes them when it first draws, so the order the
/// two nodes are built in does not matter. The feedback pass runs before the
/// overlay's culler in a frame and so draws what the previous frame culled:
/// its notes only need to keep an image resident while its sprite is on
/// screen, which a frame's lag does not change.
#[derive(Clone, Default)]
pub struct SharedCulling(Arc<Mutex<Option<GpuCulling>>>);

impl SharedCulling {
    /// Publishes the outputs of the overlay's culler
    /// ([`SpriteCullPass::draw_order_buf`](helio_pass_sprite_cull::SpriteCullPass),
    /// `indirect_buf`).
    pub fn publish(&self, draw_order_buf: Arc<wgpu::Buffer>, indirect_buf: Arc<wgpu::Buffer>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(GpuCulling {
            draw_order_buf,
            indirect_buf,
        });
    }

    fn get(&self) -> Option<GpuCulling> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl SpriteBatchPass {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = helio_core::shader::module_with(
            device,
            "Sprite Batch Shader",
            helio_core::include_wgsl!("../shaders/sprite.wgsl"),
            &[helio_pass_sprite_cull::SPRITE_INSTANCE_SNIPPET],
        );

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Sprite Batch BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // Tilemap words and ranges, which the scene shader reads.
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Sprite Batch PL"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 1,
                },
            ],
        };

        let pipeline = helio_core::shader::create_render_pipeline(
            device,
            wgpu::RenderPipelineDescriptor {
                label: Some("Sprite Batch Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(vertex_layout)],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        // Straight-alpha atlas texels over an opaque or transparent
                        // target; premultiplied atlases should premultiply at import
                        // time and use `BlendState::REPLACE` via a future variant.
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            },
        );

        let (decls, io) = declare(SPRITE_INSTANCES, BatchShape::default());
        let camera_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Camera Uniform"),
            size: std::mem::size_of::<SpriteCamera>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let quad_vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite Quad Vertices"),
            contents: bytemuck::cast_slice(&QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite Quad Indices"),
            contents: bytemuck::cast_slice(&QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        let initial_capacity = 256usize;
        let instances_buf = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Instance Storage"),
            size: INSTANCE_STRIDE * initial_capacity as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        let alive_buf = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Alive Flags"),
            size: 4 * initial_capacity as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));

        let no_tiles = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite No Tiles"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Sprite Atlas Sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let atlas_texture = create_atlas_array_texture(device, 1, 1, 1);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        Self {
            pipeline,
            bgl,
            bind_group: None,
            sampler,
            atlas_texture,
            atlas_view,
            atlas_using_fallback: true,
            atlas_width: 1,
            atlas_height: 1,
            atlas_layer_count: 1,
            atlas_layer_capacity: 1,
            quad_vertex_buf,
            quad_index_buf,
            slots: Vec::new(),
            slot_alive: Vec::new(),
            free_list: Vec::new(),
            dirty_range: None,
            instances_buf,
            instances_capacity: initial_capacity,
            alive_buf,
            alive_capacity: initial_capacity,
            scene_instances_buf: None,
            scene_instances_epoch: None,
            scene_tiles: [None, None],
            no_tiles,
            gpu_culling: None,
            camera_buf,
            camera_dirty: true,
            editor: false,
            last_width: 0,
            last_height: 0,
            camera_half_extent: None,
            camera_center: [0.0, 0.0],
            clear_color: Some(wgpu::Color::BLACK),
            grid: None,
            decls,
            io,
            control: SpriteControl::default(),
            rows: SPRITE_INSTANCES,
            follows_view: false,
            frame_origin: [0.0, 0.0],
            scene_overlay: None,
            shared_culling: None,
            lit_mask: false,
        }
    }

    /// The scene's authored 2D sprites as an overlay (see the module doc):
    /// draws SceneDB's `"sprite_instances"` over the target without
    /// clearing it, each sprite's image sampled from the scene's texture
    /// table (`material_binding` must be the renderer's). Pair it with a
    /// `SpriteCullPass` built with `follow_target`, wired in through
    /// [`use_gpu_culling`](Self::use_gpu_culling).
    pub fn scene_overlay(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        material_binding: helio_mats::MaterialBindingConfig,
    ) -> Self {
        Self::scene_pass(
            device,
            queue,
            surface_format,
            material_binding,
            helio_mats::ProgramRole::Shading,
            helio_mats::FeedbackLayout::default(),
            false,
        )
    }

    /// The canvas lit mask of a world layer (`helio_frame_api::canvas`): the
    /// same culled sprites drawn again into [`helio_frame_api::canvas::LIT_MASK`],
    /// each writing the class of its row, blended by its coverage as its
    /// colour is. In the frame only while some sprite is unlit or off light
    /// layer 0, so the mask is allocated only then. `culling` is what the
    /// world's node publishes. Give it the layer with
    /// [`with_layer`](Self::with_layer).
    pub fn scene_lit_mask(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        material_binding: helio_mats::MaterialBindingConfig,
        culling: SharedCulling,
    ) -> Self {
        let mut pass = Self::scene_pass(
            device,
            queue,
            helio_frame_api::canvas::LIT_MASK_FORMAT,
            material_binding,
            helio_mats::ProgramRole::Shading,
            helio_mats::FeedbackLayout::default(),
            true,
        );
        pass.shared_culling = Some(culling);
        pass
    }

    /// The background and grid under this layer's sprites, over its cleared
    /// image. Call it after [`with_layer`](Self::with_layer).
    pub fn with_grid(mut self, grid: WorldGrid) -> Self {
        self.grid = Some(grid);
        self.redeclare();
        self
    }

    /// Draws `layer` instead of the overlay's sprites (see [`SpriteLayer`]).
    pub fn with_layer(mut self, layer: SpriteLayer) -> Self {
        self.rows = layer.rows;
        self.follows_view = layer.world;
        self.clear_color = layer.clear.map(|[r, g, b, a]| wgpu::Color {
            r: f64::from(r),
            g: f64::from(g),
            b: f64::from(b),
            a: f64::from(a),
        });
        self.redeclare();
        self
    }

    /// The texture feedback pass of the scene overlay
    /// (`helio_mats::feedback`): the same culled sprites drawn again, in the
    /// frame's `Slot::Feedback`, into no target and at a fraction of the
    /// resolution, with a fragment shader that only notes the table slot each
    /// sprite reads (`texture_demand.wgsl`). The overlay itself records
    /// nothing, so it is not slowed by a shader with side effects.
    ///
    /// A sprite is an overlay with no depth test: it is visible wherever its
    /// quad covers a pixel, so the pass needs no guard and no depth input
    /// (the frame's depth is attached only because a pass needs an
    /// attachment). `culling` is what the overlay's node publishes
    /// ([`SharedCulling::publish`]); until it has, the pass draws nothing.
    pub fn scene_feedback(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        material_binding: helio_mats::MaterialBindingConfig,
        culling: SharedCulling,
        layout: helio_mats::FeedbackLayout,
    ) -> Self {
        let mut pass = Self::scene_pass(
            device,
            queue,
            surface_format,
            material_binding,
            helio_mats::ProgramRole::Feedback,
            layout,
            false,
        );
        pass.shared_culling = Some(culling);
        pass
    }

    fn scene_pass(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        material_binding: helio_mats::MaterialBindingConfig,
        role: helio_mats::ProgramRole,
        feedback_layout: helio_mats::FeedbackLayout,
        lit_mask: bool,
    ) -> Self {
        let feedback = role == helio_mats::ProgramRole::Feedback;
        let mut pass = Self::new(device, queue, surface_format);
        pass.lit_mask = lit_mask;
        pass.clear_color = None;
        let mut entries = Vec::new();
        material_binding.append_layout_entries(&mut entries, 0, wgpu::ShaderStages::FRAGMENT);
        if feedback {
            // Only the feedback pass records: the overlay's group stops at the
            // table.
            material_binding.append_demand_layout_entry(
                &mut entries,
                0,
                wgpu::ShaderStages::FRAGMENT,
            );
        }
        let textures_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Sprite Scene Textures BGL"),
            entries: &entries,
        });
        let source = scene_overlay_source(material_binding, role);
        let shader = helio_core::shader::module_with(
            device,
            if feedback {
                "Sprite Scene Feedback Shader"
            } else {
                "Sprite Scene Shader"
            },
            &source,
            &[
                helio_pass_sprite_cull::SPRITE_INSTANCE_SNIPPET,
                helio_frame_api::canvas::MASK_WGSL,
            ],
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Sprite Scene PL"),
            bind_group_layouts: &[Some(&pass.bgl), Some(&textures_bgl)],
            immediate_size: 0,
        });
        // The mask blends by the fragment's coverage, as the colour does: its
        // alpha is the coverage, which the colour channels are premultiplied by.
        let color_targets = [Some(wgpu::ColorTargetState {
            format: surface_format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let fragment_entry = if lit_mask {
            "fs_lit_mask"
        } else if feedback {
            "fs_feedback"
        } else {
            "fs_main"
        };
        let pipeline = helio_core::shader::create_render_pipeline(
            device,
            wgpu::RenderPipelineDescriptor {
                label: Some(if feedback {
                    "Sprite Scene Feedback Pipeline"
                } else {
                    "Sprite Scene Pipeline"
                }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(quad_vertex_layout())],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment_entry),
                    // The feedback pass draws into no target.
                    targets: if feedback { &[] } else { &color_targets },
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                // The feedback pass attaches the frame's depth only because a
                // pass needs an attachment: no test, no write.
                depth_stencil: feedback.then(helio_mats::feedback::depth_stencil_state),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            },
        );
        pass.scene_overlay = Some(SceneOverlay {
            role,
            feedback_layout,
            pipeline,
            textures_bgl,
            textures_bg: None,
            textures_version: None,
            material_binding,
        });
        pass.redeclare();
        pass
    }

    /// What this pass's ports are, from what it has become.
    fn redeclare(&mut self) {
        let shape = BatchShape {
            target: if self.lit_mask || self.is_feedback() {
                TargetUse::Unused
            } else if self.clear_color.is_some() {
                TargetUse::Clear
            } else {
                TargetUse::Over
            },
            table: self.scene_overlay.is_some(),
            grid: self.grid.is_some(),
            lit_mask: self.lit_mask,
            depth: self.is_feedback(),
        };
        (self.decls, self.io) = declare(self.rows, shape);
    }

    /// Whether this is the overlay's texture feedback pass
    /// ([`Self::scene_feedback`]).
    fn is_feedback(&self) -> bool {
        self.scene_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.role == helio_mats::ProgramRole::Feedback)
    }

    fn mark_data_dirty(&mut self, slot: usize) {
        self.dirty_range = Some(match self.dirty_range {
            Some((s, e)) => (s.min(slot), e.max(slot + 1)),
            None => (slot, slot + 1),
        });
    }

    /// The handle that changes this pass once a graph owns it.
    pub fn control(&self) -> SpriteControl {
        self.control.clone()
    }

    /// Adds a new sprite to the pool. `O(1)` amortized (reuses a freed slot
    /// if one exists). The returned handle stays valid until
    /// [`remove_sprite`](Self::remove_sprite).
    pub fn insert_sprite(&mut self, instance: SpriteInstance) -> SpriteHandle {
        let slot = if let Some(free) = self.free_list.pop() {
            self.slots[free as usize] = instance;
            self.slot_alive[free as usize] = 1;
            free
        } else {
            self.slots.push(instance);
            self.slot_alive.push(1);
            (self.slots.len() - 1) as u32
        };
        self.mark_data_dirty(slot as usize);
        SpriteHandle(slot)
    }

    /// Overwrites a sprite's data in place. `O(1)`; marks only this slot's
    /// byte range dirty for the next `prepare()`.
    pub fn update_sprite(&mut self, handle: SpriteHandle, instance: SpriteInstance) {
        let slot = handle.0 as usize;
        self.slots[slot] = instance;
        self.mark_data_dirty(slot);
    }

    /// Frees a sprite's slot for reuse. Its GPU instance bytes are stale but
    /// never read again (the cull pass skips slots whose alive flag is 0, and
    /// the slot is handed out to the next `insert_sprite`), so the only byte
    /// that must be re-uploaded is the alive flag itself.
    pub fn remove_sprite(&mut self, handle: SpriteHandle) {
        let slot = handle.0 as usize;
        if self.slot_alive[slot] != 0 {
            self.slot_alive[slot] = 0;
            self.free_list.push(handle.0);
            self.mark_data_dirty(slot);
        }
    }

    /// Uploads `rgba8` (must be exactly `width * height * 4` bytes, straight
    /// alpha) as a new layer in the atlas array, growing the array (and
    /// invalidating the cached bind group, rebuilt lazily on the next
    /// `execute()`) if it's out of capacity. Returns the new layer's index
    /// for [`SpriteInstance::with_atlas_layer`].
    ///
    /// Every layer in a texture array must share one width/height — the
    /// first call after construction fixes that size for the pass's
    /// lifetime; subsequent calls with a different `width`/`height` panic.
    /// Pack sprites that don't already share a sheet size into same-size
    /// atlas pages before calling this (a texture-array layer boundary is
    /// not a UV-rect boundary — `uv_rect` still addresses within one layer).
    pub fn add_atlas_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba8: &[u8],
    ) -> u32 {
        assert_eq!(
            rgba8.len() as u32,
            width * height * 4,
            "rgba8 length {} does not match width*height*4 ({width}*{height}*4 = {})",
            rgba8.len(),
            width * height * 4
        );

        if self.atlas_using_fallback {
            self.atlas_width = width;
            self.atlas_height = height;
            self.atlas_layer_capacity = 4;
            self.atlas_layer_count = 0;
            self.atlas_texture =
                create_atlas_array_texture(device, width, height, self.atlas_layer_capacity);
            self.atlas_view = self
                .atlas_texture
                .create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                });
            self.atlas_using_fallback = false;
            self.bind_group = None;
        } else {
            assert_eq!(
                width, self.atlas_width,
                "atlas layer width {width} does not match the array's existing width {} \
                 (all layers in one SpriteBatchPass must share dimensions)",
                self.atlas_width
            );
            assert_eq!(
                height, self.atlas_height,
                "atlas layer height {height} does not match the array's existing height {} \
                 (all layers in one SpriteBatchPass must share dimensions)",
                self.atlas_height
            );
        }

        if self.atlas_layer_count >= self.atlas_layer_capacity {
            self.grow_atlas_array(device, queue);
        }

        let layer = self.atlas_layer_count;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            rgba8,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.atlas_layer_count += 1;
        layer
    }

    fn grow_atlas_array(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let new_capacity = self.atlas_layer_capacity * 2;
        let new_texture =
            create_atlas_array_texture(device, self.atlas_width, self.atlas_height, new_capacity);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Sprite Atlas Array Grow"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &new_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.atlas_width,
                height: self.atlas_height,
                depth_or_array_layers: self.atlas_layer_count,
            },
        );
        queue.submit([encoder.finish()]);

        self.atlas_texture = new_texture;
        self.atlas_view = self
            .atlas_texture
            .create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
        self.atlas_layer_capacity = new_capacity;
        self.bind_group = None;
    }

    /// Escape hatch: replace atlas management entirely with a caller-owned
    /// `D2Array` view (e.g. loaded via a dedicated atlas-packing tool).
    /// `view`/`sampler` must outlive every subsequent `execute()` call until
    /// the next `set_atlas_array`/`add_atlas_layer`.
    ///
    /// The bind group is only valid once the pass can draw, so GPU culling
    /// must be wired via [`use_gpu_culling`](Self::use_gpu_culling) first.
    pub fn set_atlas_array(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) {
        let gpu = self
            .gpu_culling
            .as_ref()
            .expect("set_atlas_array: call use_gpu_culling() first");
        self.bind_group = Some(
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Sprite Batch BG"),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.camera_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self
                            .scene_instances_buf
                            .as_ref()
                            .unwrap_or(&self.instances_buf)
                            .as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: gpu.draw_order_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: self.tiles_buffer(0).as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: self.tiles_buffer(1).as_entire_binding(),
                    },
                ],
            }),
        );
    }

    /// The tilemap words (0) or ranges (1) to bind.
    fn tiles_buffer(&self, which: usize) -> &wgpu::Buffer {
        self.scene_tiles[which]
            .as_ref()
            .map_or(&self.no_tiles, |(buffer, _)| buffer)
    }

    /// Overrides the orthographic view: `center` and `half_extent` in world
    /// units. `half_extent = None` re-derives it from the render target's
    /// pixel dimensions each frame (1 world unit = 1 pixel, origin centered).
    pub fn set_camera(&mut self, center: [f32; 2], half_extent: Option<[f32; 2]>) {
        self.camera_center = center;
        self.camera_half_extent = half_extent;
        self.camera_dirty = true;
    }

    /// `None` disables the clear (loads the existing target contents);
    /// `Some(color)` clears to that color every frame. Defaults to opaque black.
    pub fn set_clear_color(&mut self, color: Option<wgpu::Color>) {
        self.clear_color = color;
    }

    /// Pre-sizes the instance pool's GPU buffers (instance data + alive
    /// flags) to `capacity` slots. The paired cull pass binds these buffers
    /// once at construction and can't follow reallocations, so call this
    /// *before* inserting all the sprites the pool will ever hold, and before
    /// wiring [`use_gpu_culling`](Self::use_gpu_culling). Inserting more
    /// sprites than a reserved capacity once culling is wired panics in
    /// `prepare()`.
    pub fn reserve(&mut self, device: &wgpu::Device, capacity: usize) {
        if capacity <= self.instances_capacity && capacity <= self.alive_capacity {
            return;
        }
        self.instances_capacity = capacity.max(self.instances_capacity);
        self.alive_capacity = capacity.max(self.alive_capacity);
        self.instances_buf = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Instance Storage"),
            size: INSTANCE_STRIDE * self.instances_capacity as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        self.alive_buf = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Alive Flags"),
            size: 4 * self.alive_capacity as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        self.bind_group = None;
        self.dirty_range = (!self.slots.is_empty()).then_some((0, self.slots.len()));
    }

    /// The instance-data storage buffer, for handing to
    /// `helio-pass-sprite-cull`'s `SpriteCullPass::new` before wiring its
    /// outputs in via [`use_gpu_culling`](Self::use_gpu_culling).
    pub fn instances_buffer(&self) -> Arc<wgpu::Buffer> {
        self.instances_buf.clone()
    }

    /// The parallel alive-flags storage buffer (`u32` per slot, 1 = alive),
    /// for handing to `helio-pass-sprite-cull`'s `SpriteCullPass::new`.
    pub fn alive_buffer(&self) -> Arc<wgpu::Buffer> {
        self.alive_buf.clone()
    }

    /// Hands the pass the cull/sort pass's outputs: a `draw_order_buf`
    /// (GPU-written, radix-sorted slot indices) and an `indirect_buf`
    /// (`DrawIndexedIndirectArgs` whose `instance_count` the cull pass writes
    /// each frame). After this, `prepare()` no longer does any CPU culling or
    /// sorting and `execute()` issues a single `draw_indexed_indirect` — the
    /// CPU never learns the visible count.
    pub fn use_gpu_culling(
        &mut self,
        draw_order_buf: Arc<wgpu::Buffer>,
        indirect_buf: Arc<wgpu::Buffer>,
    ) {
        self.gpu_culling = Some(GpuCulling {
            draw_order_buf,
            indirect_buf,
        });
        self.bind_group = None;
    }

    /// Sprites currently alive in the pool (inserted, not yet removed).
    pub fn sprite_count(&self) -> usize {
        self.slots.len() - self.free_list.len()
    }
}

/// The quad's vertex buffer layout (position, UV).
fn quad_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<QuadVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
        ],
    }
}

/// The scene overlay shader, resized to this platform's texture table, as
/// the decal pass does: the 256-entry native table resized to the material
/// tier, or individual bindings where `binding_array` is unavailable.
pub fn scene_overlay_source(
    material_binding: helio_mats::MaterialBindingConfig,
    role: helio_mats::ProgramRole,
) -> String {
    let text = helio_core::shader::source_text(
        "Sprite Scene",
        helio_core::include_wgsl!("../shaders/sprite_scene.wgsl"),
    );
    let text = match role {
        // The overlay records nothing (`helio_mats::without_texture_demand`).
        helio_mats::ProgramRole::Shading => helio_mats::without_texture_demand(&text),
        // The demand snippet goes in here: the program records.
        helio_mats::ProgramRole::Feedback => helio_mats::inline_texture_demand(&text),
    };
    material_binding.lower_scene_texture_table(&text)
}

fn create_atlas_array_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    layers: u32,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Sprite Atlas Array"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ATLAS_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl RenderPass for SpriteBatchPass {
    fn ports(&self) -> &[PortDecl] {
        &self.decls
    }

    fn set_editor_mode(&mut self, enabled: bool) {
        if self.editor != enabled {
            self.editor = enabled;
            self.camera_dirty = true;
        }
    }

    fn name(&self) -> &'static str {
        if self.lit_mask {
            "SpriteBatchLitMask"
        } else if self.is_feedback() {
            "SpriteBatchFeedback"
        } else {
            "SpriteBatch"
        }
    }

    /// The scene overlay is a member while some `"sprite_instances"` row is
    /// live; a pass drawing its own sprites always is.
    fn is_member(&mut self, scene: &mut helio_core::SceneContent<'_>) -> bool {
        if self.lit_mask {
            return scene.holds_rows(helio_frame_api::canvas::MASK_USERS.name());
        }
        // A layer that clears the image is a member while empty too: an empty
        // 2D world is still the background.
        self.scene_overlay.is_none()
            || self.clear_color.is_some()
            || scene.holds_rows(self.rows.name())
    }

    fn render_pass_descriptor<'a>(
        &'a self,
        ctx: &DescriptorContext<'a>,
        storage: &'a mut helio_core::RenderFrameStorage,
    ) -> Option<wgpu::RenderPassDescriptor<'a>> {
        if let Some(depth) = self.io.depth {
            // A render the pass does not run in opens no render pass at all.
            let table = self.io.table.and_then(|port| ctx.ports.try_value(port));
            if helio_mats::feedback::skips(ctx.ports.texture(depth), table.as_deref()) {
                return None;
            }
            // No target: the frame's depth, read-only, is the one attachment a
            // pass needs (the sprites are tested against nothing).
            return Some(wgpu::RenderPassDescriptor {
                label: Some("Sprite Batch Feedback Pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(helio_mats::feedback::depth_attachment(
                    ctx.ports.view(depth),
                )),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        if let Some(mask) = self.io.lit_mask {
            let attachments: &'a [Option<wgpu::RenderPassColorAttachment<'a>>] = storage
                .retain_boxed_slice(Box::new([Some(wgpu::RenderPassColorAttachment {
                    view: ctx.ports.view(mask),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Layer 0, lit: what no sprite covers.
                        load: ctx.load_op(mask, wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })]));
            return Some(wgpu::RenderPassDescriptor {
                label: Some("Sprite Batch Lit Mask Pass"),
                color_attachments: attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        // 2D sprites are alpha-blended and GPU-sorted (see `SpriteInstance::depth`)
        // — no depth attachment. `Box::leak` here matches the convention used by
        // every other executor-managed pass: the descriptor only needs to live
        // for this frame's `execute()` call, and the executor drops it before
        // the next `render_pass_descriptor()`.
        let load = match self.clear_color {
            Some(color) => wgpu::LoadOp::Clear(color),
            None => wgpu::LoadOp::Load,
        };
        let attachments: &'a [Option<wgpu::RenderPassColorAttachment<'a>>] = storage
            .retain_boxed_slice(Box::new([Some(wgpu::RenderPassColorAttachment {
                view: ctx.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })]));
        Some(wgpu::RenderPassDescriptor {
            label: Some("Sprite Batch Pass"),
            color_attachments: attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    fn prepare(&mut self, ctx: &PrepareContext) -> Result<()> {
        for command in self.control.take() {
            match command {
                SpriteCommand::Update(handle, instance) => self.update_sprite(handle, instance),
                SpriteCommand::Camera(center, half) => self.set_camera(center, half),
            }
        }
        if ctx.width != self.last_width || ctx.height != self.last_height {
            self.last_width = ctx.width;
            self.last_height = ctx.height;
            self.camera_dirty = true;
        }

        if self.follows_view {
            let (center, half) = ctx.camera_data.orthographic_xy_rect();
            let origin = [ctx.world_origin.x as f32, ctx.world_origin.y as f32];
            if self.camera_center != center
                || self.camera_half_extent != Some(half)
                || self.frame_origin != origin
            {
                self.frame_origin = origin;
                self.camera_center = center;
                self.camera_half_extent = Some(half);
                self.camera_dirty = true;
            }
        }
        if let (Some(grid), true) = (self.grid.as_mut(), self.follows_view) {
            if let Some(half) = self.camera_half_extent {
                // The grid's lines and axes are the world's, not the
                // frame's: its rectangle is absolute.
                let [x, y] = self.camera_center;
                let [ox, oy] = self.frame_origin;
                let guides = self.io.guides.map(|port| ctx.value(port));
                let settings = self.io.world_settings.and_then(|port| ctx.rows(port));
                grid.prepare(ctx, guides.as_deref(), settings, [x + ox, y + oy], half);
            }
        }
        if self.camera_dirty {
            self.camera_dirty = false;
            let half_extent = self
                .camera_half_extent
                .unwrap_or([ctx.width as f32 * 0.5, ctx.height as f32 * 0.5]);
            let [cx, cy] = self.camera_center;
            let [hx, hy] = half_extent;
            // Y-up world space; a Y-down convention would swap `cy - hy`/`cy + hy`.
            let view_proj = glam::camera::rh::proj::directx::orthographic(
                cx - hx,
                cx + hx,
                cy - hy,
                cy + hy,
                -1.0,
                1.0,
            );
            let uniform = SpriteCamera {
                view_proj: view_proj.to_cols_array_2d(),
                parallax: [if self.editor { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0],
            };
            ctx.write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&uniform));
        }

        if let Some((words, ranges)) = self.io.tiles {
            for (held, port) in self.scene_tiles.iter_mut().zip([words, ranges]) {
                let now = ctx.rows(port);
                let now = now.as_ref();
                if held.as_ref().map(|(_, epoch)| *epoch) != now.map(|handle| handle.epoch) {
                    *held = now.map(|handle| (handle.buffer.clone(), handle.epoch));
                    self.bind_group = None;
                }
            }
        }

        let scene_instances = ctx.rows(self.io.rows);
        let scene_instances = scene_instances.as_ref();
        let scene_epoch = scene_instances.map(|handle| handle.epoch);
        if self.scene_instances_epoch != scene_epoch {
            self.scene_instances_buf = scene_instances.map(|handle| handle.buffer.clone());
            self.scene_instances_epoch = scene_epoch;
            self.bind_group = None;
        }

        // SceneDB rows are authoritative and already mirrored by the frontend.
        // Do not upload or grow the obsolete renderer-local pool on this path.
        if self.scene_instances_buf.is_some() {
            return Ok(());
        }

        // ── Delta-upload instance + alive-flag data ────────────────────────
        // No CPU culling or sorting happens here (or anywhere) — the paired
        // `SpriteCullPass` does that on the GPU from these two buffers.
        if self.slots.len() > self.instances_capacity {
            if self.gpu_culling.is_some() {
                panic!(
                    "SpriteBatchPass: pool grew to {} sprites but GPU-culling buffers are reserved for {} slots. \
                     Insert all sprites and call `reserve()` before `use_gpu_culling()` (or reserve more)",
                    self.slots.len(),
                    self.instances_capacity
                );
            }
            self.instances_capacity = (self.slots.len() * 2).max(self.instances_capacity * 2);
            self.instances_buf = Arc::new(ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Sprite Instance Storage"),
                size: INSTANCE_STRIDE * self.instances_capacity as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.alive_buf = Arc::new(ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Sprite Alive Flags"),
                size: 4 * self.instances_capacity as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.bind_group = None; // buffer identity changed
            self.dirty_range = (!self.slots.is_empty()).then_some((0, self.slots.len()));
        }
        if let Some((start, end)) = self.dirty_range.take() {
            ctx.write_buffer(
                &self.instances_buf,
                start as u64 * INSTANCE_STRIDE,
                bytemuck::cast_slice(&self.slots[start..end]),
            );
            ctx.write_buffer(
                &self.alive_buf,
                start as u64 * 4,
                bytemuck::cast_slice(&self.slot_alive[start..end]),
            );
        }

        Ok(())
    }

    fn execute(&mut self, ctx: &mut PassContext) -> Result<()> {
        if self.gpu_culling.is_none() {
            // The feedback pass takes what the overlay's node published.
            self.gpu_culling = self.shared_culling.as_ref().and_then(SharedCulling::get);
        }
        let Some(gpu) = self.gpu_culling.as_ref() else {
            return Ok(());
        };

        if self.bind_group.is_none() {
            self.bind_group = Some(
                ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Sprite Batch BG"),
                    layout: &self.bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.camera_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: self
                                .scene_instances_buf
                                .as_ref()
                                .unwrap_or(&self.instances_buf)
                                .as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: gpu.draw_order_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: self.tiles_buffer(0).as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: self.tiles_buffer(1).as_entire_binding(),
                        },
                    ],
                }),
            );
        }

        let Some(mut rp) = ctx.render_cmds() else {
            return Ok(());
        };
        // The world's floor goes under every sprite.
        if let Some(grid) = self.grid.as_ref() {
            grid.draw(&mut rp);
        }
        if let Some(overlay) = self.scene_overlay.as_mut() {
            // The scene's texture table, published every frame by the materials.
            let Some(table) = self.io.table.and_then(|port| ctx.try_value(port)) else {
                return Ok(());
            };
            let views = table.view_refs();
            let textures = table.bindings(&views);
            if overlay.role == helio_mats::ProgramRole::Feedback
                && helio_mats::feedback::skips(
                    self.io.depth.and_then(|port| ctx.texture(port)).as_ref(),
                    Some(&table),
                )
            {
                // Not a render the feedback pass runs in (its cadence, off, or a
                // multiview frame).
                return Ok(());
            }
            if overlay.textures_version != Some(textures.version) || overlay.textures_bg.is_none() {
                let mut entries = Vec::new();
                overlay.material_binding.append_bind_group_entries(
                    &mut entries,
                    0,
                    textures.texture_views,
                    textures.sampler,
                    textures.entries,
                    textures.graph_textures,
                );
                if overlay.role == helio_mats::ProgramRole::Feedback {
                    overlay.material_binding.append_demand_bind_group_entry(
                        &mut entries,
                        0,
                        textures.demand,
                    );
                }
                overlay.textures_bg =
                    Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Sprite Scene Textures BG"),
                        layout: &overlay.textures_bgl,
                        entries: &entries,
                    }));
                overlay.textures_version = Some(textures.version);
            }
            if overlay.role == helio_mats::ProgramRole::Feedback {
                // A fraction of the frame's resolution, each pixel standing
                // for one texel of its block this frame
                // (`helio_mats::feedback`): a sprite of a few pixels is met
                // within a cycle of frames.
                let [x, y, width, height] = helio_mats::feedback::viewport_for(
                    overlay.feedback_layout,
                    ctx.width,
                    ctx.height,
                    textures.feedback_origin,
                );
                rp.set_viewport(x, y, width, height, 0.0, 1.0);
                helio_mats::feedback::note_drawn_at(Some(&table), overlay.feedback_layout.divisor);
            }
            rp.set_pipeline(&overlay.pipeline);
            rp.set_bind_group(1, overlay.textures_bg.as_ref().unwrap(), &[]);
        } else {
            rp.set_pipeline(&self.pipeline);
        }
        rp.set_bind_group(0, self.bind_group.as_ref().unwrap(), &[]);
        rp.set_vertex_buffer(0, self.quad_vertex_buf.slice(..));
        rp.set_index_buffer(self.quad_index_buf.slice(..), wgpu::IndexFormat::Uint16);
        rp.draw_indexed_indirect(&gpu.indirect_buf, 0);

        Ok(())
    }
}
