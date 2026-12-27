use std::collections::HashMap;
use std::num::NonZeroU64;

use glam::Mat4;

use crate::interop::GpuContext;
use crate::shaders::ShaderCode;

/** Something that was drawn, kept to be drawn once more from elsewhere. It holds until the next submission. */
pub(crate) struct KeptDraw {
    pub pipeline: wgpu::RenderPipeline,
    pub constants: wgpu::BindGroup,
    pub constant_offsets: [u32; 4],
    pub textures: wgpu::BindGroup,
    pub vertices: (wgpu::Buffer, u64),
    pub defaults: wgpu::Buffer,
    pub indices: Option<(wgpu::Buffer, u64)>,
    pub first: u32,
    pub count: u32,
    pub base_vertex: i32,
}

impl KeptDraw {
    /** Draws it into a pass whose bind group 2 says from where. */
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.constants, &self.constant_offsets);
        pass.set_bind_group(1, &self.textures, &[]);
        pass.set_vertex_buffer(0, self.vertices.0.slice(self.vertices.1..));
        pass.set_vertex_buffer(1, self.defaults.slice(..));
        match &self.indices {
            Some((buffer, offset)) => {
                pass.set_index_buffer(buffer.slice(*offset..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(self.first..self.first + self.count, self.base_vertex, 0..1);
            }
            None => pass.draw(0..self.count, 0..1),
        }
    }
}

/** The views something is drawn from once more, each a matrix from the space of the camera to the target. */
pub(crate) struct ReplayViews {
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    stride: u32,
}

impl ReplayViews {
    pub fn new(device: &wgpu::Device, count: u32) -> Self {
        const SIZE: u64 = size_of::<Mat4>() as u64;
        let stride =
            (SIZE as u32).next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("replay views"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(SIZE),
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("replay views"),
            size: stride as u64 * count as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("replay views"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: NonZeroU64::new(SIZE),
                }),
            }],
        });
        Self {
            layout,
            group,
            buffer,
            stride,
        }
    }

    pub fn write(&self, queue: &wgpu::Queue, view: u32, clip_from_view: &Mat4) {
        queue.write_buffer(
            &self.buffer,
            self.offset(view) as u64,
            bytemuck::bytes_of(clip_from_view),
        );
    }

    pub fn offset(&self, view: u32) -> u32 {
        view * self.stride
    }
}

/** What a pipeline that draws something once more depends on. */
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ReplayKey {
    pub vertex_format: liberty_platform::VertexFormat,
    pub topology: wgpu::PrimitiveTopology,
    pub blend: Option<wgpu::BlendState>,
}

/** Draws the sky once more, into the faces of a cube map. */
pub(crate) struct ReplayPipelines {
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    pipelines: HashMap<ReplayKey, wgpu::RenderPipeline>,
}

impl ReplayPipelines {
    pub fn new(
        context: &GpuContext,
        constants: &wgpu::BindGroupLayout,
        textures: &wgpu::BindGroupLayout,
        views: &wgpu::BindGroupLayout,
    ) -> Self {
        let device = &context.device;
        Self {
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Replay"),
                source: wgpu::ShaderSource::Wgsl(ShaderCode::load("Replay").into()),
            }),
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("replay"),
                bind_group_layouts: &[Some(constants), Some(textures), Some(views)],
                immediate_size: 0,
            }),
            pipelines: HashMap::new(),
        }
    }

    pub fn get(
        &mut self,
        device: &wgpu::Device,
        key: ReplayKey,
        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let strip = key.topology == wgpu::PrimitiveTopology::TriangleStrip;
        self.pipelines
            .entry(key)
            .or_insert_with(|| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("replay"),
                    layout: Some(&self.layout),
                    vertex: wgpu::VertexState {
                        module: &self.module,
                        entry_point: Some("replay_vertex_main"),
                        compilation_options: Default::default(),
                        buffers,
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &self.module,
                        entry_point: Some("pixel_main"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: key.blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: key.topology,
                        strip_index_format: strip.then_some(wgpu::IndexFormat::Uint16),
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .clone()
    }
}
