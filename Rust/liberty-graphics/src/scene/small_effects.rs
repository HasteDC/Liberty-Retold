use std::cell::Cell;

use crate::AntiAliasing;
use crate::graphics_device::DEPTH_FORMAT;
use crate::interop::{GpuContext, Recorder, Viewport, next_resource_id};
use crate::shaders::ShaderCode;
use crate::world_image::WorldImage;

/** An image of effects that is smaller than the world, with the depth of the world as small. */
struct SmallImage {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    depth_group: (u64, wgpu::BindGroup),
    shrink: (wgpu::RenderPipeline, wgpu::BindGroup),
    lay: (wgpu::RenderPipeline, wgpu::BindGroup),
    size: [u32; 2],
    /** Whether it has the depth of the world that is being drawn, and whether something is drawn into it. */
    has_depth: Cell<bool>,
    is_drawn: Cell<bool>,
}

/** Images for effects that lose nothing to be seen if they are drawn smaller. */
pub(crate) struct SmallEffects {
    images: Vec<SmallImage>,
}

impl SmallEffects {
    /** Every step halves the image once more. */
    pub const STEPS: u32 = 2;

    /** For a world of this size. None if shaders cannot read its depth or the device fails to make them. */
    pub fn new(
        context: &GpuContext,
        world_depth: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        size: [u32; 2],
    ) -> Option<Self> {
        context.attempt("smaller images for effects", || {
            let device = &context.device;
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("SmallEffects"),
                source: wgpu::ShaderSource::Wgsl(ShaderCode::load("SmallEffects").into()),
            });
            let world_depth = WorldImage::readable(world_depth);
            let make = |step| {
                let pixels = 1u32 << step;
                let size = size.map(|length: u32| length.div_ceil(pixels));
                SmallImage::new(context, &module, &world_depth, anti_aliasing, size, pixels)
            };
            Self {
                images: (1..=Self::STEPS).map(make).collect(),
            }
        })
    }

    fn image(&self, step: u32) -> &SmallImage {
        &self.images[step as usize - 1]
    }

    pub fn begin_world(&self) {
        for image in &self.images {
            image.has_depth.set(false);
            image.is_drawn.set(false);
        }
    }

    /** Has the next draws go into the image of this step. `scale` is how many pixels of the world one of the frame has. */
    pub fn begin(&self, recorder: &mut Recorder, step: u32, scale: u32) {
        let image = self.image(step);
        if !image.has_depth.replace(true) {
            recorder.draw_depth(&image.depth, |pass| {
                pass.set_pipeline(&image.shrink.0);
                pass.set_bind_group(0, &image.shrink.1, &[]);
                pass.draw(0..3, 0..1);
            });
        }
        recorder.set_targets(
            Some(image.color.clone()),
            WorldImage::HIGH_RANGE_FORMAT,
            Some(image.depth.clone()),
            1,
            scale as f32 / (1 << step) as f32,
            image.size,
        );
        if !image.is_drawn.replace(true) {
            recorder.clear_whole(Some(wgpu::Color::BLACK), None);
        }
    }

    /** The depth of the world in the image of this step, for shaders. */
    pub fn depth(&self, step: u32) -> &(u64, wgpu::BindGroup) {
        &self.image(step).depth_group
    }

    /** Lays what is in the image of this step over the world, whose targets have to be set. */
    pub fn lay(&self, recorder: &mut Recorder, step: u32, world: &WorldImage) {
        let image = self.image(step);
        if !image.is_drawn.take() {
            return;
        }
        let scale = recorder.scale();
        let whole = Viewport {
            width: world.size[0] as f32 / scale,
            height: world.size[1] as f32 / scale,
            ..Viewport::default()
        };
        recorder.draw_picture(&world.color, world.size, Some(&whole), |pass| {
            pass.set_pipeline(&image.lay.0);
            pass.set_bind_group(0, &image.lay.1, &[]);
            pass.draw(0..3, 0..1);
        });
    }
}

impl SmallImage {
    fn new(
        context: &GpuContext,
        module: &wgpu::ShaderModule,
        world_depth: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        size: [u32; 2],
        pixels: u32,
    ) -> Self {
        let device = &context.device;
        let target = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let color = target("small effects", WorldImage::HIGH_RANGE_FORMAT);
        let depth = target("small depth", DEPTH_FORMAT);
        let readable = WorldImage::readable(&depth);
        let depth_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("small depth"),
            layout: &WorldImage::depth_layout(context, 1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&readable),
            }],
        });
        let samples = anti_aliasing.samples();
        let step = |entry_point,
                    read: &[(u32, &wgpu::TextureView)],
                    target: Option<wgpu::BlendState>,
                    depth_stencil,
                    count| {
            let targets = [Some(wgpu::ColorTargetState {
                format: WorldImage::HIGH_RANGE_FORMAT,
                blend: target,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("small_vertex_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry_point),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("PIXELS", f64::from(pixels))],
                        ..Default::default()
                    },
                    targets: if target.is_some() { &targets } else { &[] },
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil,
                multisample: wgpu::MultisampleState {
                    count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            });
            let entries: Vec<_> = read
                .iter()
                .map(|&(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                })
                .collect();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(entry_point),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            (pipeline, group)
        };
        let writes_depth = wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        };
        // The light of the effects comes to what is seen through them.
        let over = |src_factor| wgpu::BlendComponent {
            src_factor,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let over = wgpu::BlendState {
            color: over(wgpu::BlendFactor::One),
            alpha: over(wgpu::BlendFactor::Zero),
        };
        let (deep, shrunk, laid) = if samples > 1 {
            (1, "shrunk_samples_main", "laid_samples_main")
        } else {
            (0, "shrunk_main", "laid_main")
        };
        Self {
            shrink: step(shrunk, &[(deep, world_depth)], None, Some(writes_depth), 1),
            lay: step(
                laid,
                &[(deep, world_depth), (2, &readable), (3, &color)],
                Some(over),
                None,
                samples,
            ),
            color,
            depth,
            depth_group: (next_resource_id(), depth_group),
            size,
            has_depth: Cell::new(false),
            is_drawn: Cell::new(false),
        }
    }
}
