use std::cell::Cell;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::AntiAliasing;
use crate::interop::{GpuContext, Recorder, Viewport};
use crate::scene::{Bloom, Dispatch, looks_of};
use crate::shaders::ShaderCode;
use crate::world_image::WorldImage;

/** How much of the light of the sun spills. */
const STRENGTH: f32 = 2.0;
/** How far each pass looks, as a share of the way to the sun. */
const WAYS: [f64; 3] = [0.1, 0.48, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct SunConstants {
    way_and_strength: Vec4,
    looks: Vec4,
    color: Vec4,
    place: Vec2,
    padding: [f32; 2],
}

/** The light of the sun that spills over what stands before it. */
pub(crate) struct SunRays {
    /** The light, a quarter as large as the frame. Black if there is none. */
    pub view: wgpu::TextureView,
    constants: wgpu::Buffer,
    work: Vec<Dispatch>,
    /** Whether there is light of the world that is being drawn, and whether there is any at all. */
    is_new: Cell<bool>,
    is_lit: Cell<bool>,
}

impl SunRays {
    /** For a world of this depth, if shaders can read that, and a frame of this size. */
    pub fn new(
        context: &GpuContext,
        world: &wgpu::TextureView,
        depth: Option<&wgpu::TextureView>,
        anti_aliasing: AntiAliasing,
        frame: [u32; 2],
    ) -> Self {
        depth
            .filter(|_| context.computes())
            .and_then(|depth| {
                context.attempt("rays of the sun", || {
                    Self::build(context, world, depth, anti_aliasing, frame)
                })
            })
            .unwrap_or_else(|| Self::with(context, [1, 1], |_, _| Vec::new()))
    }

    fn with(
        context: &GpuContext,
        size: [u32; 2],
        work: impl FnOnce(&wgpu::TextureView, &wgpu::Buffer) -> Vec<Dispatch>,
    ) -> Self {
        let constants = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sun"),
            size: size_of::<SunConstants>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (_, views) = Bloom::texture(context, size, 1);
        let work = work(&views[0], &constants);
        Self {
            view: views[0].clone(),
            constants,
            work,
            is_new: Cell::new(false),
            is_lit: Cell::new(false),
        }
    }

    fn build(
        context: &GpuContext,
        world: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        anti_aliasing: AntiAliasing,
        frame: [u32; 2],
    ) -> Self {
        let device = &context.device;
        let size = frame.map(|length| (length / 4).max(1));
        let depth = WorldImage::readable(depth);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rays of the sun"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("SunRays"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("SunRays").into()),
        });
        let pictures = [(); 2].map(|_| Bloom::texture(context, size, 1).1.remove(0));
        Self::with(context, size, |view, constants| {
            let bound = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let sun = || bound(0, constants.as_entire_binding());
            let picture = |binding, view| bound(binding, wgpu::BindingResource::TextureView(view));
            let (keep, scale) = if anti_aliasing.samples() > 1 {
                ("kept_samples_main", None)
            } else {
                let scale = ("world_scale", anti_aliasing.scale() as f64);
                ("kept_main", Some(scale))
            };
            let kept = vec![
                sun(),
                picture(1, world),
                picture(2, &depth),
                picture(3, &pictures[0]),
            ];
            let mut work = vec![Dispatch::new(
                device,
                &module,
                (keep, scale.as_slice()),
                kept,
                size,
            )];
            for (pass, way) in WAYS.into_iter().enumerate() {
                let is_last = pass + 1 == WAYS.len();
                let target = if is_last {
                    view
                } else {
                    &pictures[(pass + 1) % 2]
                };
                work.push(Dispatch::new(
                    device,
                    &module,
                    (
                        "smeared_main",
                        &[("WAY", way), ("IS_LAST", f64::from(u8::from(is_last)))],
                    ),
                    vec![
                        sun(),
                        picture(3, target),
                        picture(4, &pictures[pass % 2]),
                        bound(5, wgpu::BindingResource::Sampler(&sampler)),
                    ],
                    size,
                ));
            }
            work
        })
    }

    /** Works out the light over a world of this size in pixels of the frame, from a sun at this place before the camera with
    light of this colour. The world has to have its depth still, which is gone once the interface is drawn. */
    pub fn spill(
        &self,
        recorder: &mut Recorder,
        (sun, color): (Vec3, Vec3),
        projection: Mat4,
        viewport: &Viewport,
        size: [f32; 2],
    ) {
        if self.work.is_empty() || sun.z <= 0.0 {
            return;
        }
        let looks = looks_of(projection, viewport, size);
        let place =
            (sun.truncate() / sun.z - Vec2::new(looks.z, looks.w)) / Vec2::new(looks.x, looks.y);
        let constants = SunConstants {
            way_and_strength: sun.normalize().extend(STRENGTH),
            looks,
            color: (color / color.max_element().max(1e-3)).extend(1.0),
            place,
            padding: [0.0; 2],
        };
        self.work_out(recorder, &constants);
        self.is_new.set(true);
        self.is_lit.set(true);
    }

    /** Takes the light of the last world away if there is none in the one that is complete now. */
    pub fn end_world(&self, recorder: &mut Recorder) {
        if !self.is_new.take() && self.is_lit.take() {
            self.work_out(recorder, &SunConstants::zeroed());
        }
    }

    fn work_out(&self, recorder: &mut Recorder, constants: &SunConstants) {
        let queue = &recorder.context.queue;
        queue.write_buffer(&self.constants, 0, bytemuck::bytes_of(constants));
        recorder.compute("rays of the sun", |pass| {
            for dispatch in &self.work {
                dispatch.run(pass);
            }
        });
    }
}
