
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
    // The highlights of materials that reflect the lights, which the game did not have.
    highlight: vec3<f32>,
};

// How the surface at this pixel reflects lights.
struct Gloss {
    // The share of the light it reflects when looked at straight, 0 if it reflects none.
    colour: vec3<f32>,
    roughness: f32,
};

// A light of the whole scene, whose colours are energy already. The grid divides the view into cells, each with the lights that reach it.
struct ListedLight {
    light: LightData,
    group: u32,
    from_effect: u32,
    curve: u32,
    padding: u32,
};

// What holds for the whole scene.
struct SceneData {
    // The columns of the turn from the space of the camera to that of the sky.
    sky_from_view: array<vec4<f32>, 3>,
};

// Set in lighting_flags beside the LIGHTING flags: whether the listed lights shine on this draw, whether those of
// effects do too, and from LIGHTING_GROUP_SHIFT on the group of the lights that do.
const LIGHTING_LISTED: u32 = 32u;
const LIGHTING_EFFECTS: u32 = 64u;
const LIGHTING_GROUP_SHIFT: u32 = 8u;
// How much of its lights the draw reflects, from 0 to 255.
const LIGHTING_GLOSS_SHIFT: u32 = 16u;
// How much its light from all sides has the colours of the sky, from 0 to 255.
const LIGHTING_SKY_SHIFT: u32 = 24u;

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
// How rough grimy and clean metal is. The textures of the game do not say where a surface is polished, but what is
// painted darkest on a hull is its joints, its soot and its rust, and what is bright is its plating.
const GRIMY: f32 = 0.65;
const POLISHED: f32 = 0.42;
const GRIME_COLOUR: f32 = 0.1;
const PLATING_COLOUR: f32 = 0.55;
// The share of the light that polished metal of a white texture reflects.
const REFLECTED: f32 = 0.16;
const HIGHLIGHT_LIMIT: f32 = 2.0;
// How much of the light from all sides comes from where the sky is bright, and in its colours. The rest is even.
const SKY_SHARE: f32 = 0.75;
const SKY_LIMIT: f32 = 3.0;
// Polished metal shows the sky like a dim mirror, most of all where it is seen from the side.
const SKY_REFLECTED: f32 = 2.0;
// Far beyond what the texture stages can make of light at its limit.
const BRIGHTEST: f32 = 64.0;

@group(2) @binding(0) var<storage, read> listed_lights: array<ListedLight>;
// The first entry and the number of entries of every cell, and last of the lights that reach all cells.
@group(2) @binding(1) var<storage, read> grid_cells: array<vec2<u32>>;
@group(2) @binding(2) var<storage, read> grid_entries: array<u32>;
@group(2) @binding(3) var<storage, read> light_curves: array<f32>;
@group(2) @binding(4) var<storage, read> scene: SceneData;
// The light of the sky for every way a surface can face, as spherical harmonics. Its average is 1.
@group(2) @binding(5) var<storage, read> sky_light: array<vec4<f32>, 9>;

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

// Bright plates are smoother than dark joints, and metal is smoother than stone. Where the surface bends within a pixel, its highlight is spread as
// much as the pixel sees of it, or it would flicker.
fn gloss_at(normal: vec3<f32>) -> Gloss {
    let strength = f32((lighting.lighting_flags >> LIGHTING_GLOSS_SHIFT) & 255u) / 255.0;
    let painted = select(vec3<f32>(0.5), texels[0].rgb, pixel.stages[0].texture_kind == TEXTURE_2D);
    let plating = smoothstep(GRIME_COLOUR, PLATING_COLOUR, dot(painted, vec3<f32>(0.2126, 0.7152, 0.0722)));
    let along_x = dpdx(normal);
    let along_y = dpdy(normal);
    let bend = min(dot(along_x, along_x) + dot(along_y, along_y), 0.2);
    let roughness = mix(GRIMY, POLISHED, plating * strength);
    return Gloss(painted * REFLECTED * plating * strength, sqrt(sqrt(min(pow(roughness, 4.0) + bend, 1.0))));
}

// The share of a light that a surface reflects towards the eye: the GGX distribution of its facets, with the usual
// approximation of how much they cover each other.
fn reflected_share(gloss: Gloss, normal: vec3<f32>, to_light: vec3<f32>, to_eye: vec3<f32>) -> vec3<f32> {
    let between = normalize(to_light + to_eye);
    let facing = max(dot(normal, between), 0.0);
    let along = max(dot(to_light, between), 0.0);
    let spread = pow(gloss.roughness, 4.0);
    let divisor = facing * facing * (spread - 1.0) + 1.0;
    return gloss.colour * spread / (divisor * divisor * max(along * along, 0.1) * (4.0 * gloss.roughness + 2.0));
}

// The light of the sky on a surface that faces this way, relative to an even light.
fn light_of_sky(direction: vec3<f32>) -> vec3<f32> {
    let share = SKY_SHARE * f32(lighting.lighting_flags >> LIGHTING_SKY_SHIFT) / 255.0;
    let way = scene.sky_from_view[0].xyz * direction.x + scene.sky_from_view[1].xyz * direction.y + scene.sky_from_view[2].xyz * direction.z;
    let light = sky_light[0].rgb
        + sky_light[1].rgb * way.y + sky_light[2].rgb * way.z + sky_light[3].rgb * way.x
        + sky_light[4].rgb * (way.x * way.y) + sky_light[5].rgb * (way.y * way.z)
        + sky_light[6].rgb * (3.0 * way.z * way.z - 1.0)
        + sky_light[7].rgb * (way.x * way.z) + sky_light[8].rgb * (way.x * way.x - way.y * way.y);
    return mix(vec3<f32>(1.0), clamp(light, vec3<f32>(0.0), vec3<f32>(SKY_LIMIT)), share);
}

// The share of the sky that a surface mirrors, by the usual approximation: all of it when seen from the side, but for
// what gets lost in a rough surface.
fn mirrored_share(gloss: Gloss, normal: vec3<f32>, to_eye: vec3<f32>) -> vec3<f32> {
    let strength = f32((lighting.lighting_flags >> LIGHTING_GLOSS_SHIFT) & 255u) / 255.0;
    let beside = pow(1.0 - saturate1(dot(normal, to_eye)), 5.0);
    let most = max(vec3<f32>(1.0 - gloss.roughness) * strength, gloss.colour);
    return gloss.colour + (most - gloss.colour) * beside;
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
fn add_light(sum: ptr<function, Light>, light: LightData, energy: Light, curve: u32, position: vec3<f32>, normal: vec3<f32>, eye: vec3<f32>, gloss: Gloss) {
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
        if (any(gloss.colour > vec3<f32>(0.0))) {
            (*sum).highlight += energy.diffuse * LAMP_SHARE * reaching * facing * reflected_share(gloss, normal, to_light, -normalize(position));
        }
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

fn add_cell(sum: ptr<function, Light>, cell: u32, position: vec3<f32>, normal: vec3<f32>, eye: vec3<f32>, gloss: Gloss) {
    let effects = (lighting.lighting_flags & LIGHTING_EFFECTS) != 0u;
    let group = (lighting.lighting_flags >> LIGHTING_GROUP_SHIFT) & 255u;
    let first = grid_cells[cell].x;
    let end = first + grid_cells[cell].y;
    for (var entry = first; entry < end; entry++) {
        let index = grid_entries[entry];
        let lit = listed_lights[index].group;
        if ((lit == group || lit == EVERY_GROUP) && (effects || listed_lights[index].from_effect == 0u)) {
            let light = listed_lights[index].light;
            let energy = Light(light.ambient.rgb, light.diffuse.rgb, light.specular.rgb, vec3<f32>(0.0));
            add_light(sum, light, energy, listed_lights[index].curve, position, normal, eye, gloss);
        }
    }
}

fn light_at(position: vec3<f32>, normal: vec3<f32>, gloss: Gloss) -> Light {
    let eye = select(vec3<f32>(0.0, 0.0, -1.0), -normalize(position), (lighting.lighting_flags & LIGHTING_LOCAL_VIEWER) != 0u);
    var sum = Light(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    for (var index = 0u; index < lighting.light_count; index++) {
        let light = lighting.lights[index];
        let energy = Light(energy_of(light.ambient.rgb), energy_of(light.diffuse.rgb), energy_of(light.specular.rgb), vec3<f32>(0.0));
        add_light(&sum, light, energy, 0u, position, normal, eye, gloss);
    }
    if ((lighting.lighting_flags & LIGHTING_LISTED) != 0u) {
        add_cell(&sum, GRID_COLUMNS * GRID_ROWS * GRID_SLICES, position, normal, eye, gloss);
        add_cell(&sum, grid_cell(position), position, normal, eye, gloss);
    }
    return sum;
}

@fragment
fn scene_pixel_main(input: PixelInput, surface: Surface) -> @location(0) vec4<f32> {
    let size = length(surface.normal.xyz);
    let normal = select(vec3<f32>(0.0), surface.normal.xyz / size, size > 0.0) * surface.normal.w;
    sample_textures(input);
    let gloss = gloss_at(normal);
    var light = light_at(surface.view_position, normal, gloss);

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
        if (any(gloss.colour > vec3<f32>(0.0))) {
            let to_eye = -normalize(surface.view_position);
            let mirrored = light_of_sky(reflect(-to_eye, normal)) * mirrored_share(gloss, normal, to_eye);
            light.highlight += ambient_light * mirrored * SKY_REFLECTED;
        }
        ambient_light *= light_of_sky(normal);
        lamp_light *= LAMP_SHARE;
        brightest = BRIGHTEST;
    }
    let energy = energy_of(emissive.rgb) + energy_of(ambient.rgb) * ambient_light + energy_of(diffuse.rgb) * lamp_light;
    lit.diffuse = vec4<f32>(limited_light(colour_of(energy)), saturate1(diffuse.a));
    lit.specular = vec4<f32>(limited_light(colour_of(energy_of(specular.rgb) * light.specular)), saturate1(specular.a));
    var colour = textured_pixel(lit);
    if (any(light.highlight > vec3<f32>(0.0))) {
        let highlight = min(light.highlight, vec3<f32>(HIGHLIGHT_LIMIT));
        colour = vec4<f32>(colour_of(energy_of(colour.rgb) + highlight), colour.a);
    }
    return finished_pixel(colour, lit);
}
