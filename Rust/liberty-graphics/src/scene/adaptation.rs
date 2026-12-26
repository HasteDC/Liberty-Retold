use std::cell::Cell;

use liberty_platform::{FrameClock, clock};

use crate::interop::{GpuContext, Recorder};
use crate::shaders::ShaderCode;

const BUFFER_SIZE: u64 = 16;

/** How bright the world is on average, which the tone curve turns around: what is brighter gets brighter still, and
what is darker gets darker, in a dark bar as well as in the light of a sun. It follows the world as an eye does. */
pub(crate) struct Adaptation {
    /** The binary logarithm of the energy of a grey as bright as the world. */
    pub brightness: wgpu::Buffer,
    /** None if nothing uses the brightness or the device has no compute shaders. It then stays that of a usual scene. */
    program: Option<(wgpu::ComputePipeline, wgpu::BindGroup, wgpu::Buffer)>,
    /** When the world was measured last. */
    measured: Cell<Option<f64>>,
}

impl Adaptation {
    /** What the brightness is where it cannot be measured. */
    const USUAL_BRIGHTNESS: f32 = -4.5;
    /** How much of the way to a new brightness is left after a second. */
    const LEFT_AFTER_A_SECOND: f64 = 0.15;

    pub fn new(
        context: &GpuContext,
        world: &wgpu::TextureView,
        multisampled: bool,
        used: bool,
    ) -> Self {
        let device = &context.device;
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: BUFFER_SIZE,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let brightness = buffer(
            "adaptation",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::UNIFORM,
        );
        context.queue.write_buffer(
            &brightness,
            0,
            bytemuck::bytes_of(&[Self::USUAL_BRIGHTNESS, 0.0, 0.0, 0.0]),
        );
        let make = || {
            let change = buffer("adaptation change", wgpu::BufferUsages::UNIFORM);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Adaptation"),
                source: wgpu::ShaderSource::Wgsl(ShaderCode::load("Adaptation").into()),
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("adaptation"),
                layout: None,
                module: &module,
                entry_point: Some(if multisampled {
                    "world_samples_main"
                } else {
                    "world_main"
                }),
                compilation_options: Default::default(),
                cache: None,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("adaptation"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(world),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: brightness.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: change.as_entire_binding(),
                    },
                ],
            });
            (pipeline, group, change)
        };
        let program = (used && context.computes())
            .then(|| context.attempt("adaptation", make))
            .flatten();
        Self {
            brightness,
            program,
            measured: Cell::new(None),
        }
    }

    /** Measures the world that was just drawn. */
    pub fn measure(&self, recorder: &mut Recorder) {
        let Some((pipeline, group, change)) = &self.program else {
            return;
        };
        let share = match self.measured.replace(Some(clock::timestamp())) {
            None => 1.0,
            Some(last) => {
                let seconds = match FrameClock::fixed_frame_seconds() {
                    0.0 => clock::elapsed_seconds(last),
                    seconds => seconds,
                };
                1.0 - Self::LEFT_AFTER_A_SECOND.powf(seconds)
            }
        };
        recorder.context.queue.write_buffer(
            change,
            0,
            bytemuck::bytes_of(&[share as f32, 0.0, 0.0, 0.0]),
        );
        recorder.compute("adaptation", |pass| {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        });
    }
}
