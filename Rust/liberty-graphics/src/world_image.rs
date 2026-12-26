use crate::graphics_device::{COLOR_FORMAT, DEPTH_FORMAT, GraphicsDevice};
use crate::graphics_settings::GraphicsSettings;
use crate::interop::GpuContext;
use crate::scene::{Adaptation, Bloom};
use crate::shaders::ShaderCode;
use crate::{AntiAliasing, Lighting};

const HIGH_RANGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/** The image the world is drawn into, apart from the frame, which takes the interface after it. Its colours are
the frame's own, but light brighter than white is kept until the image is brought into the frame. */
pub(crate) struct WorldImage {
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub size: [u32; 2],
    pub anti_aliasing: AntiAliasing,
    /** What the tone curve turns around. */
    pub adaptation: Adaptation,
    pub bloom: Bloom,
    /** Draws the image into the frame, with `group` bound. */
    pub pipeline: wgpu::RenderPipeline,
    pub group: wgpu::BindGroup,
}

impl WorldImage {
    /** The best format this device can draw the world in with the anti-aliasing and the lighting, if any. */
    pub fn format_for(
        context: &GpuContext,
        anti_aliasing: AntiAliasing,
        lighting: Lighting,
    ) -> Option<wgpu::TextureFormat> {
        let formats: &[wgpu::TextureFormat] =
            if lighting == Lighting::Modern && GraphicsSettings::high_range() {
                &[HIGH_RANGE_FORMAT, COLOR_FORMAT]
            } else {
                &[COLOR_FORMAT]
            };
        formats.iter().copied().find(|format| {
            let flags = context.format_flags(*format);
            flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
                && flags.sample_count_supported(anti_aliasing.samples())
        })
    }

    /** Makes the image for a frame of this size. */
    pub fn new(
        context: &GpuContext,
        width: u32,
        height: u32,
        anti_aliasing: AntiAliasing,
        lighting: Lighting,
    ) -> Option<WorldImage> {
        let format = Self::format_for(context, anti_aliasing, lighting)?;
        let scale = anti_aliasing.scale();
        let size = [width * scale, height * scale];
        let target = |label, format, usage| {
            context
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: anti_aliasing.samples(),
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let color = target("world", format, wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = target("world depth", DEPTH_FORMAT, wgpu::TextureUsages::empty());
        let tone_curve = GraphicsSettings::linear_light() && format == HIGH_RANGE_FORMAT;
        let multisampled = anti_aliasing.samples() > 1;
        let adaptation = Adaptation::new(context, &color, multisampled, tone_curve);
        let bloom = Bloom::new(
            context,
            &color,
            multisampled,
            scale,
            [width, height],
            tone_curve,
        );
        let (pipeline, group) = Self::frame_pass(
            context,
            &color,
            &adaptation,
            &bloom,
            tone_curve,
            anti_aliasing,
        );
        Some(WorldImage {
            color,
            depth,
            format,
            size,
            anti_aliasing,
            adaptation,
            bloom,
            pipeline,
            group,
        })
    }

    fn frame_pass(
        context: &GpuContext,
        color: &wgpu::TextureView,
        adaptation: &Adaptation,
        bloom: &Bloom,
        tone_curve: bool,
        anti_aliasing: AntiAliasing,
    ) -> (wgpu::RenderPipeline, wgpu::BindGroup) {
        let device = &context.device;
        let multisampled = anti_aliasing.samples() > 1;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("World"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("World").into()),
        });
        let constants = [
            ("world_scale", anti_aliasing.scale() as f64),
            ("tone_curve", tone_curve as u32 as f64),
        ];
        let (entry_point, constants): (&str, &[(&str, f64)]) = if multisampled {
            ("world_samples_pixel_main", &constants[1..])
        } else {
            ("world_pixel_main", &constants)
        };
        let pipeline = GraphicsDevice::screen_pipeline(
            device,
            &module,
            &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("world"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            }),
            ("world", entry_point),
            COLOR_FORMAT,
            constants,
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: adaptation.brightness.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        (pipeline, group)
    }
}
