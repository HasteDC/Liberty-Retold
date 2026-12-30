use std::collections::HashMap;
use std::num::NonZeroU64;
use std::ops::Range;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use glam::{Affine3, DMat3, DVec3, Mat4, Vec3, Vec4};
use liberty_platform::VertexFormat;

use crate::ShadowSettings;
use crate::interop::{GpuContext, Recorder};
use crate::scene::{SceneLights, SeenFromSun, ShadowDetail, SunMap, SunView};
use crate::shaders::ShaderCode;

const MAPS: usize = ShadowDetail::DEPTHS.len();
const PLANETS: usize = 2;
/** So many maps there are a second time, for short shadows alone. In a map only what is nearest to the sun is seen, so
something far away would hide what is close by. */
const SHORT_MAPS: usize = 3;

/** Shadows that fade out behind what throws them, as those of small things do: up to this length in metres, and with this
share of the light of the sun taken at most. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShortShadows {
    pub length: f32,
    pub darkness: f32,
}

/** The shadows of what stands in the light of the sun, as maps of how far that light gets. What throws them is given
for them alone, whether the player sees it or not, and only by its shape. Equal parts are drawn at once. */
pub(crate) struct SunShadows {
    context: Rc<GpuContext>,
    pub maps: wgpu::TextureView,
    pub short_maps: wgpu::TextureView,
    settings: ShadowSettings,
    program: Option<Program>,
    view: Option<SunView>,
    drawing: Option<Drawing>,
    /** The submission the last maps were drawn for. There is one set, so another scene in the same one has none. */
    drawn_for: u64,
}

struct Program {
    detail: ShadowDetail,
    module: wgpu::ShaderModule,
    layers: Vec<wgpu::TextureView>,
    short_layers: Vec<wgpu::TextureView>,
    views: wgpu::Buffer,
    views_stride: u32,
    views_group: wgpu::BindGroup,
    holes_layout: wgpu::BindGroupLayout,
    holes_sampler: wgpu::Sampler,
    solid_layout: wgpu::PipelineLayout,
    holed_layout: wgpu::PipelineLayout,
    pipelines: HashMap<PipelineKey, wgpu::RenderPipeline>,
}

/** The last two say whether it has holes, and whether only the faces that look away from the sun are drawn. */
type PipelineKey = (VertexFormat, wgpu::PrimitiveTopology, bool, bool);

/** A shape, and the numbers of the places it is at. */
type Repeated = (PartShape, Range<u32>);

struct Drawing {
    seen: SeenFromSun,
    maps: Vec<SunMap>,
    parts: Vec<Part>,
    short: Option<ShortShadows>,
    short_parts: Vec<Part>,
    pipelines: Vec<PipelineKey>,
    buffers: HashMap<u64, wgpu::Buffer>,
    holes: HashMap<u64, wgpu::BindGroup>,
}

/** The maps that something throws its shadow into, a bit each. */
#[derive(Clone, Copy, Debug)]
pub struct ShadowReach(u16);

const _: () = assert!(MAPS <= u16::BITS as usize);

struct Part {
    shape: PartShape,
    reach: ShadowReach,
    place: PartPlace,
}

/** The triangles of a part. Shapes are sorted, so that as little as possible changes from one to the next. */
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct PartShape {
    /** Filled in by `throw`. */
    pub pipeline: u32,
    /** The texture that says where it has holes, or 0. */
    pub holes: u64,
    pub vertices: u64,
    pub indices: u64,
    pub first: u32,
    pub count: u32,
    pub base_vertex: i32,
}

/** The rows of the turn and place of a part, seen from the sun and relative to the player. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct PartPlace([Vec4; 3]);

/** Where the vertices of a part have their position and the place in its texture. */
pub(crate) struct PartLayout {
    pub format: VertexFormat,
    pub topology: wgpu::PrimitiveTopology,
    pub stride: u64,
    pub position: wgpu::VertexAttribute,
    pub texture: Option<wgpu::VertexAttribute>,
}

/** What the scene shader has to know to read the maps. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct ShadowConstants {
    /** The columns of the turn from the space of the camera to that of the sun, and the place of the camera there. */
    sun_from_view: [Vec4; 4],
    /** For each map its middle, half its width and its radius. */
    maps: [Vec4; MAPS],
    /** For each map the nearest and the farthest distance from the sun, and how far ahead of the camera the middle of its
    sphere is. */
    distances: [Vec4; MAPS],
    /** The places of the nearest planets, seen from the camera, and their radii. */
    planets: [Vec4; PLANETS],
    /** The listed light that is the sun. */
    sun: u32,
    count: u32,
    /** How far from the camera shadows are seen. */
    reach: f32,
    padding: u32,
    /** The length and the darkness of short shadows. */
    short: Vec4,
}

impl ShadowConstants {
    /** No light has shadows. */
    pub const NONE: Self = Self {
        sun_from_view: [Vec4::ZERO; 4],
        maps: [Vec4::ZERO; MAPS],
        distances: [Vec4::ZERO; MAPS],
        planets: [Vec4::ZERO; PLANETS],
        sun: u32::MAX,
        count: 0,
        reach: 0.0,
        padding: 0,
        short: Vec4::ZERO,
    };
}

/** The space of the camera has its z axis the other way round. */
fn mirror() -> DMat3 {
    DMat3::from_diagonal(DVec3::new(1.0, 1.0, -1.0))
}

impl SunShadows {
    pub fn new(context: &Rc<GpuContext>, settings: ShadowSettings) -> Self {
        let detail = ShadowDetail::of(settings).filter(|_| SceneLights::reads_maps(context));
        let maps = |size, count: usize| {
            context.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("shadows of the sun"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: count as u32,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: Program::FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let whole = |maps: &wgpu::Texture| {
            maps.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            })
        };
        // What is not used is there all the same, as small as it can be. Short shadows are soft, and need no more than half
        // of the pixels.
        let used = detail.map_or((1, 1), |detail| (detail.size, detail.depths().len()));
        let short = detail.filter(|detail| detail.short);
        let short_size = short.map_or(1, |detail| detail.size / 2);
        let (maps, short_maps) = (maps(used.0, used.1), maps(short_size, SHORT_MAPS));
        Self {
            context: context.clone(),
            settings,
            maps: whole(&maps),
            short_maps: whole(&short_maps),
            program: detail.map(|detail| Program::new(&context.device, &maps, &short_maps, detail)),
            view: None,
            drawing: None,
            drawn_for: 0,
        }
    }

    pub fn settings(&self) -> ShadowSettings {
        self.settings
    }

    /** What the scene shader has to know of them when it is compiled, so that it only has what it needs. */
    pub fn shader_constants(&self) -> Vec<(&'static str, f64)> {
        let Some(Program { detail, .. }) = &self.program else {
            return Vec::new();
        };
        let [first, second, third] = detail.short_maps().map(|map| map as f64);
        vec![
            ("SHADOW_LOOKS", f64::from(detail.looks)),
            ("SHORT_SHADOWS", f64::from(u8::from(detail.short))),
            ("SHORT_MAP_1", first),
            ("SHORT_MAP_2", second),
            ("SHORT_MAP_3", third),
        ]
    }

    /** Has parts throw shadows until `end`. `sun` is the number of the light and its place, as seen from the camera,
    `spread` is how far from its middle the view reaches in the corners, at a distance of 1. `planets` are the places and radii of the nearest ones, which are too large for the maps. */
    pub fn begin(
        &mut self,
        submission: u64,
        sun: (usize, Vec3),
        camera: &Affine3,
        spread: f32,
        planets: &[(Vec3, f32)],
        short: Option<ShortShadows>,
    ) -> Option<ShadowConstants> {
        let program = self.program.as_ref()?;
        if self.drawn_for == submission {
            return None;
        }
        let short = short.filter(|_| program.detail.short);
        let turn = camera.matrix3.as_dmat3() * mirror();
        let player = camera.translation.as_dvec3();
        let view = SunView::aimed(self.view, player + turn * sun.1.as_dvec3(), player);
        self.view = Some(view);

        let seen = view.seen(player, turn);
        let from_player = SeenFromSun {
            turn: DMat3::IDENTITY,
            ..seen
        };
        let maps: Vec<SunMap> = view.maps(seen, spread as f64, program.detail).collect();
        let mut constants = ShadowConstants {
            sun_from_view: [
                seen.turn.x_axis.as_vec3().extend(0.0),
                seen.turn.y_axis.as_vec3().extend(0.0),
                seen.turn.z_axis.as_vec3().extend(0.0),
                seen.place.as_vec3().extend(1.0),
            ],
            sun: sun.0 as u32,
            count: maps.len() as u32,
            reach: maps.last().map_or(0.0, |map| map.depth as f32),
            short: short.map_or(Vec4::ZERO, |short| {
                Vec4::new(short.length, short.darkness, 0.0, 0.0)
            }),
            ..ShadowConstants::NONE
        };
        for (constant, (place, radius)) in constants.planets.iter_mut().zip(planets) {
            *constant = Vec4::new(place.x, place.y, -place.z, *radius);
        }
        for (index, map) in maps.iter().enumerate() {
            constants.maps[index] = map.middle_and_size();
            constants.distances[index] =
                Vec4::new(map.near as f32, map.far as f32, map.ahead as f32, 0.0);
            self.context.queue.write_buffer(
                &program.views,
                index as u64 * program.views_stride as u64,
                bytemuck::bytes_of(&map.clip_from_view(&from_player)),
            );
        }
        self.drawn_for = submission;
        self.drawing = Some(Drawing {
            seen,
            maps,
            parts: Vec::new(),
            short,
            short_parts: Vec::new(),
            pipelines: Vec::new(),
            buffers: HashMap::new(),
            holes: HashMap::new(),
        });
        Some(constants)
    }

    /** The maps that something reaches, by its place seen from the camera. None if the player can see no shadow of
    it. */
    pub fn reach(&self, place: Vec3, radius: f32) -> Option<ShadowReach> {
        let drawing = self.drawing.as_ref()?;
        let offset = drawing.seen.turn * mirror() * place.as_dvec3();
        if !drawing.maps.last()?.is_seen(offset, radius as f64) {
            return None;
        }
        let reached = drawing
            .maps
            .iter()
            .take_while(|map| map.shows(radius as f64))
            .enumerate()
            .filter(|(_, map)| map.is_reached(offset, radius as f64))
            .fold(0u16, |reached, (index, _)| reached | 1 << index);
        (reached != 0).then_some(ShadowReach(reached))
    }

    /** The maps for short shadows that something reaches. None if it is too far from all that they hold. */
    pub fn short_reach(&self, place: Vec3, radius: f32) -> Option<ShadowReach> {
        let drawing = self.drawing.as_ref()?;
        let length = f64::from(drawing.short?.length);
        let offset = drawing.seen.turn * mirror() * place.as_dvec3();
        let radius = f64::from(radius);
        let short_maps = self.program.as_ref()?.detail.short_maps();
        let reached = short_maps
            .iter()
            .filter_map(|&map| drawing.maps.get(map))
            .enumerate()
            .filter(|(_, map)| {
                map.is_reached(offset, radius)
                    && offset.z - map.center.z > -(map.radius + radius + length)
            })
            .fold(0u16, |reached, (index, _)| reached | 1 << index);
        (reached != 0).then_some(ShadowReach(reached))
    }

    /** Has a part throw its shadow, a short one or as far as it goes. `place` turns and moves it into the space of the
    camera. */
    #[allow(clippy::too_many_arguments)]
    pub fn throw(
        &mut self,
        reach: ShadowReach,
        is_short: bool,
        place: &Affine3,
        mut shape: PartShape,
        layout: &PartLayout,
        buffers: [&wgpu::Buffer; 2],
        holes: Option<&wgpu::TextureView>,
    ) {
        let (Some(drawing), Some(program)) = (&mut self.drawing, &mut self.program) else {
            return;
        };
        let holes = holes.filter(|_| layout.texture.is_some());
        let device = &self.context.device;
        // Something that throws a short shadow is closed, and does not shade itself.
        let key = (layout.format, layout.topology, holes.is_some(), is_short);
        let known = drawing.pipelines.iter().position(|known| *known == key);
        shape.pipeline = known.unwrap_or_else(|| {
            program.prepare(device, key, layout);
            drawing.pipelines.push(key);
            drawing.pipelines.len() - 1
        }) as u32;
        for (id, buffer) in [shape.vertices, shape.indices].into_iter().zip(buffers) {
            drawing.buffers.entry(id).or_insert_with(|| buffer.clone());
        }
        if let Some(view) = holes {
            drawing
                .holes
                .entry(shape.holes)
                .or_insert_with(|| program.holes(device, view));
        }
        let turn = (drawing.seen.turn * mirror()).as_mat3();
        let rows = Mat4::from(Affine3::from_mat3_translation(
            turn * place.matrix3,
            turn * place.translation,
        ))
        .transpose();
        let parts = if is_short {
            &mut drawing.short_parts
        } else {
            &mut drawing.parts
        };
        parts.push(Part {
            shape,
            reach,
            place: PartPlace([rows.x_axis, rows.y_axis, rows.z_axis]),
        });
    }

    /** Draws the maps, ahead of all that reads them. Returns whether it could. */
    pub fn end(&mut self, recorder: &mut Recorder) -> bool {
        let (Some(mut drawing), Some(program)) = (self.drawing.take(), &self.program) else {
            return false;
        };
        // What was given before a submission may have changed.
        if self.drawn_for != recorder.submission() {
            return false;
        }
        let mut parts = std::mem::take(&mut drawing.parts);
        let maps = program.layers.iter().enumerate().take(drawing.maps.len());
        self.draw_maps(recorder, program, &drawing, &mut parts, maps);
        if drawing.short.is_some() {
            let mut parts = std::mem::take(&mut drawing.short_parts);
            let short_maps = program.detail.short_maps().into_iter();
            let maps = short_maps.zip(&program.short_layers);
            let maps = maps.filter(|(map, _)| *map < drawing.maps.len());
            self.draw_maps(recorder, program, &drawing, &mut parts, maps);
        }
        true
    }

    /** Draws parts into maps, which are given with the number of the view that each is seen from. */
    fn draw_maps<'a>(
        &self,
        recorder: &mut Recorder,
        program: &Program,
        drawing: &Drawing,
        parts: &mut [Part],
        maps: impl Iterator<Item = (usize, &'a wgpu::TextureView)>,
    ) {
        parts.sort_unstable_by_key(|part| part.shape);
        let mut places: Vec<PartPlace> = Vec::with_capacity(parts.len() * 2);
        let maps: Vec<(usize, &wgpu::TextureView, Vec<Repeated>)> = maps
            .enumerate()
            .map(|(index, (view, layer))| {
                let mut run: Vec<Repeated> = Vec::new();
                for part in parts.iter().filter(|part| part.reach.0 & 1 << index != 0) {
                    let place = places.len() as u32;
                    places.push(part.place);
                    match run.last_mut() {
                        Some((shape, places)) if *shape == part.shape => places.end = place + 1,
                        _ => run.push((part.shape, place..place + 1)),
                    }
                }
                (view, layer, run)
            })
            .collect();
        let places = (!places.is_empty()).then(|| {
            recorder.vertex_ring.upload(
                &self.context.device,
                bytemuck::cast_slice(&places),
                size_of::<PartPlace>() as u64,
            )
        });
        let encoder = recorder.ahead();
        for (view, layer, run) in &maps {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadows of the sun"),
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: layer,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if let Some((_, buffer, offset)) = &places {
                pass.set_vertex_buffer(1, buffer.slice(*offset..));
                let view = *view as u32 * program.views_stride;
                pass.set_bind_group(0, &program.views_group, &[view]);
                program.draw(&mut pass, drawing, run);
            }
        }
    }
}

impl Program {
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth16Unorm;

    fn new(
        device: &wgpu::Device,
        maps: &wgpu::Texture,
        short_maps: &wgpu::Texture,
        detail: ShadowDetail,
    ) -> Self {
        const VIEW_SIZE: u64 = size_of::<Mat4>() as u64;
        let views_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow views"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(VIEW_SIZE),
                },
                count: None,
            }],
        });
        let views_stride = (VIEW_SIZE as u32)
            .next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
        let views = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow views"),
            size: views_stride as u64 * MAPS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let holes_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow holes"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layers = |maps: &wgpu::Texture| {
            (0..maps.depth_or_array_layers())
                .map(|layer| {
                    maps.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect()
        };
        let layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow"),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        Self {
            detail,
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Shadow"),
                source: wgpu::ShaderSource::Wgsl(ShaderCode::load("Shadow").into()),
            }),
            layers: layers(maps),
            short_layers: layers(short_maps),
            views_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow views"),
                layout: &views_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &views,
                        offset: 0,
                        size: NonZeroU64::new(VIEW_SIZE),
                    }),
                }],
            }),
            views,
            views_stride,
            holes_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("shadow holes"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            solid_layout: layout(&[Some(&views_layout)]),
            holed_layout: layout(&[Some(&views_layout), Some(&holes_layout)]),
            holes_layout,
            pipelines: HashMap::new(),
        }
    }

    fn holes(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow holes"),
            layout: &self.holes_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.holes_sampler),
                },
            ],
        })
    }

    /** Makes the pipeline for parts like this one, unless there is one. */
    fn prepare(&mut self, device: &wgpu::Device, key: PipelineKey, layout: &PartLayout) {
        const PLACE: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        if self.pipelines.contains_key(&key) {
            return;
        }
        let (_, topology, holed, turned_away) = key;
        let vertices = |attributes| wgpu::VertexBufferLayout {
            array_stride: layout.stride,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes,
        };
        let holed_vertex;
        let (attributes, vertex, pixel, pipeline_layout): (&[_], _, _, _) = if holed {
            let texture = layout.texture.expect("what has holes has a texture");
            holed_vertex = [layout.position, texture];
            let pixel = Some("holed_pixel_main");
            (&holed_vertex, "holed_main", pixel, &self.holed_layout)
        } else {
            (
                std::slice::from_ref(&layout.position),
                "solid_main",
                None,
                &self.solid_layout,
            )
        };
        let strip = topology == wgpu::PrimitiveTopology::TriangleStrip;
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: &[
                    Some(vertices(attributes)),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<PartPlace>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &PLACE,
                    }),
                ],
            },
            fragment: pixel.map(|pixel| wgpu::FragmentState {
                module: &self.module,
                entry_point: Some(pixel),
                compilation_options: Default::default(),
                targets: &[],
            }),
            primitive: wgpu::PrimitiveState {
                topology,
                strip_index_format: strip.then_some(wgpu::IndexFormat::Uint16),
                cull_mode: turned_away.then_some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: Self::FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    slope_scale: 2.0,
                    ..Default::default()
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert(key, pipeline);
    }

    /** Draws shapes, each at all its places at once, and changes only what differs from the one before. */
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, drawing: &Drawing, run: &[Repeated]) {
        let mut bound: Option<&PartShape> = None;
        for (shape, places) in run {
            if bound.is_none_or(|bound| bound.pipeline != shape.pipeline) {
                pass.set_pipeline(&self.pipelines[&drawing.pipelines[shape.pipeline as usize]]);
            }
            if bound.is_none_or(|bound| bound.vertices != shape.vertices) {
                pass.set_vertex_buffer(0, drawing.buffers[&shape.vertices].slice(..));
            }
            if bound.is_none_or(|bound| bound.indices != shape.indices) {
                let indices = drawing.buffers[&shape.indices].slice(..);
                pass.set_index_buffer(indices, wgpu::IndexFormat::Uint16);
            }
            if shape.holes != 0 && bound.is_none_or(|bound| bound.holes != shape.holes) {
                pass.set_bind_group(1, &drawing.holes[&shape.holes], &[]);
            }
            pass.draw_indexed(
                shape.first..shape.first + shape.count,
                shape.base_vertex,
                places.clone(),
            );
            bound = Some(shape);
        }
    }
}
