use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use liberty_platform::LightType;

use crate::AntiAliasing;
use crate::graphics_settings::GraphicsSettings;
use crate::interop::{GpuContext, Recorder, Viewport};
use crate::scene::{LightSource, ListedLight, SceneLights};
use crate::shaders::ShaderCode;
use crate::world_image::WorldImage;

const DISTANCE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const LIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
const GLOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/** The places of the bind groups of the scene and of the fog, as in the shaders. */
const SCENE_GROUP: u32 = 2;
const FOG_GROUP: u32 = 3;

/** Fog that the sun shines into. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SunlitFog {
    /** The colour that all of it was drawn with. */
    pub color: Vec3,
    /** Where it begins, and from where on nothing is seen through it, in metres before the camera. */
    pub start: f32,
    pub end: f32,
    /** How much of it was drawn, from 0 to 1: less on the edge of a nebula. */
    pub amount: f32,
    /** How much of the light of the sun gets into it, from 0 to 1. */
    pub sunlight: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct FogConstants {
    color_and_sunlight: Vec4,
    direction: Vec4,
    range: Vec4,
    amount: f32,
    padding: [f32; 3],
}

impl FogConstants {
    /** For a picture of this size, of which the viewport is what the projection shows. */
    fn new(fog: &SunlitFog, projection: Mat4, viewport: &Viewport, size: [f32; 2]) -> Self {
        // The way from the middle of the view to its edges at a distance of 1.
        let (wide, high) = (projection.x_axis.x.recip(), projection.y_axis.y.recip());
        let across = 2.0 * size[0] / viewport.width;
        let down = 2.0 * size[1] / viewport.height;
        let left = 2.0 * viewport.top_left_x / viewport.width + 1.0;
        let top = 2.0 * viewport.top_left_y / viewport.height + 1.0;
        // A depth is `least + span * (z.z + w.z / distance)`.
        let least = viewport.min_depth;
        let span = viewport.max_depth - least;
        Self {
            color_and_sunlight: fog.color.extend(fog.sunlight.clamp(0.0, 1.0)),
            direction: Vec4::new(wide * across, -high * down, -wide * left, high * top),
            range: Vec4::new(
                fog.start,
                fog.end,
                least + span * projection.z_axis.z,
                span * projection.w_axis.z,
            ),
            amount: fog.amount,
            padding: [0.0; 3],
        }
    }
}

/** A light that glows in the fog around it. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct FogGlow {
    /** Before the camera. */
    place: Vec3,
    half_distance: f32,
    energy: Vec3,
    reach: f32,
}

impl FogGlow {
    /** Some lamps are many times brighter than white, made at a time when that was as good as white. */
    const BRIGHTEST: f32 = 4.0;
    /** How far it glows, in half distances. Farther away it would only change the colour of the whole fog. */
    const FARTHEST: f32 = 5.5;
    /** Less than this cannot be seen, as energy that a look across the fog would add up. */
    const FAINTEST: f32 = 1e-5;

    /** How strongly the light from this glows. */
    fn strength(source: LightSource) -> f32 {
        match source {
            LightSource::Lamp => 0.25,
            LightSource::Engine => 0.25,
            LightSource::Shot => 0.25,
            LightSource::Hit => 0.25,
            LightSource::Explosion => 0.25,
            LightSource::Effect => 0.25,
        }
    }

    pub fn of(listed: &ListedLight) -> Option<Self> {
        let light = &listed.light;
        // The part of all sides that it shines to.
        let share = match light.r#type {
            LightType::Point => 1.0,
            LightType::Spot => (1.0 - (light.phi * 0.5).cos()) * 0.5,
            _ => return None,
        };
        let near = match &listed.curve {
            Some(curve) => curve.first().copied().unwrap_or_default(),
            None => 1.0 / light.constant_attenuation.max(1e-3),
        };
        let energy = light.diffuse.truncate() * near.powf(2.2);
        let energy = energy * (Self::BRIGHTEST / energy.max_element().max(Self::BRIGHTEST)) * share;
        // What shines from a line does so from a ball that is a little larger.
        let point = listed.half_distance().max(0.1);
        let half_distance = point + listed.length * 0.25;
        Some(Self {
            place: light.position + light.direction.normalize_or_zero() * (listed.length * 0.5),
            half_distance,
            energy: energy * (Self::strength(listed.source) * (point / half_distance).sqrt()),
            reach: (light.range * ListedLight::REACH).min(half_distance * Self::FARTHEST)
                + listed.length * 0.5,
        })
    }

    pub fn is_seen(&self, fog_end: f32) -> bool {
        self.place.z + self.reach > 0.0
            && self.place.z - self.reach < fog_end
            && self.energy.max_element() * self.half_distance / fog_end > Self::FAINTEST
    }
}

struct Step {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    /** What it draws. The last step draws into the world. */
    target: Option<wgpu::TextureView>,
    /** Whether it draws the glow of every light, instead of a whole picture. */
    glows: bool,
}

/** The light of the sun in the fog around the player, with the shadows of what stands in it. */
pub(crate) struct FogLight {
    constants: wgpu::Buffer,
    steps: Vec<Step>,
}

impl FogLight {
    /** Whether the device can light fog in a world of this format, which has to keep what is brighter than white. It has to
    read the depth of the world and the shadows. */
    pub fn supported(context: &GpuContext, format: wgpu::TextureFormat) -> bool {
        format == WorldImage::HIGH_RANGE_FORMAT
            && GraphicsSettings::shadows() > 0
            && SceneLights::supported(context)
            && SceneLights::reads_maps(context)
            && WorldImage::reads_depth(context)
    }

    /** For a world of this format and depth, and a frame of this size. */
    pub fn new(
        context: &GpuContext,
        depth: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        frame: [u32; 2],
        anti_aliasing: AntiAliasing,
    ) -> Option<Self> {
        context.attempt("light in fog", || {
            Self::build(context, depth, format, frame, anti_aliasing)
        })
    }

    fn build(
        context: &GpuContext,
        depth: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        frame: [u32; 2],
        anti_aliasing: AntiAliasing,
    ) -> Self {
        let device = &context.device;
        let samples = anti_aliasing.samples();
        let constants = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fog"),
            size: size_of::<FogConstants>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let depth = WorldImage::readable(depth);
        let picture = |format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("light in fog"),
                    size: wgpu::Extent3d {
                        width: (frame[0] / 2).max(1),
                        height: (frame[1] / 2).max(1),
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
        let distance = picture(DISTANCE_FORMAT);
        let (light, smooth) = (picture(LIGHT_FORMAT), picture(LIGHT_FORMAT));
        let glow = picture(GLOW_FORMAT);

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FogLight"),
            source: wgpu::ShaderSource::Wgsl(ShaderCode::load("FogLight").into()),
        });
        let scene_layout = SceneLights::layout(context);
        let scene_constants = SceneLights::shader_constants(context);
        // What a step reads, by its number in the shader, and whether it is depth.
        let step = |entry_point, others, reads: &[(u32, &wgpu::TextureView, bool)], target| {
            let mut constants_of_step = scene_constants.clone();
            constants_of_step.push(("OTHER_SURFACE", f64::from(u8::from(others))));
            let mut layout = vec![wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }];
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: constants.as_entire_binding(),
            }];
            for &(binding, view, is_depth) in reads {
                layout.push(wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: if is_depth {
                            wgpu::TextureSampleType::Depth
                        } else {
                            wgpu::TextureSampleType::Float { filterable: false }
                        },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: is_depth && samples > 1,
                    },
                    count: None,
                });
                entries.push(wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                });
            }
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(entry_point),
                entries: &layout,
            });
            let (target_format, target): (_, Option<&wgpu::TextureView>) = target;
            let module = &module;
            let glows = target_format == GLOW_FORMAT && target.is_some();
            let glow_buffers = [Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<FogGlow>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
            })];
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(entry_point),
                        bind_group_layouts: &[None, None, Some(&scene_layout), Some(&layout)],
                        immediate_size: 0,
                    }),
                ),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(if glows {
                        "fog_glow_vertex_main"
                    } else {
                        "screen_vertex_main"
                    }),
                    compilation_options: Default::default(),
                    buffers: if glows { &glow_buffers } else { &[] },
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry_point),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants_of_step,
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: match target {
                            None => Some(Self::CHANGE),
                            Some(_) => glows.then_some(Self::ADD),
                        },
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if glows {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: if target.is_none() { samples } else { 1 },
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            });
            Step {
                pipeline,
                group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(entry_point),
                    layout: &layout,
                    entries: &entries,
                }),
                target: target.cloned(),
                glows,
            }
        };
        let (find, change) = if samples > 1 {
            (
                "fog_distance_samples_pixel_main",
                "fog_change_samples_pixel_main",
            )
        } else {
            ("fog_distance_pixel_main", "fog_change_pixel_main")
        };
        let changes = |others| {
            step(
                change,
                others,
                &[
                    (1, &depth, true),
                    (2, &distance, false),
                    (3, &smooth, false),
                    (4, &glow, false),
                ],
                (format, None),
            )
        };
        let mut steps = vec![
            step(
                find,
                false,
                &[(1, &depth, true)],
                (DISTANCE_FORMAT, Some(&distance)),
            ),
            step(
                "fog_sunlit_pixel_main",
                false,
                &[(2, &distance, false)],
                (LIGHT_FORMAT, Some(&light)),
            ),
            step(
                "fog_smooth_pixel_main",
                false,
                &[(2, &distance, false), (3, &light, false)],
                (LIGHT_FORMAT, Some(&smooth)),
            ),
            step(
                "fog_glow_pixel_main",
                false,
                &[(2, &distance, false)],
                (GLOW_FORMAT, Some(&glow)),
            ),
            changes(false),
        ];
        if samples > 1 {
            steps.push(changes(true));
        }
        Self { constants, steps }
    }

    const ADD: wgpu::BlendState = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent::REPLACE,
    };

    /** Multiplies the world with the alpha of the light, adds its colour, and leaves the alpha of the world. */
    const CHANGE: wgpu::BlendState = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    };

    /** Changes the colour of the fog in the world, which is of this size and has been drawn with this projection. `scene` is
    the bind group of the lights of the scene, and `glows` are those that glow. */
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        recorder: &mut Recorder,
        fog: &SunlitFog,
        projection: Mat4,
        viewport: &Viewport,
        scene: &wgpu::BindGroup,
        glows: &[FogGlow],
        world: (&wgpu::TextureView, [u32; 2]),
    ) {
        let (world, size) = world;
        let scale = recorder.scale();
        let frame = size.map(|length| length as f32 / scale);
        let constants = FogConstants::new(fog, projection, viewport, frame);
        let queue = recorder.context.queue.clone();
        queue.write_buffer(&self.constants, 0, bytemuck::bytes_of(&constants));
        let instances = (!glows.is_empty()).then(|| {
            let device = &recorder.context.device;
            let bytes = bytemuck::cast_slice(glows);
            recorder.vertex_ring.upload(device, bytes, 4)
        });
        for step in &self.steps {
            let shown = step.target.is_none().then_some(viewport);
            let target = step.target.as_ref().unwrap_or(world);
            recorder.draw_picture(target, size, shown, |pass| {
                pass.set_pipeline(&step.pipeline);
                pass.set_bind_group(SCENE_GROUP, scene, &[]);
                pass.set_bind_group(FOG_GROUP, &step.group, &[]);
                if !step.glows {
                    pass.draw(0..3, 0..1);
                } else if let Some((_, buffer, offset)) = &instances {
                    pass.set_vertex_buffer(0, buffer.slice(*offset..));
                    pass.draw(0..4, 0..glows.len() as u32);
                }
            });
        }
    }
}
