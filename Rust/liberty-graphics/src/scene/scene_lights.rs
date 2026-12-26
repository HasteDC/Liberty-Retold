use std::num::NonZeroU64;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec4, Vec4Swizzles};
use liberty_platform::LightType;

use crate::fixed_function::LightConstants;
use crate::graphics_settings::GraphicsSettings;
use crate::interop::{GpuContext, RecorderRef, next_resource_id};
use crate::scene::{LightGrid, LightReach, ListedLight};

/** The buffers a pixel reads: the lights, the cells, the entries of the cells, and the curves. */
const BUFFERS: usize = 4;

/** What colours are raised to for their energy, as in scene.wgsl. */
const DISPLAY_GAMMA: f32 = 2.2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct ListedLightConstants {
    light: LightConstants,
    group: u32,
    from_effect: u32,
    /** The number of the light's curve, from 1. */
    curve: u32,
    padding: u32,
}

/** The lights of the scene, sorted into the cells of the view for the scene shader. */
pub(crate) struct SceneLights {
    context: Rc<GpuContext>,
    pub layout: wgpu::BindGroupLayout,
    lights: Vec<ListedLight>,
    grid: LightGrid,
    constants: Vec<ListedLightConstants>,
    curves: Vec<f32>,
    /** The projection and the view the grid was built for. */
    built: Option<(Mat4, Mat4)>,
    /** The submission the buffers were written for, and their bind group. */
    written: Option<(u64, u64, wgpu::BindGroup)>,
    cells: bool,
    /** Whether the lights add up by their energy. */
    linear: bool,
}

impl SceneLights {
    /** Whether the pixel shader of this device can read the buffers. */
    pub fn supported(context: &GpuContext) -> bool {
        context.device.limits().max_storage_buffers_per_shader_stage as usize >= BUFFERS
    }

    pub fn new(context: &Rc<GpuContext>) -> Self {
        let device = &context.device;
        let entries: [wgpu::BindGroupLayoutEntry; BUFFERS] =
            std::array::from_fn(|binding| wgpu::BindGroupLayoutEntry {
                binding: binding as u32,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            });
        Self {
            context: context.clone(),
            layout: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("scene lights"),
                entries: &entries,
            }),
            lights: Vec::new(),
            grid: LightGrid::default(),
            constants: Vec::new(),
            curves: Vec::new(),
            built: None,
            written: None,
            cells: Self::use_cells(),
            linear: GraphicsSettings::linear_light(),
        }
    }

    /** Tests can have every pixel look at all lights, which has to give the same picture. */
    #[cfg(feature = "testing")]
    fn use_cells() -> bool {
        liberty_platform::Settings::get_value("Graphics", "LightCells")
            .is_none_or(|value| value != "0")
    }

    #[cfg(not(feature = "testing"))]
    fn use_cells() -> bool {
        true
    }

    /** What the scene shader has to know of the list and the grid. */
    pub fn shader_constants() -> [(&'static str, f64); 9] {
        [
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
            (
                "LINEAR_LIGHT",
                GraphicsSettings::linear_light() as u32 as f64,
            ),
        ]
    }

    pub fn set_lights(&mut self, lights: Vec<ListedLight>) {
        self.lights = lights;
        self.built = None;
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
            let mut light = LightConstants::new(&listed.light, view);
            if self.linear {
                for color in [&mut light.ambient, &mut light.diffuse, &mut light.specular] {
                    *color = color.max(Vec4::ZERO).powf(DISPLAY_GAMMA);
                }
            }
            self.constants.push(ListedLightConstants {
                light,
                group: listed.group as u32,
                from_effect: listed.from_effect as u32,
                curve: curve as u32,
                padding: 0,
            });
        }
        let cells = self.cells;
        self.grid.build(
            projection,
            self.constants.iter().map(|constants| {
                let light = &constants.light;
                let everywhere =
                    light.position.w == LightType::Directional.0 as f32 && constants.curve == 0;
                if everywhere || !cells {
                    LightReach::Everything
                } else {
                    LightReach::Sphere {
                        center: light.position.xyz(),
                        radius: light.direction.w * ListedLight::REACH,
                    }
                }
            }),
        );
    }

    fn upload(&self, recorder: &RecorderRef) -> wgpu::BindGroup {
        const NOTHING: &[u8] = &[0; size_of::<ListedLightConstants>()];
        let device = &self.context.device;
        let alignment = device.limits().min_storage_buffer_offset_alignment as u64;
        let data: [&[u8]; BUFFERS] = [
            bytemuck::cast_slice(&self.constants),
            bytemuck::cast_slice(&self.grid.cells),
            bytemuck::cast_slice(&self.grid.entries),
            bytemuck::cast_slice(&self.curves),
        ];
        let written = data.map(|values| {
            let values = if values.is_empty() { NOTHING } else { values };
            let (_, buffer, offset) = recorder
                .borrow_mut()
                .storage_ring
                .upload(device, values, alignment);
            (buffer, offset, NonZeroU64::new(values.len() as u64))
        });
        let entries: [wgpu::BindGroupEntry; BUFFERS] =
            std::array::from_fn(|binding| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &written[binding].0,
                    offset: written[binding].1,
                    size: written[binding].2,
                }),
            });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene lights"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}
