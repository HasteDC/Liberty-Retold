use std::rc::Rc;

use glam::{Mat4, Vec4};

use crate::graphics_settings::GraphicsSettings;
use crate::interop::{GpuContext, Recorder};
use crate::scene::{KeptDraw, ReplayPipelines, ReplayViews};
use crate::shaders::ShaderCode;

const FACES: u32 = 6;
/** The width of a face in pixels. Metal is too rough to mirror more. */
const SIZE: u32 = 64;
/** The sky is made half as large so many times, for what is rougher still. */
const SHRUNK: u32 = 4;
/** The step that the light is summed up from, for which the stars do not matter. */
const SUMMED: u32 = 1;
const HARMONICS: usize = 9;

/** The sky around the scene, which metal mirrors, and its light: which colours come from where. What the game has as
an even light from all sides takes them on, so that a side in shadow shows the nebula it faces. */
pub(crate) struct Surroundings {
    context: Rc<GpuContext>,
    /** The nine harmonics of the light, as surroundings.wgsl writes them. An even white light if there is no sky. */
    pub light: wgpu::Buffer,
    /** The sky as a cube map with its smaller steps. */
    pub map: wgpu::TextureView,
    program: Option<Program>,
    /** What is drawn between `begin` and `end`, and the submission it is kept for. */
    kept: Option<(u64, Vec<KeptDraw>)>,
}

struct Program {
    shrink: wgpu::ComputePipeline,
    shrink_groups: Vec<wgpu::BindGroup>,
    views: ReplayViews,
    pipelines: ReplayPipelines,
    faces: Vec<wgpu::TextureView>,
    sum: wgpu::ComputePipeline,
    sum_group: wgpu::BindGroup,
}

impl Surroundings {
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
    /** The last step of the map. */
    pub const STEPS: u32 = SHRUNK;
    pub const LIGHT_SIZE: u64 = (HARMONICS * size_of::<Vec4>()) as u64;

    pub fn new(
        context: &Rc<GpuContext>,
        constants: &wgpu::BindGroupLayout,
        textures: &wgpu::BindGroupLayout,
    ) -> Self {
        let light = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light of the surroundings"),
            size: Self::LIGHT_SIZE,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sky = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("surroundings"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: FACES,
            },
            mip_level_count: SHRUNK + 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let program = (GraphicsSettings::surroundings() && context.computes())
            .then(|| {
                context.attempt("the light of the surroundings", || {
                    Program::new(context, constants, textures, &sky, &light)
                })
            })
            .flatten();
        let created = Self {
            context: context.clone(),
            light,
            map: sky.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            }),
            program,
            kept: None,
        };
        created.forget();
        created
    }

    /** Has light come evenly from all sides, until a sky is drawn. */
    pub fn forget(&self) {
        let mut even = [Vec4::ZERO; HARMONICS];
        even[0] = Vec4::new(1.0, 1.0, 1.0, 0.0);
        self.context
            .queue
            .write_buffer(&self.light, 0, bytemuck::cast_slice(&even));
    }

    /** Whether draws are to be kept for the light instead of being shown. */
    pub fn keeps(&self) -> bool {
        self.kept.is_some()
    }

    pub fn begin(&mut self, submission: u64) -> bool {
        if self.program.is_some() {
            self.kept = Some((submission, Vec::new()));
        }
        self.program.is_some()
    }

    pub fn keep(&mut self, draw: KeptDraw) {
        if let Some((_, kept)) = &mut self.kept {
            kept.push(draw);
        }
    }

    pub fn pipelines(&mut self) -> Option<&mut ReplayPipelines> {
        self.program.as_mut().map(|program| &mut program.pipelines)
    }

    /** Works out the light of what was drawn since `begin`. Returns whether it could. */
    pub fn end(&mut self, recorder: &mut Recorder) -> bool {
        let Some((submission, kept)) = self.kept.take() else {
            return false;
        };
        let Some(program) = &self.program else {
            return false;
        };
        // What was kept before a submission is gone.
        if submission != recorder.submission() {
            return false;
        }
        program.sum_up(recorder.ahead(), &kept);
        true
    }
}

impl Program {
    fn new(
        context: &GpuContext,
        constants: &wgpu::BindGroupLayout,
        textures: &wgpu::BindGroupLayout,
        sky: &wgpu::Texture,
        light: &wgpu::Buffer,
    ) -> Self {
        let device = &context.device;
        let faces = (0..FACES)
            .map(|face| {
                sky.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    mip_level_count: Some(1),
                    base_array_layer: face,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let views = ReplayViews::new(device, FACES);
        for face in 0..FACES {
            views.write(&context.queue, face, &Self::clip_from_view(face));
        }

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Surroundings"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("Surroundings").into()),
        });
        let compute = |entry_point, constants: &[(&str, f64)]| {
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
        let step = |step| {
            sky.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                base_mip_level: step,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let group = |pipeline: &wgpu::ComputePipeline, from: u32, to: wgpu::BindingResource<'_>| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surroundings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&step(from)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: to,
                    },
                ],
            })
        };
        let shrink = compute("shrink_main", &[]);
        let sum = compute("surroundings_main", &[("SIZE", (SIZE >> SUMMED) as f64)]);
        let sum_group = group(&sum, SUMMED, light.as_entire_binding());
        let shrink_groups = (0..SHRUNK)
            .map(|from| {
                let to = step(from + 1);
                group(&shrink, from, wgpu::BindingResource::TextureView(&to))
            })
            .collect();
        Self {
            pipelines: ReplayPipelines::new(context, constants, textures, &views.layout),
            views,
            faces,
            shrink,
            shrink_groups,
            sum,
            sum_group,
        }
    }

    /** Looks through a face of a cube map, as direction_of in surroundings.wgsl. What is drawn has no depth. */
    fn clip_from_view(face: u32) -> Mat4 {
        let (x, y, w) = match face {
            0 => (-Vec4::Z, Vec4::Y, Vec4::X),
            1 => (Vec4::Z, Vec4::Y, -Vec4::X),
            2 => (Vec4::X, -Vec4::Z, Vec4::Y),
            3 => (Vec4::X, Vec4::Z, -Vec4::Y),
            4 => (Vec4::X, Vec4::Y, Vec4::Z),
            _ => (-Vec4::X, Vec4::Y, -Vec4::Z),
        };
        Mat4::from_cols(x, y, w * 0.5, w).transpose()
    }

    fn sum_up(&self, encoder: &mut wgpu::CommandEncoder, kept: &[KeptDraw]) {
        for (face, target) in self.faces.iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("surroundings"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_bind_group(2, &self.views.group, &[self.views.offset(face as u32)]);
            for draw in kept {
                draw.draw(&mut pass);
            }
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("surroundings"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.shrink);
        for (from, group) in self.shrink_groups.iter().enumerate() {
            const WORKGROUP: u32 = 4;
            let across = (SIZE >> (from + 1)).div_ceil(WORKGROUP);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(across, across, 1);
        }
        pass.set_pipeline(&self.sum);
        pass.set_bind_group(0, &self.sum_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}
