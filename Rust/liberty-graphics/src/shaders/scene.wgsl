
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
    @location(6) fog: vec2<f32>,
    @location(7) view_position: vec3<f32>,
    @location(8) normal: vec4<f32>,
    @location(9) model_position: vec4<f32>,
};

struct Surface {
    // Seen from the camera.
    @location(7) view_position: vec3<f32>,
    // The direction, and the length the normal had at the vertices: a scaled object is lit by both.
    @location(8) normal: vec4<f32>,
    // In the space of the model, in metres.
    // In the space of the model, and how much of the copy shows.
    @location(9) model_position: vec4<f32>,
};

// What the lights add up to at a point.
struct Light {
    ambient: vec3<f32>,
    diffuse: vec3<f32>,
    specular: vec3<f32>,
    // The highlights of materials that reflect the lights, which the game did not have. Always energy.
    highlight: vec3<f32>,
};

// How the surface at this pixel reflects lights.
struct Gloss {
    // The share of the light it reflects when looked at straight.
    colour: vec3<f32>,
    roughness: f32,
    // The strength of its highlights, and how much it mirrors the sky.
    highlights: f32,
    reflections: f32,
};

// A light of the whole scene, whose colours are energy already. The grid divides the view into cells, each with the lights that reach it.
struct ListedLight {
    light: LightData,
    group: u32,
    from_effect: u32,
    curve: u32,
    // How far it stretches from its position along its direction.
    length: f32,
};

// Whose light the maps of scene_maps.wgsl are of, as ShadowConstants in sun_shadows.rs.
struct ShadowData {
    // From the space of the camera to that of the sun, whose last axis is the way its light goes.
    sun_from_view: mat4x4<f32>,
    // For each map its middle, half its width and its radius, then the nearest and farthest distance from the sun and how far
    // ahead of the camera the middle of its sphere is.
    maps: array<vec4<f32>, 10>,
    distances: array<vec4<f32>, 10>,
    // The nearest planets, seen from the camera, with their radii.
    planets: array<vec4<f32>, 2>,
    // The listed light that is the sun.
    sun: u32,
    count: u32,
    // How far from the camera shadows are seen.
    reach: f32,
    // The length of short shadows, and the share of the light they take at most.
    short: vec4<f32>,
};

// What holds for the whole scene.
struct SceneData {
    // The columns of the turn from the space of the camera to that of the sky.
    sky_from_view: array<vec4<f32>, 3>,
    shadows: ShadowData,
};

// Set in lighting_flags beside the LIGHTING flags: whether the listed lights shine on this draw, whether those of
// effects do too, and from LIGHTING_GROUP_SHIFT on the group of the lights that do.
const LIGHTING_LISTED: u32 = 32u;
const LIGHTING_EFFECTS: u32 = 64u;
// Whether the draw is lit as the game lit it, as planets, glass and the painted walls of rooms.
const LIGHTING_BY_THE_GAME: u32 = 128u;
const LIGHTING_GROUP_SHIFT: u32 = 8u;
// How much its light from all sides has the colours of the sky, from 0 to 255.
const LIGHTING_SKY_SHIFT: u32 = 16u;

override GRID_COLUMNS: u32;
override GRID_ROWS: u32;
override GRID_SLICES: u32;
override GRID_FIRST_DEPTH: f32;
override GRID_SLICES_PER_OCTAVE: f32;
override CURVE_STEPS: u32;
override LIGHT_REACH: f32;
// Whether nothing is seen through this draw. Its alpha then says how much of what is seen is light from all sides, which does not
// get into corners. The other draws leave less of that, the less is seen through them, as keeping_share in
// fixed_function_device.rs says.
override IS_SOLID: bool = false;
override EVERY_GROUP: u32;

// Whether light adds up by its energy in this draw, as it does in nature, and shines brighter than white.
var<private> linear_light: bool;

// Colours are kept as the display shows them, which is their energy to the power of 1 / DISPLAY_GAMMA. Multiplying
// two such colours multiplies their energies too, so that only sums have to be made of the energy itself.
const DISPLAY_GAMMA: f32 = 2.2;
// The game's even light from all sides is made a little weaker and the darks a little deeper, so that lamps, suns and
// shadows give things their shape.
const AMBIENT_SHARE: f32 = 0.8;
// Energies add up to less than the colours the game added, which this makes up for where a lamp or a sun shines.
const LAMP_SHARE: f32 = 2.0;
const CONTRAST: f32 = 1.12;
// Light on a surface is kept as it is up to LIGHT_KNEE, and gets no brighter than LIGHT_LIMIT. Some lamps are many
// times brighter than white, made at a time when that was as good as white.
const LIGHT_KNEE: f32 = 0.8;
const LIGHT_LIMIT: f32 = 1.6;
// How much smoother than its surroundings a brighter place of a texture is taken to be: plating shines, and grime,
// joints and markings do not.
const SHINE_CONTRAST: f32 = 2.0;
const GRIME_ROUGHNESS: f32 = 0.3;
const SMOOTHEST: f32 = 0.08;
// Metal is never quite even. This also hides that the textures repeat.
const UNEVENNESS: f32 = 0.4;
const UNEVEN_PER_METRE: f32 = 0.35;
// How much of the light from all sides comes from where the sky is bright and in its colours, and how far it goes.
const SKY_SHARE: f32 = 0.6;
const SKY_LEAST: f32 = 0.3;
const SKY_MOST: f32 = 2.2;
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
    let position = (transforms.world.world_view * vec4<f32>(placed(input), 1.0)).xyz;
    let normal_matrix = mat3x3<f32>(transforms.world.normal[0].xyz, transforms.world.normal[1].xyz, transforms.world.normal[2].xyz);
    let normal = normal_matrix * turned(input.turn, input.normal);
    let size = length(normal);
    let direction = select(vec3<f32>(0.0), normal / size, size > 0.0);
    let normalized = (lighting.lighting_flags & LIGHTING_NORMALIZE_NORMALS) != 0u;
    return SceneVertex(
        vertex.position, vertex.diffuse, vertex.specular,
        vertex.texture0, vertex.texture1, vertex.texture2, vertex.texture3,
        vertex.fog, position, vec4<f32>(direction, select(size, 1.0, normalized)), vec4<f32>(input.position.xyz, input.place.w));
}

fn to_energy(colour: vec3<f32>) -> vec3<f32> {
    return pow(max(colour, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
}

fn to_colour(energy: vec3<f32>) -> vec3<f32> {
    return pow(energy, vec3<f32>(1.0 / DISPLAY_GAMMA));
}

// What light and colours add up as in this draw.
fn energy_of(colour: vec3<f32>) -> vec3<f32> {
    if (!linear_light) {
        return colour;
    }
    return to_energy(colour);
}

fn colour_of(energy: vec3<f32>) -> vec3<f32> {
    if (!linear_light) {
        return energy;
    }
    return to_colour(energy);
}

// The same of a listed light, whose colours are energy already.
fn listed_energy_of(colour: vec4<f32>) -> vec3<f32> {
    if (!linear_light) {
        return to_colour(colour.rgb);
    }
    return colour.rgb;
}

fn limited_light(colour: vec3<f32>) -> vec3<f32> {
    if (!linear_light) {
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

fn luminance(colour: vec3<f32>) -> f32 {
    return dot(colour, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn random_at(place: vec3<f32>) -> f32 {
    return fract(sin(dot(place, vec3<f32>(127.1, 311.7, 74.7))) * 43758.547);
}

// Smooth noise between 0 and 1.
fn noise_at(place: vec3<f32>) -> f32 {
    let corner = floor(place);
    let within = place - corner;
    let share = within * within * (3.0 - 2.0 * within);
    var sides: vec2<f32>;
    for (var side = 0; side < 2; side++) {
        let near = corner + vec3<f32>(0.0, 0.0, f32(side));
        let low = mix(random_at(near), random_at(near + vec3<f32>(1.0, 0.0, 0.0)), share.x);
        let high = mix(random_at(near + vec3<f32>(0.0, 1.0, 0.0)), random_at(near + vec3<f32>(1.0, 1.0, 0.0)), share.x);
        let value = mix(low, high, share.y);
        if (side == 0) {
            sides.x = value;
        } else {
            sides.y = value;
        }
    }
    return mix(sides.x, sides.y, share.z);
}

// Where a surface bends within a pixel, its highlight is spread as much as the pixel sees of it, or it would flicker.
fn gloss_at(input: PixelInput, surface: Surface, normal: vec3<f32>) -> Gloss {
    let finish = lighting.finish;
    let average = textureSampleBias(texture2d0, sampler0, stage_coordinates(pixel.stages[0], input.texture0).xy, 4.0).rgb;
    let along_x = dpdx(normal);
    let along_y = dpdy(normal);
    let apart = length(fwidth(surface.model_position.xyz));
    if (finish.highlights + finish.reflections == 0.0) {
        return Gloss(vec3<f32>(0.0), 1.0, 0.0, 0.0);
    }
    let textured = pixel.stages[0].texture_kind == TEXTURE_2D;
    let painted = select(vec3<f32>(0.5), texels[0].rgb, textured);
    let brightness = luminance(painted);
    let stands_out = select(0.0, brightness - luminance(average), textured);
    // From afar the unevenness is finer than a pixel, and evens out.
    let uneven = mix(1.0, 0.4 + 1.2 * noise_at(surface.model_position.xyz * UNEVEN_PER_METRE), UNEVENNESS * saturate1(1.5 - apart));
    let shine = saturate1(0.5 + stands_out * SHINE_CONTRAST) * saturate1(brightness * 3.0) * uneven;
    let bend = min(dot(along_x, along_x) + dot(along_y, along_y), 0.2);
    let roughness = clamp(finish.roughness + (1.0 - shine) * GRIME_ROUGHNESS, SMOOTHEST, 1.0);
    return Gloss(
        mix(vec3<f32>(0.04), to_energy(painted), finish.metalness),
        sqrt(sqrt(min(pow(roughness, 4.0) + bend, 1.0))),
        finish.highlights * shine,
        finish.reflections * shine);
}

// The usual rise of what a surface reflects toward its edge, up to `most`.
fn edge_share(colour: vec3<f32>, most: vec3<f32>, facing: f32) -> vec3<f32> {
    return colour + (most - colour) * pow(1.0 - saturate1(facing), 5.0);
}

// The share of a light that a surface reflects toward the eye: the GGX distribution of its facets, and how much they
// cover each other after Smith. As the lights of the game are not divided by pi, this is not either.
fn reflected_share(gloss: Gloss, normal: vec3<f32>, to_light: vec3<f32>, to_eye: vec3<f32>) -> vec3<f32> {
    let between = normalize(to_light + to_eye);
    let facing = max(dot(normal, between), 0.0);
    let spread = pow(gloss.roughness, 4.0);
    let divisor = facing * facing * (spread - 1.0) + 1.0;
    let covering = (gloss.roughness + 1.0) * (gloss.roughness + 1.0) / 8.0;
    let seen = mix(vec2<f32>(max(dot(normal, to_eye), 0.0), max(dot(normal, to_light), 0.0)), vec2<f32>(1.0), covering);
    return edge_share(gloss.colour, vec3<f32>(1.0), dot(between, to_eye)) * spread / (4.0 * divisor * divisor * seen.x * seen.y);
}

// How much of the sky reaches the draw. Inside a nebula there is none.
fn sky_share() -> f32 {
    return f32((lighting.lighting_flags >> LIGHTING_SKY_SHIFT) & 255u) / 255.0;
}

fn sky_direction(direction: vec3<f32>) -> vec3<f32> {
    return scene.sky_from_view[0].xyz * direction.x + scene.sky_from_view[1].xyz * direction.y + scene.sky_from_view[2].xyz * direction.z;
}

// The light of the sky on a surface that faces this way, relative to an even light.
fn light_of_sky(direction: vec3<f32>) -> vec3<f32> {
    let way = sky_direction(direction);
    let light = sky_light[0].rgb
        + sky_light[1].rgb * way.y + sky_light[2].rgb * way.z + sky_light[3].rgb * way.x
        + sky_light[4].rgb * (way.x * way.y) + sky_light[5].rgb * (way.y * way.z)
        + sky_light[6].rgb * (3.0 * way.z * way.z - 1.0)
        + sky_light[7].rgb * (way.x * way.z) + sky_light[8].rgb * (way.x * way.x - way.y * way.y);
    return mix(vec3<f32>(1.0), clamp(light, vec3<f32>(SKY_LEAST), vec3<f32>(SKY_MOST)), SKY_SHARE * sky_share());
}

// What the surface mirrors of the sky, the rougher the less clearly. This is what makes metal look like metal.
fn mirrored_sky(gloss: Gloss, normal: vec3<f32>, to_eye: vec3<f32>) -> vec3<f32> {
    let share = edge_share(gloss.colour, max(vec3<f32>(1.0 - gloss.roughness), gloss.colour), dot(normal, to_eye));
    return to_energy(sky_seen(sky_direction(reflect(-to_eye, normal)), gloss.roughness)) * share * (gloss.reflections * sky_share());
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

// The share of the light of the sun that gets past the planets on its way of this length. It is dusk near the edge of their
// shadow.
fn passing_planets(position: vec3<f32>, to_light: vec3<f32>, distance: f32) -> f32 {
    var share = 1.0;
    for (var index = 0u; index < 2u; index++) {
        let planet = scene.shadows.planets[index];
        let offset = planet.xyz - position;
        let along = dot(offset, to_light);
        if (along > 0.0 && along < distance) {
            let beside = length(offset - to_light * along);
            share *= smoothstep(planet.w * 0.97, planet.w * 1.01, beside);
        }
    }
    return share;
}

// Adds a light, whose colours are given as energy. One with a curve shines from its position, even if it is directional.
fn add_light(sum: ptr<function, Light>, light: LightData, energy: Light, curve: u32, position: vec3<f32>, normal: vec3<f32>, eye: vec3<f32>, gloss: Gloss, is_sun: bool) {
    let kind = u32(light.position.w);
    let shines_around = any(energy.ambient > vec3<f32>(0.0));
    var to_light = -light.direction.xyz;
    var facing = dot(normal, to_light);
    var reaching = 1.0;
    let offset = light.position.xyz - position;
    let distance = length(offset);
    if (kind != LIGHT_DIRECTIONAL || curve != 0u) {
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
        if (linear_light) {
            reaching = pow(reaching, DISPLAY_GAMMA);
        }
    }
    (*sum).ambient += energy.ambient * reaching;
    if (facing > 0.0) {
        if (is_sun) {
            reaching *= passing_planets(position, to_light, distance) * sun_reaching(position, normal, facing);
        }
        (*sum).diffuse += energy.diffuse * reaching * facing;
        if (gloss.highlights > 0.0) {
            let shining = energy.highlight * select(pow(reaching, DISPLAY_GAMMA), reaching, linear_light);
            (*sum).highlight += shining * facing * gloss.highlights * reflected_share(gloss, normal, to_light, -normalize(position));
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
            var light = listed_lights[index].light;
            // It shines from all of that line, and most from the nearest place on it.
            let along = clamp(dot(position - light.position.xyz, light.direction.xyz), 0.0, listed_lights[index].length);
            light.position += vec4<f32>(light.direction.xyz * along, 0.0);
            let energy = Light(listed_energy_of(light.ambient), listed_energy_of(light.diffuse), listed_energy_of(light.specular), light.diffuse.rgb);
            add_light(sum, light, energy, listed_lights[index].curve, position, normal, eye, gloss, linear_light && index == scene.shadows.sun);
        }
    }
}

fn light_at(position: vec3<f32>, normal: vec3<f32>, gloss: Gloss) -> Light {
    let eye = select(vec3<f32>(0.0, 0.0, -1.0), -normalize(position), (lighting.lighting_flags & LIGHTING_LOCAL_VIEWER) != 0u);
    var sum = Light(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    for (var index = 0u; index < lighting.light_count; index++) {
        let light = lighting.lights[index];
        let energy = Light(energy_of(light.ambient.rgb), energy_of(light.diffuse.rgb), energy_of(light.specular.rgb), to_energy(light.diffuse.rgb));
        add_light(&sum, light, energy, 0u, position, normal, eye, gloss, false);
    }
    if ((lighting.lighting_flags & LIGHTING_LISTED) != 0u) {
        add_cell(&sum, GRID_COLUMNS * GRID_ROWS * GRID_SLICES, position, normal, eye, gloss);
        add_cell(&sum, grid_cell(position), position, normal, eye, gloss);
    }
    return sum;
}

@fragment
fn scene_pixel_main(input: PixelInput, surface: Surface) -> @location(0) vec4<f32> {
    linear_light = (lighting.lighting_flags & LIGHTING_BY_THE_GAME) == 0u;
    let size = length(surface.normal.xyz);
    let normal = select(vec3<f32>(0.0), surface.normal.xyz / size, size > 0.0) * surface.normal.w;
    sample_textures(input);
    let gloss = gloss_at(input, surface, normal);
    let light = light_at(surface.view_position, normal, gloss);

    let sources = lighting.material_sources;
    let fvf = draw.vertex_format;
    let diffuse = material_color(sources & 3u, lighting.material_diffuse, input.diffuse, input.specular, fvf);
    let ambient = material_color((sources >> 2u) & 3u, lighting.material_ambient, input.diffuse, input.specular, fvf);
    let specular = material_color((sources >> 4u) & 3u, lighting.material_specular, input.diffuse, input.specular, fvf);
    let emissive = material_color((sources >> 6u) & 3u, lighting.material_emissive, input.diffuse, input.specular, fvf);

    var lit = input;
    var ambient_light = energy_of(lighting.global_ambient.rgb) + light.ambient;
    var lamp_light = light.diffuse;
    if (linear_light) {
        ambient_light *= light_of_sky(normal) * AMBIENT_SHARE;
        // Bare metal reflects light instead of scattering it.
        lamp_light *= LAMP_SHARE * (1.0 - lighting.finish.metalness * lighting.finish.metalness);
        brightest = BRIGHTEST;
    }
    let even = energy_of(ambient.rgb) * ambient_light;
    let energy = energy_of(emissive.rgb) + even + energy_of(diffuse.rgb) * lamp_light;
    lit.diffuse = vec4<f32>(limited_light(colour_of(energy)), saturate1(diffuse.a) * surface.model_position.w);
    lit.specular = vec4<f32>(limited_light(colour_of(energy_of(specular.rgb) * light.specular)), saturate1(specular.a));
    var colour = textured_pixel(lit);
    var mirrored = vec3<f32>(0.0);
    if (gloss.reflections > 0.0) {
        mirrored = mirrored_sky(gloss, normal, -normalize(surface.view_position));
    }
    let reflected = light.highlight + mirrored;
    let scattered = colour.rgb;
    if (any(reflected > vec3<f32>(0.0))) {
        colour = vec4<f32>(to_colour(to_energy(colour.rgb) + reflected), colour.a);
    }
    if (linear_light) {
        colour = vec4<f32>(pow(colour.rgb, vec3<f32>(CONTRAST)), colour.a);
    }
    let finished = finished_pixel(colour, lit);
    if (!IS_SOLID) {
        return finished;
    }
    // A texture may glow by itself, as windows do. What is brighter than all the light on it does.
    let seen = luminance(to_energy(scattered));
    let lit_by = min(seen, luminance(to_energy(lit.diffuse.rgb)));
    let from_all_sides = lit_by * luminance(even) / max(luminance(energy), 1e-4) + luminance(mirrored);
    let share = from_all_sides / max(seen + luminance(reflected), 1e-4);
    let fogged = left_in_fog(lit) * luminance(colour.rgb) / max(luminance(finished.rgb), 1e-4);
    return vec4<f32>(finished.rgb, saturate1(share * fogged));
}
