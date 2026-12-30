//! The 2D world's sprites in the editor's selection mask
//! ([`helio_frame_api::Phase::SelectionMask`]), for the selection outline: a
//! drawer that fills the mask with the quads of the sprites whose owner is
//! selected. See `selection_mask.wgsl`. Outside the editor it records nothing.

use bytemuck::{Pod, Zeroable};
use helio_core::graph::ports::{Buffer, Io, Port, PortDecl, Texture};
use helio_core::graph::DescriptorContext;
use helio_core::{
    BufferContract, PassContext, PortReads, PrepareContext, RenderPass, Result as HelioResult,
};
use helio_frame_api::selection::{MASK_DEPTH, MASK_OWNER, OBJECT_REMOTE_SELECTED, OBJECT_SELECTED};

use crate::SpriteRow;

/// The join's component owner rows (`pulsar_scene_model::ComponentOwner`:
/// owner index, generation, enabled).
const COMPONENT_OWNERS: BufferContract<[u32; 3]> = BufferContract::new("component_owners");

/// The selection mask drawer's ports.
#[derive(Clone, Copy)]
pub struct SelectionPorts {
    rows: Port<Buffer>,
    owners: Port<Buffer>,
    selected: Port<Buffer>,
    remote: Port<Buffer>,
    depth: Port<Texture>,
    owner: Port<Texture>,
}

impl SelectionPorts {
    pub fn declare(io: &mut Io, rows: BufferContract<SpriteRow>) -> Self {
        Self {
            rows: io.scene(rows),
            owners: io.scene(COMPONENT_OWNERS),
            selected: io.scene(OBJECT_SELECTED),
            remote: io.scene(OBJECT_REMOTE_SELECTED),
            depth: io.draw("selection_depth", MASK_DEPTH),
            owner: io.draw("selection_owner", MASK_OWNER),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Camera {
    view_proj: [[f32; 4]; 4],
    parallax: [f32; 4],
}

/// Draws the selected 2D sprites into the selection mask.
pub struct SpriteSelectionMaskPass {
    editor: bool,
    decls: Vec<PortDecl>,
    io: SelectionPorts,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    camera: wgpu::Buffer,
    /// The epochs of the four scene buffers the bind group was made for.
    no_remote: wgpu::Buffer,
    bound: Option<([u64; 4], wgpu::BindGroup)>,
    instances: u32,
}

impl SpriteSelectionMaskPass {
    /// A drawer over the placed sprite rows `rows` (the 2D world's).
    pub fn new(device: &wgpu::Device, rows: BufferContract<SpriteRow>) -> Self {
        let shader = helio_core::shader::module_with(
            device,
            "Sprite Selection Mask Shader",
            helio_core::include_wgsl!("../shaders/selection_mask.wgsl"),
            &[
                helio_pass_sprite_cull::SPRITE_INSTANCE_SNIPPET,
                helio_scene_join::SCENE_JOIN_COMMON_SNIPPET,
            ],
        );
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Sprite Selection Mask BGL"),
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
                storage(1),
                storage(2),
                storage(3),
                storage(4),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Sprite Selection Mask PL"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = helio_core::shader::create_render_pipeline(
            device,
            wgpu::RenderPipelineDescriptor {
                label: Some("Sprite Selection Mask Pipeline"),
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
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::R32Uint,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(helio_core::depth::NEARER_EQUAL),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            },
        );
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Selection Mask Camera"),
            size: std::mem::size_of::<Camera>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut io = Io::default();
        let ports = SelectionPorts::declare(&mut io, rows);
        let (decls, io) = (io.into_ports(), ports);
        // Bound where no remote rows are published: every object reads as not selected remotely.
        let no_remote = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite Selection No Remote Rows"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        Self {
            editor: false,
            decls,
            io,
            pipeline,
            bgl,
            camera,
            no_remote,
            bound: None,
            instances: 0,
        }
    }
}

impl RenderPass for SpriteSelectionMaskPass {
    fn name(&self) -> &'static str {
        "SpriteSelectionMask"
    }

    fn ports(&self) -> &[PortDecl] {
        &self.decls
    }

    fn set_editor_mode(&mut self, enabled: bool) {
        self.editor = enabled;
    }

    /// A member only in the editor: outside it the selection mask phase
    /// (the clear, every kind's mask drawer and the outline) records nothing,
    /// and all of them leave together, so the mask has no reader left.
    fn is_member(&mut self, _scene: &mut helio_core::SceneContent<'_>) -> bool {
        self.editor
    }

    fn prepare(&mut self, ctx: &PrepareContext) -> HelioResult<()> {
        if !self.editor {
            return Ok(());
        }
        let (centre, half) = ctx.camera_data.orthographic_xy_rect();
        let view_proj = glam::camera::rh::proj::directx::orthographic(
            centre[0] - half[0],
            centre[0] + half[0],
            centre[1] - half[1],
            centre[1] + half[1],
            -1.0,
            1.0,
        );
        let camera = Camera {
            view_proj: view_proj.to_cols_array_2d(),
            parallax: [0.0; 4],
        };
        ctx.write_buffer(&self.camera, 0, bytemuck::bytes_of(&camera));
        Ok(())
    }

    fn render_pass_descriptor<'a>(
        &'a self,
        ctx: &DescriptorContext<'a>,
        storage: &'a mut helio_core::RenderFrameStorage,
    ) -> Option<wgpu::RenderPassDescriptor<'a>> {
        if !self.editor {
            return None;
        }
        let color_attachments: &'a [Option<wgpu::RenderPassColorAttachment<'a>>] = storage
            .retain_boxed_slice(Box::new([Some(wgpu::RenderPassColorAttachment {
                view: ctx.ports.view(self.io.owner),
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: ctx.load_op(self.io.owner, wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })]));
        Some(wgpu::RenderPassDescriptor {
            label: Some("Sprite Selection Mask"),
            color_attachments,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: ctx.ports.view(self.io.depth),
                depth_ops: Some(wgpu::Operations {
                    load: ctx.load_op(self.io.depth, helio_core::depth::CLEAR),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    fn execute(&mut self, ctx: &mut PassContext) -> HelioResult<()> {
        if !self.editor {
            return Ok(());
        }
        let (Some(instances), Some(owners), Some(selected)) = (
            ctx.rows(self.io.rows),
            ctx.rows(self.io.owners),
            ctx.rows(self.io.selected),
        ) else {
            return Ok(());
        };
        let remote = ctx.rows(self.io.remote);
        let epochs = [
            instances.epoch,
            owners.epoch,
            selected.epoch,
            remote.as_ref().map_or(0, |handle| handle.epoch),
        ];
        if self.bound.as_ref().is_none_or(|(held, _)| *held != epochs) {
            let group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Sprite Selection Mask BG"),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.camera.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: instances.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: owners.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: selected.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: remote
                            .as_ref()
                            .map_or(&self.no_remote, |handle| &handle.buffer)
                            .as_entire_binding(),
                    },
                ],
            });
            self.bound = Some((epochs, group));
            self.instances = (instances.buffer.size() / 80) as u32;
        }
        let Some((_, group)) = self.bound.as_ref() else {
            return Ok(());
        };
        if self.instances == 0 {
            return Ok(());
        }
        let Some(mut rp) = ctx.render_cmds() else {
            return Ok(());
        };
        rp.set_pipeline(&self.pipeline);
        rp.set_bind_group(0, group, &[]);
        rp.draw(0..6, 0..self.instances);
        Ok(())
    }
}
