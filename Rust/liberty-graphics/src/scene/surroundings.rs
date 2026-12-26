use std::rc::Rc;

use glam::{Mat4, Vec4};

use crate::graphics_settings::GraphicsSettings;
use crate::interop::{GpuContext, Recorder};
use crate::scene::{KeptDraw, ReplayPipelines, ReplayViews};
use crate::shaders::ShaderCode;

const FACES: u32 = 6;
/** The width of a face in pixels. Only how the light is spread over the sky matters, and not its stars. */
const SIZE: u32 = 32;
const HARMONICS: usize = 9;

/** The light of the sky around the scene: which colours come from where. What the game has as an even light from all
sides takes them on, so that a side in shadow shows the nebula it faces. */
pub(crate) struct Surroundings {
    context: Rc<GpuContext>,
    /** The nine harmonics of the light, as surroundings.wgsl writes them. An even white light if there is no sky. */
    pub light: wgpu::Buffer,
    program: Option<Program>,
    /** What is drawn between `begin` and `end`, and the submission it is kept for. */
    kept: Option<(u64, Vec<KeptDraw>)>,
}

struct Program {
    views: ReplayViews,
    pipelines: ReplayPipelines,
    faces: Vec<wgpu::TextureView>,
    sum: wgpu::ComputePipeline,
    sum_group: wgpu::BindGroup,
}

impl Surroundings {
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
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
        let program = (GraphicsSettings::surroundings() && context.computes())
            .then(|| {
                context.attempt("the light of the surroundings", || {
                    Program::new(context, constants, textures, &light)
                })
            })
            .flatten();
        let created = Self {
            context: context.clone(),
            light,
            program,
            kept: None,
        };
        created.forget();
        created
    }

    /** Has light come evenly from all sides, until a sky is drawn. */
    pub fn forget(&self) {
        let mut even = [Vec4::ZERO; HARMONICS];
        even[0] = Vec4::ONE;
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
        light: &wgpu::Buffer,
    ) -> Self {
        let device = &context.device;
        let sky = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("surroundings"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: FACES,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Surroundings::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let faces = (0..FACES)
            .map(|face| {
                sky.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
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
        let sum = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("surroundings"),
            layout: None,
            module: &module,
            entry_point: Some("surroundings_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("SIZE", SIZE as f64)],
                ..Default::default()
            },
            cache: None,
        });
        let sum_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surroundings"),
            layout: &sum.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&sky.create_view(
                        &wgpu::TextureViewDescriptor {
                            dimension: Some(wgpu::TextureViewDimension::D2Array),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: light.as_entire_binding(),
                },
            ],
        });
        Self {
            pipelines: ReplayPipelines::new(context, constants, textures, &views.layout),
            views,
            faces,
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
        pass.set_pipeline(&self.sum);
        pass.set_bind_group(0, &self.sum_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}
