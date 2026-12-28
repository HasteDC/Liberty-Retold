use crate::AntiAliasing;
use crate::graphics_settings::GraphicsSettings;
use crate::interop::{GpuContext, Recorder};
use crate::shaders::ShaderCode;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const WORKGROUP: u32 = 8;
/** The most steps, and the least height of the smallest one in pixels. */
const MOST_STEPS: u32 = 8;
const SMALLEST: u32 = 8;
const STRENGTH: f64 = 0.075;
/** How many pixels of a picture 1080 pixels high a light has to be large to glow in full. */
const FULL_SIZE: u32 = 16;

/** A step that works out a picture of this size. */
pub(super) struct Dispatch {
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    size: [u32; 2],
}

impl Dispatch {
    /** From the name of its entry point and the constants of that. */
    pub fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        (entry_point, constants): (&str, &[(&str, f64)]),
        bound: Vec<wgpu::BindGroupEntry<'_>>,
        size: [u32; 2],
    ) -> Self {
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry_point),
            layout: None,
            module,
            entry_point: Some(entry_point),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            cache: None,
        });
        Self::with(device, &pipeline, bound, size)
    }

    fn with(
        device: &wgpu::Device,
        pipeline: &wgpu::ComputePipeline,
        bound: Vec<wgpu::BindGroupEntry<'_>>,
        size: [u32; 2],
    ) -> Self {
        Self {
            pipeline: pipeline.clone(),
            group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &bound,
            }),
            size,
        }
    }

    pub fn run(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        let [across, down] = self.size.map(|length| length.div_ceil(WORKGROUP));
        pass.dispatch_workgroups(across, down, 1);
    }
}

/** The glow around what is brighter than white. */
pub(crate) struct Bloom {
    /** The glow, a quarter as large as the frame. Black if there is none. */
    pub view: wgpu::TextureView,
    work: Vec<Dispatch>,
}

impl Bloom {
    pub fn new(
        context: &GpuContext,
        world: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        frame: [u32; 2],
        used: bool,
    ) -> Self {
        (used && GraphicsSettings::bloom() && context.computes())
            .then(|| {
                context.attempt("bloom", || {
                    Self::build(context, world, anti_aliasing, frame)
                })
            })
            .flatten()
            .unwrap_or_else(|| Self::none(context))
    }

    fn none(context: &GpuContext) -> Self {
        let (texture, _) = Self::texture(context, [1, 1], 1);
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            work: Vec::new(),
        }
    }

    /** A texture of so many steps, each half as large as the one before, and a view of every step. */
    pub(super) fn texture(
        context: &GpuContext,
        size: [u32; 2],
        steps: u32,
    ) -> (wgpu::Texture, Vec<wgpu::TextureView>) {
        let texture = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: steps,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let views = (0..steps)
            .map(|step| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: step,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        (texture, views)
    }

    fn build(
        context: &GpuContext,
        world: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        frame: [u32; 2],
    ) -> Self {
        let device = &context.device;
        let size = frame.map(|length| (length / 4).max(1));
        let least = size[0].min(size[1]);
        let steps = ((least / SMALLEST).max(1).ilog2() + 1).min(MOST_STEPS);
        // The step whose pixels are as large as a light has to be.
        let full_size = (FULL_SIZE * frame[1] / 1080).max(4).ilog2() - 2;
        let around = (full_size as usize).min(steps as usize - 1);
        let (_, seen) = Self::texture(context, size, around as u32 + 1);
        let (_, bright) = Self::texture(context, size, steps);
        let (_, spread) = Self::texture(context, size, steps);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bloom"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Bloom"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("Bloom").into()),
        });
        let pipeline = |entry_point, constants: &[(&str, f64)]| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                cache: None,
            })
        };
        let dispatch = |pipeline: &wgpu::ComputePipeline, step: usize, bound: Vec<_>| {
            let size = size.map(|length| (length >> step).max(1));
            Dispatch::with(device, pipeline, bound, size)
        };
        fn view(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            }
        }
        let smooth = || wgpu::BindGroupEntry {
            binding: 3,
            resource: wgpu::BindingResource::Sampler(&sampler),
        };

        let first = if anti_aliasing.samples() > 1 {
            pipeline("first_samples_main", &[])
        } else {
            pipeline(
                "first_main",
                &[("world_scale", anti_aliasing.scale() as f64)],
            )
        };
        let shrink = pipeline("down_main", &[]);
        let keep = pipeline("bright_main", &[("STRENGTH", STRENGTH / steps as f64)]);
        let grow = pipeline("up_main", &[]);

        let mut work = vec![dispatch(&first, 0, vec![view(0, world), view(1, &seen[0])])];
        for step in 1..seen.len() {
            work.push(dispatch(
                &shrink,
                step,
                vec![view(1, &seen[step]), view(2, &seen[step - 1]), smooth()],
            ));
        }
        work.push(dispatch(
            &keep,
            0,
            vec![
                view(0, &seen[around]),
                view(1, &bright[0]),
                view(2, &seen[0]),
                smooth(),
            ],
        ));
        for step in 1..bright.len() {
            work.push(dispatch(
                &shrink,
                step,
                vec![view(1, &bright[step]), view(2, &bright[step - 1]), smooth()],
            ));
        }
        let last = bright.len() - 1;
        for step in (0..last).rev() {
            // The smallest step is taken as it is.
            let smaller = if step + 1 == last { &bright } else { &spread };
            work.push(dispatch(
                &grow,
                step,
                vec![
                    view(0, &smaller[step + 1]),
                    view(1, &spread[step]),
                    view(2, &bright[step]),
                    smooth(),
                ],
            ));
        }
        Self {
            view: if last == 0 { &bright[0] } else { &spread[0] }.clone(),
            work,
        }
    }

    /** Works out the glow of the world that was just drawn. */
    pub fn spread(&self, recorder: &mut Recorder) {
        if self.work.is_empty() {
            return;
        }
        recorder.compute("bloom", |pass| {
            for dispatch in &self.work {
                dispatch.run(pass);
            }
        });
    }
}
