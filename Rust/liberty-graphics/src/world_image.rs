use crate::graphics_device::{COLOR_FORMAT, DEPTH_FORMAT, GraphicsDevice};
use crate::interop::{GpuContext, next_resource_id};
use crate::scene::{AmbientOcclusion, Bloom, FogLight, SunRays};
use crate::shaders::ShaderCode;
use crate::{AntiAliasing, Lighting};

/** The image the world is drawn into, apart from the frame, which takes the interface after it. Its colours are
the frame's own, but light brighter than white is kept until the image is brought into the frame. */
pub(crate) struct WorldImage {
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    /** The depth for shaders that read it, if they can. */
    pub depth_group: Option<(u64, wgpu::BindGroup)>,
    /** Where the samples of each pixel are brought together, if shaders cannot read them one by one. */
    pub resolved: Option<wgpu::TextureView>,
    pub format: wgpu::TextureFormat,
    pub size: [u32; 2],
    pub anti_aliasing: AntiAliasing,
    /** What the tone curve turns around. */
    pub bloom: Bloom,
    pub sun_rays: SunRays,
    pub ambient_occlusion: Option<AmbientOcclusion>,
    /** The light of the sun in fog, if the device can show it. */
    pub fog_light: Option<FogLight>,
    /** Draws the image into the frame, with `group` bound. */
    pub pipeline: wgpu::RenderPipeline,
    pub group: wgpu::BindGroup,
}

impl WorldImage {
    pub const HIGH_RANGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

    /** The best format this device can draw the world in with the anti-aliasing and the lighting, if any. */
    pub fn format_for(
        context: &GpuContext,
        anti_aliasing: AntiAliasing,
        lighting: Lighting,
    ) -> Option<wgpu::TextureFormat> {
        let formats: &[wgpu::TextureFormat] = if lighting == Lighting::Modern {
            &[Self::HIGH_RANGE_FORMAT, COLOR_FORMAT]
        } else {
            &[COLOR_FORMAT]
        };
        let mut needed = wgpu::TextureFormatFeatureFlags::BLENDABLE;
        if Self::is_resolved(context, anti_aliasing) {
            needed |= wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE;
        }
        formats.iter().copied().find(|format| {
            let flags = context.format_flags(*format);
            flags.contains(needed) && flags.sample_count_supported(anti_aliasing.samples())
        })
    }

    /** Whether the samples of a pixel have to be brought together before shaders can read it. wgpu cannot bind an image
    with several samples in OpenGL. */
    fn is_resolved(context: &GpuContext, anti_aliasing: AntiAliasing) -> bool {
        anti_aliasing.samples() > 1 && context.is_opengl()
    }

    /** Whether shaders of this device can read the depth of the world. In OpenGL they can only compare with it. */
    pub fn reads_depth(context: &GpuContext) -> bool {
        !context.is_opengl()
    }

    /** The depth in the form that shaders read. */
    pub fn readable(depth: &wgpu::TextureView) -> wgpu::TextureView {
        depth.texture().create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        })
    }

    /** How shaders see the bind group of a depth with so many samples for each pixel. */
    pub fn depth_layout(context: &GpuContext, samples: u32) -> wgpu::BindGroupLayout {
        context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("world depth"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: samples > 1,
                    },
                    count: None,
                }],
            })
    }

    /** Makes the image for a frame of this size, whose bright light glows or not. */
    pub fn new(
        context: &GpuContext,
        width: u32,
        height: u32,
        anti_aliasing: AntiAliasing,
        lighting: Lighting,
        glows: bool,
    ) -> Option<WorldImage> {
        let format = Self::format_for(context, anti_aliasing, lighting)?;
        let scale = anti_aliasing.scale();
        let size = [width * scale, height * scale];
        let target = |label, format, samples, usage| {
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
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let samples = anti_aliasing.samples();
        let drawn = wgpu::TextureUsages::empty();
        let read = wgpu::TextureUsages::TEXTURE_BINDING;
        let (color, resolved) = if Self::is_resolved(context, anti_aliasing) {
            let resolved = target("resolved world", format, 1, read);
            (target("world", format, samples, drawn), Some(resolved))
        } else {
            (target("world", format, samples, read), None)
        };
        let reads_depth = lighting == Lighting::Modern && Self::reads_depth(context);
        let depth_usage = if reads_depth { read } else { drawn };
        let depth = target("world depth", DEPTH_FORMAT, samples, depth_usage);
        let depth_group = reads_depth.then(|| {
            let group = context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("world depth"),
                    layout: &Self::depth_layout(context, samples),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&Self::readable(&depth)),
                    }],
                });
            (next_resource_id(), group)
        });
        let fog_light = (reads_depth && FogLight::supported(context, format))
            .then(|| FogLight::new(context, &depth, format, [width, height], anti_aliasing))
            .flatten();
        // What the frame is made of, and how many samples its pixels have.
        let (seen, seen_samples) = match &resolved {
            Some(resolved) => (resolved, AntiAliasing::Off),
            None => (&color, anti_aliasing),
        };
        let tone_curve = format == Self::HIGH_RANGE_FORMAT;
        let glows = glows && tone_curve;
        let bloom = Bloom::new(context, seen, seen_samples, [width, height], glows);
        let read_depth = (reads_depth && tone_curve).then_some(&depth);
        let sun_rays = SunRays::new(context, seen, read_depth, seen_samples, [width, height]);
        let ambient_occlusion = read_depth.and_then(|depth| {
            AmbientOcclusion::new(context, seen, depth, seen_samples, [width, height])
        });
        let lights = [&bloom.view, &sun_rays.view];
        let (pipeline, group) = Self::frame_pass(context, seen, lights, tone_curve, seen_samples);
        Some(WorldImage {
            color,
            depth,
            depth_group,
            resolved,
            format,
            size,
            anti_aliasing,
            bloom,
            sun_rays,
            ambient_occlusion,
            fog_light,
            pipeline,
            group,
        })
    }

    fn frame_pass(
        context: &GpuContext,
        color: &wgpu::TextureView,
        lights: [&wgpu::TextureView; 2],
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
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
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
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
                    resource: wgpu::BindingResource::TextureView(lights[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(lights[1]),
                },
            ],
        });
        (pipeline, group)
    }
}
