use std::rc::Rc;

use bytemuck::Pod;

use super::{
    ForceConstants, ParticleCurves, ParticleForce, ParticlePlan, ParticleSprites, ParticleStart,
    SpritesConstants,
};
use crate::graphics_settings::GraphicsSettings;
use crate::interop::{GpuContext, next_resource_id};
use crate::shaders::ShaderCode;

const PARTICLE_SIZE: u64 = 48;
const VERTEX_SIZE: u64 = 24;
const WORKGROUP: u32 = 64;
/** The most storage buffers one of the programs uses. */
const BUFFERS: u32 = 6;
/** The most sprites whose corners an index of 16 bits can tell apart. */
const SPRITES_AT_ONCE: u32 = 1 << 14;
const FIRST_CHUNK_VERTICES: u32 = 1 << 16;
/** How much work is gathered before the card gets it, even if nothing is drawn. */
const MOST_WORK: usize = 1 << 20;

/** A buffer that is written anew for every submission, and grows as needed. */
struct InputBuffer {
    label: &'static str,
    usage: wgpu::BufferUsages,
    buffer: wgpu::Buffer,
}

impl InputBuffer {
    const SMALLEST: u64 = 4096;

    fn new(context: &GpuContext, label: &'static str, usage: wgpu::BufferUsages) -> Self {
        Self {
            label,
            usage,
            buffer: Self::create(context, label, usage, Self::SMALLEST),
        }
    }

    fn create(
        context: &GpuContext,
        label: &'static str,
        usage: wgpu::BufferUsages,
        size: u64,
    ) -> wgpu::Buffer {
        context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /** Makes room for this many bytes, and tells whether what was written before is lost. */
    fn reserve(&mut self, context: &GpuContext, size: u64) -> bool {
        let grows = size > self.buffer.size();
        if grows {
            self.buffer = Self::create(context, self.label, self.usage, size.next_power_of_two());
        }
        grows
    }

    fn write<T: Pod>(&mut self, context: &GpuContext, values: &[T]) {
        let bytes: &[u8] = bytemuck::cast_slice(values);
        self.reserve(context, bytes.len() as u64);
        if !bytes.is_empty() {
            context.queue.write_buffer(&self.buffer, 0, bytes);
        }
    }
}

struct VertexChunk {
    id: u64,
    buffer: wgpu::Buffer,
    capacity: u32,
    used: u32,
}

/** One of the programs of the particle shader, with what it reads besides the particles. */
struct ParticleProgram {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

/** Sprites that were made, and where their vertices are. */
#[derive(Clone, Copy, Debug)]
pub struct SpriteRange {
    chunk: usize,
    first: u32,
    count: u32,
}

impl SpriteRange {
    pub fn count(&self) -> u32 {
        self.count
    }
}

/** A draw of sprites from one buffer. */
pub(crate) struct SpriteDraw {
    pub id: u64,
    pub vertices: wgpu::Buffer,
    pub indices_id: u64,
    pub indices: wgpu::Buffer,
    /** The number of indices and the first vertex of every part. */
    pub parts: Vec<(u32, i32)>,
}

/** Particles that live on the graphics card. The game decides which there are and when they end; the card moves them
and makes the sprites. */
pub(crate) struct ParticleSystem {
    context: Rc<GpuContext>,
    plan: ParticlePlan,
    curves: ParticleCurves,
    written_curves: usize,
    seed: u32,
    chunks: Vec<VertexChunk>,
    indices: (u64, wgpu::Buffer),
    /** How many sprites were made, but not drawn yet. */
    undrawn: u32,
    particles: wgpu::Buffer,
    ranges: InputBuffer,
    starts: InputBuffer,
    entries: InputBuffer,
    steps: InputBuffer,
    forces: InputBuffer,
    draws: InputBuffer,
    frames: InputBuffer,
    curve_words: InputBuffer,
    shared_layout: wgpu::BindGroupLayout,
    start_program: ParticleProgram,
    step_program: ParticleProgram,
    sprites_program: ParticleProgram,
}

impl ParticleSystem {
    fn supported(context: &GpuContext) -> bool {
        let limits = context.device.limits();
        context.computes()
            && limits.max_storage_buffers_per_shader_stage >= BUFFERS
            && limits.max_compute_workgroups_per_dimension as usize * WORKGROUP as usize
                >= MOST_WORK * 2
    }

    /** Room for this many particles, or None if this device cannot run the programs. */
    pub fn new(context: &Rc<GpuContext>, capacity: u32) -> Option<Self> {
        if capacity == 0 || !GraphicsSettings::gpu_particles() || !Self::supported(context) {
            return None;
        }
        context.attempt("particles", || Self::build(context, capacity))
    }

    fn build(context: &Rc<GpuContext>, capacity: u32) -> Self {
        let device = &context.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particles"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("Particles").into()),
        });
        let entry =
            |binding: u32, ty: wgpu::BufferBindingType, dynamic: bool| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset: dynamic,
                    min_binding_size: None,
                },
                count: None,
            };
        const READ: wgpu::BufferBindingType = wgpu::BufferBindingType::Storage { read_only: true };
        const WRITE: wgpu::BufferBindingType =
            wgpu::BufferBindingType::Storage { read_only: false };
        let shared_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particles"),
            entries: &[
                entry(0, WRITE, false),
                entry(1, wgpu::BufferBindingType::Uniform, true),
            ],
        });
        let program = |label, entry_point, bindings: &[wgpu::BufferBindingType]| {
            let entries: Vec<_> = bindings
                .iter()
                .enumerate()
                .map(|(binding, &ty)| entry(binding as u32, ty, false))
                .collect();
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(label),
                        bind_group_layouts: &[Some(&shared_layout), Some(&layout)],
                        immediate_size: 0,
                    }),
                ),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            });
            ParticleProgram { layout, pipeline }
        };
        let input = |label| InputBuffer::new(context, label, wgpu::BufferUsages::STORAGE);
        Self {
            plan: ParticlePlan::new(capacity),
            curves: ParticleCurves::default(),
            written_curves: 0,
            seed: 0,
            chunks: Vec::new(),
            indices: (next_resource_id(), Self::sprite_indices(context)),
            undrawn: 0,
            particles: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particles"),
                size: capacity as u64 * PARTICLE_SIZE,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            ranges: InputBuffer::new(context, "particle ranges", wgpu::BufferUsages::UNIFORM),
            starts: input("particle starts"),
            entries: input("particle entries"),
            steps: input("particle steps"),
            forces: input("particle forces"),
            draws: input("particle draws"),
            frames: input("particle frames"),
            curve_words: input("particle curves"),
            start_program: program("particle starts", "start_main", &[READ]),
            step_program: program("particle steps", "step_main", &[READ, READ, READ, READ]),
            sprites_program: program(
                "particle sprites",
                "sprites_main",
                &[READ, READ, READ, READ, WRITE],
            ),
            shared_layout,
            context: context.clone(),
        }
    }

    fn sprite_indices(context: &GpuContext) -> wgpu::Buffer {
        let indices: Vec<u16> = (0..SPRITES_AT_ONCE as u16)
            .flat_map(|sprite| [0, 1, 2, 2, 1, 3].map(|corner| sprite * 4 + corner))
            .collect();
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle indices"),
            size: size_of_val(indices.as_slice()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        context
            .queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(&indices));
        buffer
    }

    pub fn add_curve(&mut self, words: Vec<u32>) -> u32 {
        self.curves.add(words)
    }

    pub fn start(&mut self, start: ParticleStart) {
        self.plan.start(start);
    }

    pub fn step(&mut self, slots: &[u32], seconds: f32, forces: &[ParticleForce]) {
        self.seed = self.seed.wrapping_add(1);
        self.plan.step(
            slots,
            seconds,
            self.seed,
            forces.iter().map(ForceConstants::new),
        );
        if self.plan.steps.len() > MOST_WORK / 64 {
            self.flush();
        }
    }

    pub fn make_sprites(&mut self, sprites: &ParticleSprites, slots: &[u32]) -> SpriteRange {
        let count = slots.len() as u32;
        let (chunk, first) = self.allocate_vertices(count * 4);
        self.plan.draw(
            slots,
            sprites.shape.changes_particles(),
            (chunk, first),
            sprites.frames,
            |vertex_offset, first_frame| SpritesConstants::new(sprites, vertex_offset, first_frame),
        );
        self.undrawn += count;
        SpriteRange {
            chunk,
            first,
            count,
        }
    }

    /** The draws that show these sprites. Every sprite is to be drawn once. */
    pub fn take_draws(&mut self, ranges: &[SpriteRange]) -> Vec<SpriteDraw> {
        let mut draws: Vec<SpriteDraw> = Vec::new();
        for range in ranges {
            self.undrawn -= range.count;
            let chunk = &self.chunks[range.chunk];
            if draws.last().is_none_or(|draw| draw.id != chunk.id) {
                draws.push(SpriteDraw {
                    id: chunk.id,
                    vertices: chunk.buffer.clone(),
                    indices_id: self.indices.0,
                    indices: self.indices.1.clone(),
                    parts: Vec::new(),
                });
            }
            let parts = &mut draws.last_mut().expect("there is a draw").parts;
            for sprite in (0..range.count).step_by(SPRITES_AT_ONCE as usize) {
                let count = (range.count - sprite).min(SPRITES_AT_ONCE);
                let first = (range.first + sprite * 4) as i32;
                match parts.last_mut() {
                    Some((indices, start))
                        if *start + (*indices / 6 * 4) as i32 == first
                            && *indices / 6 + count <= SPRITES_AT_ONCE =>
                    {
                        *indices += count * 6
                    }
                    _ => parts.push((count * 6, first)),
                }
            }
        }
        draws
    }

    fn allocate_vertices(&mut self, count: u32) -> (usize, u32) {
        let fits = |chunk: &VertexChunk| chunk.capacity - chunk.used >= count;
        if !self.chunks.last().is_some_and(fits) {
            let twice = self.chunks.last().map_or(0, |chunk| chunk.capacity * 2);
            let capacity = twice.max(count).max(FIRST_CHUNK_VERTICES);
            self.chunks.push(VertexChunk {
                id: next_resource_id(),
                buffer: self.context.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("particle vertices"),
                    size: capacity as u64 * VERTEX_SIZE,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: false,
                }),
                capacity,
                used: 0,
            });
        }
        let index = self.chunks.len() - 1;
        let chunk = &mut self.chunks[index];
        let first = chunk.used;
        chunk.used += count;
        (index, first)
    }

    /** The draws so far are with the card, so that the room of their vertices can be used again. */
    pub fn submitted(&mut self) {
        if self.undrawn != 0 {
            return;
        }
        let last = self.chunks.len().saturating_sub(1);
        self.chunks.drain(..last);
        if let Some(chunk) = self.chunks.last_mut() {
            chunk.used = 0;
        }
    }

    fn flush(&mut self) {
        if let Some(commands) = self.encode() {
            self.context.queue.submit([commands]);
        }
    }

    fn write_curves(&mut self) {
        let words = self.curves.words();
        if words.len() == self.written_curves {
            return;
        }
        if self
            .curve_words
            .reserve(&self.context, size_of_val(words) as u64)
        {
            self.written_curves = 0;
        }
        self.context.queue.write_buffer(
            &self.curve_words.buffer,
            (self.written_curves * size_of::<u32>()) as u64,
            bytemuck::cast_slice(&words[self.written_curves..]),
        );
        self.written_curves = words.len();
    }

    fn group(&self, layout: &wgpu::BindGroupLayout, buffers: &[&wgpu::Buffer]) -> wgpu::BindGroup {
        let entries: Vec<_> = buffers
            .iter()
            .enumerate()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        self.context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particles"),
                layout,
                entries: &entries,
            })
    }

    /** The commands that do all planned work. They have to be with the card before the draws of the sprites are. */
    pub fn encode(&mut self) -> Option<wgpu::CommandBuffer> {
        if self.plan.is_empty() {
            return None;
        }
        self.write_curves();
        let alignment = self
            .context
            .device
            .limits()
            .min_uniform_buffer_offset_alignment as usize;
        let mut ranges: Vec<u8> = Vec::new();
        let mut range = |first: u32, count: u32, skipped: u32| {
            let offset = ranges.len();
            ranges.extend_from_slice(bytemuck::cast_slice(&[first, count, skipped, 0]));
            ranges.resize(offset + alignment.max(16), 0);
            offset as u32
        };
        let mut starts: Vec<ParticleStart> = Vec::new();
        let mut entries: Vec<[u32; 2]> = Vec::new();
        let mut dispatches: Vec<(&ParticleProgram, usize, u32, u32)> = Vec::new();
        for phase in &self.plan.phases {
            if !phase.steps.is_empty() {
                let count = phase.steps.len() as u32;
                dispatches.push((
                    &self.step_program,
                    0,
                    range(entries.len() as u32, count, 0),
                    count,
                ));
                entries.extend_from_slice(&phase.steps);
            }
            if !phase.starts.is_empty() {
                let count = phase.starts.len() as u32;
                dispatches.push((
                    &self.start_program,
                    1,
                    range(starts.len() as u32, count, 0),
                    count,
                ));
                starts.extend_from_slice(&phase.starts);
            }
            for run in &phase.runs {
                dispatches.push((
                    &self.sprites_program,
                    2 + run.chunk,
                    range(entries.len() as u32 + run.first, run.count, run.first),
                    run.count,
                ));
            }
            entries.extend_from_slice(&phase.sprites);
        }

        let context = &self.context;
        self.ranges.write(context, &ranges);
        self.starts.write(context, &starts);
        self.entries.write(context, &entries);
        self.steps.write(context, &self.plan.steps);
        self.forces.write(context, &self.plan.forces);
        self.draws.write(context, &self.plan.draws);
        self.frames.write(context, &self.plan.frames);

        let shared = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particles"),
                layout: &self.shared_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.particles.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.ranges.buffer,
                            offset: 0,
                            size: wgpu::BufferSize::new(16),
                        }),
                    },
                ],
            });
        let mut groups = vec![
            self.group(
                &self.step_program.layout,
                &[
                    &self.entries.buffer,
                    &self.curve_words.buffer,
                    &self.steps.buffer,
                    &self.forces.buffer,
                ],
            ),
            self.group(&self.start_program.layout, &[&self.starts.buffer]),
        ];
        for chunk in &self.chunks {
            groups.push(self.group(
                &self.sprites_program.layout,
                &[
                    &self.entries.buffer,
                    &self.curve_words.buffer,
                    &self.draws.buffer,
                    &self.frames.buffer,
                    &chunk.buffer,
                ],
            ));
        }

        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("particles"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("particles"),
                timestamp_writes: None,
            });
            for (program, group, offset, count) in dispatches {
                pass.set_pipeline(&program.pipeline);
                pass.set_bind_group(0, &shared, &[offset]);
                pass.set_bind_group(1, &groups[group], &[]);
                pass.dispatch_workgroups(count.div_ceil(WORKGROUP), 1, 1);
            }
        }
        self.plan.clear();
        Some(encoder.finish())
    }
}
