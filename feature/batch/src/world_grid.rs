//! The 2D world's background and grid ([`WorldGrid`]): drawn by a world
//! layer's pass right after it clears the image and before its sprites, so it
//! reads as the world's floor, not as something placed in it. The level's
//! settings (`"world2d_rows"`: background colour, grid on or off) are read by
//! the shader itself. See `world_grid.wgsl`.

use bytemuck::{Pod, Zeroable};
use helio_core::BufferKey;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GridUniform {
    centre: [f32; 2],
    half: [f32; 2],
    /// The editor's snap step, 0 for none.
    snap_step: f32,
    /// 0 while the editor's grid is off.
    shown: u32,
    _pad: [u32; 2],
}

/// A fullscreen background and grid over the world rectangle a layer shows.
pub struct WorldGrid {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    bind_group: Option<wgpu::BindGroup>,
    buffer: wgpu::Buffer,
    /// The all-zero settings row bound while the scene publishes none.
    no_settings: wgpu::Buffer,
    /// The scene's settings rows and their epoch.
    settings: Option<(u64, wgpu::Buffer)>,
    written: Option<GridUniform>,
}

impl WorldGrid {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let shader = helio_core::shader::module(
            device,
            "Sprite World Grid Shader",
            helio_core::include_wgsl!("../shaders/world_grid.wgsl"),
        );
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Sprite World Grid BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite World Grid Uniform"),
            size: std::mem::size_of::<GridUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // A new buffer is zeroed: no settings.
        let no_settings = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite World Grid No Settings"),
            size: std::mem::size_of::<crate::World2DRow>() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Sprite World Grid PL"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = helio_core::shader::create_render_pipeline(
            device,
            wgpu::RenderPipelineDescriptor {
                label: Some("Sprite World Grid Pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            },
        );
        Self {
            pipeline,
            bgl,
            bind_group: None,
            buffer,
            no_settings,
            settings: None,
            written: None,
        }
    }

    /// The world rectangle the layer shows this frame, and the level's
    /// settings rows as the scene publishes them.
    pub(crate) fn prepare(
        &mut self,
        ctx: &helio_core::PrepareContext,
        centre: [f32; 2],
        half: [f32; 2],
    ) {
        let guides = ctx.registry.get(helio_core::resource_keys::editor_guides());
        let now = GridUniform {
            centre,
            half,
            snap_step: guides.map_or(0.0, |g| g.grid_step),
            shown: u32::from(guides.is_none_or(|g| g.grid)),
            _pad: [0; 2],
        };
        if self.written.as_ref().map(bytemuck::bytes_of) != Some(bytemuck::bytes_of(&now)) {
            ctx.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&now));
            self.written = Some(now);
        }
        let published = ctx.scene_buffers.get(BufferKey::of(crate::WORLD2D_ROWS));
        if self.settings.as_ref().map(|(epoch, _)| *epoch) != published.map(|h| h.epoch) {
            self.settings = published.map(|h| (h.epoch, h.buffer.clone()));
            self.bind_group = None;
        }
        if self.bind_group.is_none() {
            let settings = self
                .settings
                .as_ref()
                .map_or(&self.no_settings, |(_, buffer)| buffer);
            self.bind_group = Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Sprite World Grid BG"),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: settings.as_entire_binding(),
                    },
                ],
            }));
        }
    }

    pub(crate) fn draw(&self, pass: &mut helio_core::RenderCmds<'_>) {
        let Some(bind_group) = self.bind_group.as_ref() else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
