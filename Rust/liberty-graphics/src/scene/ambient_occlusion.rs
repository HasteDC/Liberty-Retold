use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec4};

use crate::AntiAliasing;
use crate::interop::{GpuContext, Recorder, Viewport};
use crate::scene::{Dispatch, looks_of};
use crate::shaders::ShaderCode;
use crate::world_image::WorldImage;

const HALF_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const LEFT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ViewConstants {
    looks: Vec4,
    range: [f32; 2],
    size: [f32; 2],
}

/** Draws a whole picture. */
struct Picture {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
}

/** Takes the light from all sides away where it does not get to, in corners and recesses. The world has to say in its alpha how
much of what is seen is such light. */
pub(crate) struct AmbientOcclusion {
    constants: wgpu::Buffer,
    work: Vec<Dispatch>,
    /** Works out what is left of each pixel, and multiplies the world with it. */
    left: Picture,
    left_view: wgpu::TextureView,
    darken: Picture,
}

impl AmbientOcclusion {
    /** For a world and its depth, which shaders have to be able to read, and a frame of this size. */
    pub fn new(
        context: &GpuContext,
        world: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        frame: [u32; 2],
    ) -> Option<Self> {
        context.computes().then_some(())?;
        context.attempt("ambient occlusion", || {
            Self::build(context, world, depth, anti_aliasing, frame)
        })
    }

    fn build(
        context: &GpuContext,
        world: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        frame: [u32; 2],
    ) -> Self {
        let device = &context.device;
        let samples = anti_aliasing.samples();
        let constants = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ambient occlusion"),
            size: size_of::<ViewConstants>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("AmbientOcclusion"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("AmbientOcclusion").into()),
        });
        let texture = |size: [u32; 2], format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("ambient occlusion"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let half = frame.map(|length| (length / 2).max(1));
        let [distances, rough, smooth] =
            [(); 3].map(|_| texture(half, HALF_FORMAT, wgpu::TextureUsages::STORAGE_BINDING));
        let left_view = texture(frame, LEFT_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let depth = WorldImage::readable(depth);
        let view = || wgpu::BindGroupEntry {
            binding: 0,
            resource: constants.as_entire_binding(),
        };
        let read = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let scale = [("world_scale", anti_aliasing.scale() as f64)];
        let (find, leave) = if samples > 1 {
            ("distance_samples_main", "left_samples_pixel_main")
        } else {
            ("distance_main", "left_pixel_main")
        };
        // Only what reads the world itself has to know how much larger it is.
        let scale_if_single: &[(&str, f64)] = if samples > 1 { &[] } else { &scale };
        let dispatch = |step, bound| Dispatch::new(device, &module, step, bound, half);
        let work = vec![
            dispatch(
                (find, scale_if_single),
                vec![view(), read(2, &depth), read(3, &distances)],
            ),
            dispatch(
                ("openness_main", &[]),
                vec![view(), read(3, &rough), read(4, &distances)],
            ),
            dispatch(
                ("smooth_main", &[]),
                vec![read(3, &smooth), read(4, &distances), read(5, &rough)],
            ),
        ];
        let picture = |(entry_point, constants): (&str, &[(&str, f64)]),
                       bound: Vec<_>,
                       samples: u32,
                       format: wgpu::TextureFormat,
                       blend: Option<wgpu::BlendState>| {
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("screen_vertex_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants,
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            });
            Picture {
                group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(entry_point),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &bound,
                }),
                pipeline,
            }
        };
        let left = picture(
            (leave, scale_if_single),
            vec![
                view(),
                read(1, world),
                read(2, &depth),
                read(4, &distances),
                read(5, &smooth),
            ],
            1,
            LEFT_FORMAT,
            None,
        );
        let darken = picture(
            ("darken_pixel_main", &scale),
            vec![read(6, &left_view)],
            samples,
            WorldImage::HIGH_RANGE_FORMAT,
            Some(Self::MULTIPLY),
        );
        Self {
            constants,
            work,
            left,
            left_view,
            darken,
        }
    }

    /** Multiplies the colour of the world and leaves its alpha. */
    const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::Src,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    };

    /** Darkens a world of this size, which has been drawn with this projection. */
    pub fn draw(
        &self,
        recorder: &mut Recorder,
        projection: Mat4,
        viewport: &Viewport,
        world: (&wgpu::TextureView, [u32; 2]),
    ) {
        let (world, size) = world;
        let scale = recorder.scale();
        let frame = size.map(|length| length as f32 / scale);
        let span = viewport.max_depth - viewport.min_depth;
        let constants = ViewConstants {
            looks: looks_of(projection, viewport, frame),
            range: [
                viewport.min_depth + span * projection.z_axis.z,
                span * projection.w_axis.z,
            ],
            size: frame,
        };
        let queue = recorder.context.queue.clone();
        queue.write_buffer(&self.constants, 0, bytemuck::bytes_of(&constants));
        recorder.compute("ambient occlusion", |pass| {
            for dispatch in &self.work {
                dispatch.run(pass);
            }
        });
        let frame = frame.map(|length| length as u32);
        for (picture, target, size, part) in [
            (&self.left, &self.left_view, frame, None),
            (&self.darken, world, size, Some(viewport)),
        ] {
            recorder.draw_picture(target, size, part, |pass| {
                pass.set_pipeline(&picture.pipeline);
                pass.set_bind_group(0, &picture.group, &[]);
                pass.draw(0..3, 0..1);
            });
        }
    }
}
