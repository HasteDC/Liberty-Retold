use std::num::NonZeroU64;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use glam::{Affine3, Mat3, Mat4, Vec3, Vec4, Vec4Swizzles};
use liberty_platform::LightType;

use crate::fixed_function::LightConstants;
use crate::interop::{GpuContext, RecorderRef, next_resource_id};
use crate::scene::{
    FogGlow, LightGrid, LightReach, ListedLight, ShadowConstants, SunShadows, Surroundings,
};

/** The buffers a pixel reads: the lights, the cells, the entries of the cells, the curves, what else there is to know
of the scene, and the light of the sky. */
const BUFFERS: usize = 6;
const SKY_MAP: u32 = 6;
const SKY_SAMPLER: u32 = 7;
const SHADOW_MAPS: u32 = 8;
const SHADOW_SAMPLER: u32 = 9;
const SHORT_SHADOW_MAPS: u32 = 10;

/** What colours are raised to for their energy, as in scene.wgsl. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct ListedLightConstants {
    light: LightConstants,
    group: u32,
    from_effect: u32,
    /** The number of the light's curve, from 1. */
    curve: u32,
    length: f32,
}

/** What the scene shader has to know once for the whole scene. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct SceneConstants {
    /** The columns of the turn from the space of the camera to that of the sky. */
    sky_from_view: [Vec4; 3],
    shadows: ShadowConstants,
}

struct SceneMaps {
    sky: wgpu::TextureView,
    sky_sampler: wgpu::Sampler,
    shadows: wgpu::TextureView,
    short_shadows: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
}

/** The lights of the scene, sorted into the cells of the view for the scene shader. */
pub(crate) struct SceneLights {
    context: Rc<GpuContext>,
    pub layout: wgpu::BindGroupLayout,
    lights: Vec<ListedLight>,
    scene: SceneConstants,
    sky_light: wgpu::Buffer,
    camera: Affine3,
    /** Where the sun was in the world when shadows were last thrown. */
    last_sun: Option<Vec3>,
    /** The sky and the shadows of the sun, if the device can read them. */
    maps: Option<SceneMaps>,
    grid: LightGrid,
    constants: Vec<ListedLightConstants>,
    curves: Vec<f32>,
    /** The projection and the view the grid was built for. */
    built: Option<(Mat4, Mat4)>,
    /** The submission the buffers were written for, and their bind group. */
    written: Option<(u64, u64, wgpu::BindGroup)>,
}

impl SceneLights {
    /** A light that shines farther than this can be a sun. */
    const SUN_RANGE: f32 = 10000.0;
    /** If it is no closer than this, or its shadows would grow too large. */
    const SUN_DISTANCE: f32 = 1000.0;
    /** One that shines the same way everywhere may be closer. But the lightning of a nebula is a light where the player is,
    and throws no shadows. */
    const PARALLEL_DISTANCE: f32 = 100.0;

    /** Whether the pixel shader of this device can read the buffers. */
    pub fn supported(context: &GpuContext) -> bool {
        context.device.limits().max_storage_buffers_per_shader_stage as usize >= BUFFERS
    }

    pub fn new(
        context: &Rc<GpuContext>,
        surroundings: &Surroundings,
        shadows: &SunShadows,
    ) -> Self {
        let device = &context.device;
        let maps = Self::reads_maps(context).then(|| {
            let smooth = wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            };
            SceneMaps {
                sky: surroundings.map.clone(),
                sky_sampler: device.create_sampler(&smooth),
                shadows: shadows.maps.clone(),
                short_shadows: shadows.short_maps.clone(),
                shadow_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                    compare: Some(wgpu::CompareFunction::LessEqual),
                    ..smooth
                }),
            }
        });
        Self {
            context: context.clone(),
            layout: Self::layout(context),
            lights: Vec::new(),
            scene: SceneConstants {
                sky_from_view: [Vec4::ZERO; 3],
                shadows: ShadowConstants::NONE,
            },
            camera: Affine3::IDENTITY,
            last_sun: None,
            sky_light: surroundings.light.clone(),
            maps,
            grid: LightGrid::default(),
            constants: Vec::new(),
            curves: Vec::new(),
            built: None,
            written: None,
        }
    }

    /** How shaders see the bind group of the lights. */
    pub fn layout(context: &GpuContext) -> wgpu::BindGroupLayout {
        let mut entries: Vec<wgpu::BindGroupLayoutEntry> = (0..BUFFERS)
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding: binding as u32,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect();
        if Self::reads_maps(context) {
            let map = |binding, ty| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty,
                count: None,
            };
            entries.push(map(
                SKY_MAP,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::Cube,
                    multisampled: false,
                },
            ));
            entries.push(map(
                SKY_SAMPLER,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ));
            for maps in [SHADOW_MAPS, SHORT_SHADOW_MAPS] {
                entries.push(map(
                    maps,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ));
            }
            entries.push(map(
                SHADOW_SAMPLER,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
            ));
        }
        context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("scene lights"),
                entries: &entries,
            })
    }

    /** Whether the device can read the maps of the scene. The shaders of OpenGL cannot read the depth that shadow maps
    are made of, but only compare with it. */
    pub fn reads_maps(context: &GpuContext) -> bool {
        !context.is_opengl()
    }

    /** What the scene shader has to know of the list, the grid and the maps. */
    pub fn shader_constants(context: &GpuContext) -> Vec<(&'static str, f64)> {
        let mut constants = vec![
            ("GRID_COLUMNS", LightGrid::COLUMNS as f64),
            ("GRID_ROWS", LightGrid::ROWS as f64),
            ("GRID_SLICES", LightGrid::SLICES as f64),
            ("GRID_FIRST_DEPTH", LightGrid::FIRST_DEPTH as f64),
            (
                "GRID_SLICES_PER_OCTAVE",
                LightGrid::SLICES_PER_OCTAVE as f64,
            ),
            ("CURVE_STEPS", ListedLight::CURVE_STEPS as f64),
            ("LIGHT_REACH", ListedLight::REACH as f64),
            ("EVERY_GROUP", ListedLight::EVERY_GROUP as f64),
        ];
        if Self::reads_maps(context) {
            constants.push(("SKY_STEPS", Surroundings::STEPS as f64));
        }
        constants
    }

    /** Sets the lights as seen from a camera, which is given by its place and orientation. */
    pub fn set_lights(&mut self, lights: Vec<ListedLight>, camera: Affine3) {
        // The space of the camera and that of the sky both have their z axis the other way round.
        let mirror = Mat3::from_diagonal(Vec3::new(1.0, 1.0, -1.0));
        let sky_from_view = mirror * camera.matrix3 * mirror;
        self.scene = SceneConstants {
            sky_from_view: [
                sky_from_view.x_axis.extend(0.0),
                sky_from_view.y_axis.extend(0.0),
                sky_from_view.z_axis.extend(0.0),
            ],
            shadows: ShadowConstants::NONE,
        };
        self.camera = camera;
        self.lights = lights;
        self.built = None;
    }

    pub fn camera(&self) -> Affine3 {
        self.camera
    }

    /** The light that throws the shadows, with its place seen from the camera: the brightest one that shines far. Of two
    that are about as bright, it stays the one it was. */
    pub fn sun(&mut self) -> Option<(usize, Vec3)> {
        const STAYS_LONGER: f32 = 1.3;
        const SAME_PLACE: f32 = 100.0;
        let camera = self.camera;
        let in_world = |place: Vec3| camera.transform_point3(Vec3::new(place.x, place.y, -place.z));
        let (index, place, _) = self
            .lights
            .iter()
            .enumerate()
            .filter(|(_, listed)| {
                let least = if listed.is_parallel() {
                    Self::PARALLEL_DISTANCE
                } else {
                    Self::SUN_DISTANCE
                };
                !listed.from_effect
                    && listed.light.range > Self::SUN_RANGE
                    && listed.light.position.length() > least
            })
            .map(|(index, listed)| {
                let place = listed.origin(&camera);
                let was_it = self
                    .last_sun
                    .is_some_and(|last| last.distance(in_world(place)) < SAME_PLACE);
                let preference = if was_it { STAYS_LONGER } else { 1.0 };
                (index, place, Self::brightness(listed) * preference)
            })
            .filter(|(_, _, brightness)| *brightness > 0.0)
            .max_by(|(_, _, one), (_, _, other)| one.total_cmp(other))?;
        self.last_sun = Some(in_world(place));
        Some((index, place))
    }

    /** The place of the sun before the camera, and the energy of its light. */
    pub fn sunlight(&mut self) -> Option<(Vec3, Vec3)> {
        let (index, place) = self.sun()?;
        Some((place, self.lights[index].light.diffuse.truncate()))
    }

    /** What glows in fog that ends at this distance: all lights that shine from somewhere near. */
    pub fn glows(&self, fog_end: f32) -> Vec<FogGlow> {
        self.lights
            .iter()
            .filter(|listed| listed.light.range <= Self::SUN_RANGE)
            .filter_map(FogGlow::of)
            .filter(|glow| glow.is_seen(fog_end))
            .collect()
    }

    /** How bright a light is for the player. */
    fn brightness(listed: &ListedLight) -> f32 {
        let diffuse = listed.light.diffuse.xyz().element_sum();
        if listed.is_parallel() {
            return diffuse;
        }
        let share = listed.light.position.length() / listed.light.range;
        if share >= 1.0 {
            return 0.0;
        }
        let reaching = listed.curve.as_ref().map_or(1.0, |curve| {
            curve[(share * ListedLight::CURVE_STEPS as f32) as usize]
        });
        diffuse * reaching
    }

    /** Has shaders read other maps from now on. */
    pub fn set_shadow_maps(&mut self, shadows: &SunShadows) {
        if let Some(maps) = &mut self.maps {
            maps.shadows = shadows.maps.clone();
            maps.short_shadows = shadows.short_maps.clone();
        }
        self.set_shadows(ShadowConstants::NONE);
    }

    pub fn set_shadows(&mut self, shadows: ShadowConstants) {
        self.scene.shadows = shadows;
        self.written = None;
    }

    /** Sorts the lights into cells for draws with this projection and view, unless they are already. */
    pub fn prepare(&mut self, recorder: &RecorderRef, projection: Mat4, view: Mat4) {
        if self.built != Some((projection, view)) {
            self.build(projection, view);
            self.built = Some((projection, view));
            self.written = None;
        }
        let submission = recorder.borrow().submission();
        if self
            .written
            .as_ref()
            .is_none_or(|(written, _, _)| *written != submission)
        {
            self.written = Some((submission, next_resource_id(), self.upload(recorder)));
        }
    }

    /** The bind group of the last lights prepared. */
    pub fn group(&self) -> Option<(u64, &wgpu::BindGroup)> {
        self.written.as_ref().map(|(_, id, group)| (*id, group))
    }

    fn build(&mut self, projection: Mat4, view: Mat4) {
        self.constants.clear();
        self.curves.clear();
        let mut curves: Vec<&Rc<[f32]>> = Vec::new();
        for listed in &self.lights {
            let curve = listed.curve.as_ref().map_or(0, |curve| {
                let known = curves.iter().position(|known| Rc::ptr_eq(known, curve));
                known.unwrap_or_else(|| {
                    assert_eq!(curve.len(), ListedLight::CURVE_STEPS + 1);
                    self.curves.extend_from_slice(curve);
                    curves.push(curve);
                    curves.len() - 1
                }) + 1
            });
            self.constants.push(ListedLightConstants {
                light: LightConstants::new(&listed.light, view),
                group: listed.group as u32,
                from_effect: listed.from_effect as u32,
                curve: curve as u32,
                length: listed.length,
            });
        }
        self.grid.build(
            projection,
            self.constants.iter().map(|constants| {
                let light = &constants.light;
                let everywhere =
                    light.position.w == LightType::Directional.0 as f32 && constants.curve == 0;
                if everywhere {
                    LightReach::Everything
                } else {
                    let half = constants.length * 0.5;
                    LightReach::Sphere {
                        center: light.position.xyz() + light.direction.xyz() * half,
                        radius: light.direction.w * ListedLight::REACH + half,
                    }
                }
            }),
        );
    }

    fn upload(&self, recorder: &RecorderRef) -> wgpu::BindGroup {
        const NOTHING: &[u8] = &[0; size_of::<ListedLightConstants>()];
        let device = &self.context.device;
        let alignment = device.limits().min_storage_buffer_offset_alignment as u64;
        let data: [&[u8]; BUFFERS - 1] = [
            bytemuck::cast_slice(&self.constants),
            bytemuck::cast_slice(&self.grid.cells),
            bytemuck::cast_slice(&self.grid.entries),
            bytemuck::cast_slice(&self.curves),
            bytemuck::bytes_of(&self.scene),
        ];
        let written = data.map(|values| {
            let values = if values.is_empty() { NOTHING } else { values };
            let (_, buffer, offset) = recorder
                .borrow_mut()
                .storage_ring
                .upload(device, values, alignment);
            (buffer, offset, NonZeroU64::new(values.len() as u64))
        });
        let mut entries: Vec<wgpu::BindGroupEntry> = (0..BUFFERS)
            .map(|binding| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: match written.get(binding) {
                    Some((buffer, offset, size)) => {
                        wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer,
                            offset: *offset,
                            size: *size,
                        })
                    }
                    None => self.sky_light.as_entire_binding(),
                },
            })
            .collect();
        if let Some(maps) = &self.maps {
            for (binding, resource) in [
                (SKY_MAP, wgpu::BindingResource::TextureView(&maps.sky)),
                (
                    SKY_SAMPLER,
                    wgpu::BindingResource::Sampler(&maps.sky_sampler),
                ),
                (
                    SHADOW_MAPS,
                    wgpu::BindingResource::TextureView(&maps.shadows),
                ),
                (
                    SHADOW_SAMPLER,
                    wgpu::BindingResource::Sampler(&maps.shadow_sampler),
                ),
                (
                    SHORT_SHADOW_MAPS,
                    wgpu::BindingResource::TextureView(&maps.short_shadows),
                ),
            ] {
                entries.push(wgpu::BindGroupEntry { binding, resource });
            }
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene lights"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}
