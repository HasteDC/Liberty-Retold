
// Lights the world for every pixel. Compiled after fixed_function.wgsl, whose vertices and texture stages it uses:
// the light takes the place of the colours that file works out at every vertex.

struct SceneVertex {
    @builtin(position) @invariant position: vec4<f32>,
    @location(0) diffuse: vec4<f32>,
    @location(1) specular: vec4<f32>,
    @location(2) texture0: vec4<f32>,
    @location(3) texture1: vec4<f32>,
    @location(4) texture2: vec4<f32>,
    @location(5) texture3: vec4<f32>,
    @location(6) texture4: vec4<f32>,
    @location(7) texture5: vec4<f32>,
    @location(8) texture6: vec4<f32>,
    @location(9) texture7: vec4<f32>,
    @location(10) fog: vec2<f32>,
    @location(11) view_position: vec3<f32>,
    @location(12) normal: vec4<f32>,
};

struct Surface {
    // Seen from the camera.
    @location(11) view_position: vec3<f32>,
    // The direction, and the length the normal had at the vertices: a scaled object is lit by both.
    @location(12) normal: vec4<f32>,
};

// What the lights add up to at a point.
struct Light {
    ambient: vec3<f32>,
    diffuse: vec3<f32>,
    specular: vec3<f32>,
};

// A light of the whole scene, whose colours are energy already. The grid divides the view into cells, each with the lights that reach it.
struct ListedLight {
    light: LightData,
    group: u32,
    from_effect: u32,
    curve: u32,
    padding: u32,
};

// Set in lighting_flags beside the LIGHTING flags: whether the listed lights shine on this draw, whether those of
// effects do too, and from LIGHTING_GROUP_SHIFT on the group of the lights that do.
const LIGHTING_LISTED: u32 = 32u;
const LIGHTING_EFFECTS: u32 = 64u;
const LIGHTING_GROUP_SHIFT: u32 = 8u;

override GRID_COLUMNS: u32;
override GRID_ROWS: u32;
override GRID_SLICES: u32;
override GRID_FIRST_DEPTH: f32;
override GRID_SLICES_PER_OCTAVE: f32;
override CURVE_STEPS: u32;
override LIGHT_REACH: f32;
override EVERY_GROUP: u32;
// Whether light adds up by its energy, as it does in nature, and shines brighter than white.
override LINEAR_LIGHT: bool;

// Colours are kept as the display shows them, which is their energy to the power of 1 / DISPLAY_GAMMA. Multiplying
// two such colours multiplies their energies too, so that only sums have to be made of the energy itself.
const DISPLAY_GAMMA: f32 = 2.2;
// How fast a surface gets darker as it turns away from a light. 1 is right in nature, and the DISPLAY_GAMMA gives what
// the game was made for. In between, planets keep their soft edge between day and night, and ships do not look flat.
const TURNING_CONTRAST: f32 = 1.5;
// The game gave everything much light from all sides and little from its lamps and suns, which looks flat. These are
// the shares of that light which are used, so that shadows get deeper and what faces a light gets brighter.
const AMBIENT_SHARE: f32 = 0.6;
const LAMP_SHARE: f32 = 1.4;
// Light on a surface is kept as it is up to LIGHT_KNEE, and gets no brighter than LIGHT_LIMIT. Some lamps are many
// times brighter than white, made at a time when that was as good as white.
const LIGHT_KNEE: f32 = 0.8;
const LIGHT_LIMIT: f32 = 1.6;
// Far beyond what the texture stages can make of light at its limit.
const BRIGHTEST: f32 = 64.0;

@group(2) @binding(0) var<storage, read> listed_lights: array<ListedLight>;
// The first entry and the number of entries of every cell, and last of the lights that reach all cells.
@group(2) @binding(1) var<storage, read> grid_cells: array<vec2<u32>>;
@group(2) @binding(2) var<storage, read> grid_entries: array<u32>;
@group(2) @binding(3) var<storage, read> light_curves: array<f32>;

@vertex
fn scene_vertex_main(input: VertexInput) -> SceneVertex {
    let vertex = transformed_vertex(input, false);
    let position = (transforms.world.world_view * vec4<f32>(input.position.xyz, 1.0)).xyz;
    let normal_matrix = mat3x3<f32>(transforms.world.normal[0].xyz, transforms.world.normal[1].xyz, transforms.world.normal[2].xyz);
    let normal = normal_matrix * input.normal;
    let size = length(normal);
    let direction = select(vec3<f32>(0.0), normal / size, size > 0.0);
    let normalized = (lighting.lighting_flags & LIGHTING_NORMALIZE_NORMALS) != 0u;
    return SceneVertex(
        vertex.position, vertex.diffuse, vertex.specular,
        vertex.texture0, vertex.texture1, vertex.texture2, vertex.texture3,
        vertex.texture4, vertex.texture5, vertex.texture6, vertex.texture7,
        vertex.fog, position, vec4<f32>(direction, select(size, 1.0, normalized)));
}

fn energy_of(colour: vec3<f32>) -> vec3<f32> {
    if (!LINEAR_LIGHT) {
        return colour;
    }
    return pow(max(colour, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
}

fn colour_of(energy: vec3<f32>) -> vec3<f32> {
    if (!LINEAR_LIGHT) {
        return energy;
    }
    return pow(energy, vec3<f32>(1.0 / DISPLAY_GAMMA));
}

fn limited_light(colour: vec3<f32>) -> vec3<f32> {
    if (!LINEAR_LIGHT) {
        return saturate3(colour);
    }
    let room = LIGHT_LIMIT - LIGHT_KNEE;
    let over = max(colour - LIGHT_KNEE, vec3<f32>(0.0));
    return min(colour, vec3<f32>(LIGHT_KNEE)) + room * (1.0 - exp(-over / room));
}

// What is left at a distance of a light that stops at its range. Many are still bright there, so that they fade out
// behind it instead of ending in an edge.
fn left_at_range(distance: f32, range: f32) -> f32 {
    let behind = saturate1((distance / max(range, 1e-6) - 1.0) / (LIGHT_REACH - 1.0));
    return 1.0 - behind * behind * (3.0 - 2.0 * behind);
}

fn curve_value(curve: u32, share: f32) -> f32 {
    let place = saturate1(share) * f32(CURVE_STEPS);
    let step = min(u32(place), CURVE_STEPS - 1u);
    let low = (curve - 1u) * (CURVE_STEPS + 1u) + step;
    return mix(light_curves[low], light_curves[low + 1u], place - f32(step));
}

fn attenuation_at(light: LightData, distance: f32) -> f32 {
    let divisor = light.attenuation.x + light.attenuation.y * distance + light.attenuation.z * distance * distance;
    return select(1.0, 1.0 / divisor, divisor > 0.0);
}

fn cone_share(light: LightData, to_light: vec3<f32>) -> f32 {
    let rho = dot(-light.direction.xyz, to_light);
    if (rho <= light.spot.y) {
        return 0.0;
    }
    if (rho <= light.spot.x) {
        return pow((rho - light.spot.y) / (light.spot.x - light.spot.y), light.attenuation.w);
    }
    return 1.0;
}

// Adds a light, whose colours are given as energy. One with a curve shines from its position, even if it is directional.
fn add_light(sum: ptr<function, Light>, light: LightData, energy: Light, curve: u32, position: vec3<f32>, normal: vec3<f32>, eye: vec3<f32>) {
    let kind = u32(light.position.w);
    let shines_around = any(energy.ambient > vec3<f32>(0.0));
    var to_light = -light.direction.xyz;
    var facing = dot(normal, to_light);
    var reaching = 1.0;
    if (kind != LIGHT_DIRECTIONAL || curve != 0u) {
        let offset = light.position.xyz - position;
        let distance = length(offset);
        let range = light.direction.w;
        if (distance > range * LIGHT_REACH) {
            return;
        }
        to_light = select(vec3<f32>(0.0), offset / distance, distance > 0.0);
        facing = dot(normal, to_light);
        if (facing <= 0.0 && !shines_around) {
            return;
        }
        reaching = left_at_range(distance, range);
        if (kind != LIGHT_DIRECTIONAL) {
            reaching *= attenuation_at(light, distance);
        }
        if (kind == LIGHT_SPOT) {
            reaching *= cone_share(light, to_light);
        }
        if (curve != 0u) {
            reaching *= curve_value(curve, distance / range);
        }
        if (LINEAR_LIGHT) {
            reaching = pow(reaching, DISPLAY_GAMMA);
        }
    }
    (*sum).ambient += energy.ambient * reaching;
    if (facing > 0.0) {
        let share = select(facing, pow(facing, TURNING_CONTRAST), LINEAR_LIGHT);
        (*sum).diffuse += energy.diffuse * reaching * share;
        if ((lighting.lighting_flags & LIGHTING_SPECULAR) != 0u) {
            let highlight = max(dot(normal, normalize(to_light + eye)), 0.0);
            (*sum).specular += energy.specular * reaching * pow(highlight, lighting.material_power);
        }
    }
}

// The cell of a point seen from the camera, as in light_grid.rs.
fn grid_cell(position: vec3<f32>) -> u32 {
    let clip = transforms.projection * vec4<f32>(position, 1.0);
    let place = (clip.xy / clip.w * 0.5 + 0.5) * vec2<f32>(f32(GRID_COLUMNS), f32(GRID_ROWS));
    let last = vec2<f32>(f32(GRID_COLUMNS - 1u), f32(GRID_ROWS - 1u));
    let cell = vec2<u32>(clamp(place, vec2<f32>(0.0), last));
    let depth = (log2(clip.w) - GRID_FIRST_DEPTH) * GRID_SLICES_PER_OCTAVE;
    let slice = u32(clamp(depth, 0.0, f32(GRID_SLICES - 1u)));
    return (slice * GRID_ROWS + cell.y) * GRID_COLUMNS + cell.x;
}

fn add_cell(sum: ptr<function, Light>, cell: u32, position: vec3<f32>, normal: vec3<f32>, eye: vec3<f32>) {
    let effects = (lighting.lighting_flags & LIGHTING_EFFECTS) != 0u;
    let group = lighting.lighting_flags >> LIGHTING_GROUP_SHIFT;
    let first = grid_cells[cell].x;
    let end = first + grid_cells[cell].y;
    for (var entry = first; entry < end; entry++) {
        let index = grid_entries[entry];
        let lit = listed_lights[index].group;
        if ((lit == group || lit == EVERY_GROUP) && (effects || listed_lights[index].from_effect == 0u)) {
            let light = listed_lights[index].light;
            let energy = Light(light.ambient.rgb, light.diffuse.rgb, light.specular.rgb);
            add_light(sum, light, energy, listed_lights[index].curve, position, normal, eye);
        }
    }
}

fn light_at(position: vec3<f32>, normal: vec3<f32>) -> Light {
    let eye = select(vec3<f32>(0.0, 0.0, -1.0), -normalize(position), (lighting.lighting_flags & LIGHTING_LOCAL_VIEWER) != 0u);
    var sum = Light(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    for (var index = 0u; index < lighting.light_count; index++) {
        let light = lighting.lights[index];
        let energy = Light(energy_of(light.ambient.rgb), energy_of(light.diffuse.rgb), energy_of(light.specular.rgb));
        add_light(&sum, light, energy, 0u, position, normal, eye);
    }
    if ((lighting.lighting_flags & LIGHTING_LISTED) != 0u) {
        add_cell(&sum, GRID_COLUMNS * GRID_ROWS * GRID_SLICES, position, normal, eye);
        add_cell(&sum, grid_cell(position), position, normal, eye);
    }
    return sum;
}

@fragment
fn scene_pixel_main(input: PixelInput, surface: Surface) -> @location(0) vec4<f32> {
    let size = length(surface.normal.xyz);
    let normal = select(vec3<f32>(0.0), surface.normal.xyz / size, size > 0.0) * surface.normal.w;
    let light = light_at(surface.view_position, normal);

    let sources = lighting.material_sources;
    let fvf = draw.vertex_format;
    let diffuse = material_color(sources & 3u, lighting.material_diffuse, input.diffuse, input.specular, fvf);
    let ambient = material_color((sources >> 2u) & 3u, lighting.material_ambient, input.diffuse, input.specular, fvf);
    let specular = material_color((sources >> 4u) & 3u, lighting.material_specular, input.diffuse, input.specular, fvf);
    let emissive = material_color((sources >> 6u) & 3u, lighting.material_emissive, input.diffuse, input.specular, fvf);

    var lit = input;
    var ambient_light = energy_of(lighting.global_ambient.rgb) + light.ambient;
    var lamp_light = light.diffuse;
    if (LINEAR_LIGHT) {
        ambient_light *= AMBIENT_SHARE;
        lamp_light *= LAMP_SHARE;
        brightest = BRIGHTEST;
    }
    let energy = energy_of(emissive.rgb) + energy_of(ambient.rgb) * ambient_light + energy_of(diffuse.rgb) * lamp_light;
    lit.diffuse = vec4<f32>(limited_light(colour_of(energy)), saturate1(diffuse.a));
    lit.specular = vec4<f32>(limited_light(colour_of(energy_of(specular.rgb) * light.specular)), saturate1(specular.a));
    return textured_pixel(lit);
}
