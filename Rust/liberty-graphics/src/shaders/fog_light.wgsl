// Lights the fog around the player by the sun and by the lights in it. The game gives all of it one colour, which is taken for the
// light from all sides. Toward the sun, there is more. Lamps, explosions and shots glow in the fog around them, which is worked out
// for half the pixels each way. The world, which has the fog itself already, is then changed by it. Compiled after screen.wgsl and
// the files of the scene shader.

struct FogData {
    // The colour of the fog, and how much of the light of the sun gets into it, from 0 to 1.
    colour: vec4<f32>,
    // What a place in the picture, from 0 to 1, is multiplied with, and what is added, for its direction from the camera.
    direction: vec4<f32>,
    // Where the fog begins, where nothing is seen through it any more, and what makes a depth a distance.
    range: vec4<f32>,
    // The way to the sun from the camera, and the energy of its light.
    way_to_sun: vec4<f32>,
    sunlight: vec4<f32>,
    // How much of the fog the player is in, from 0 to 1.
    amount: f32,
};

@group(3) @binding(0) var<uniform> fog: FogData;
@group(3) @binding(1) var world_depth: texture_depth_2d;
@group(3) @binding(1) var world_depth_samples: texture_depth_multisampled_2d;
// How far the player sees, up to the end of the fog.
@group(3) @binding(2) var seen_distance: texture_2d<f32>;
// The energy that comes from the fog around lights.
@group(3) @binding(3) var fog_glows: texture_2d<f32>;

// How much more light there is in fog when looking right toward the sun, as a share of the light from all sides.
const MOST_SUNLIGHT: f32 = 3.0;
// How much of the light fog scatters goes on nearly the way it came, from 0 to 1, and the same for the light that is
// scattered only once and has some of the colour of the sun still.
const ONWARD: f32 = 0.5;
const GLARE_ONWARD: f32 = 0.75;
// The energy of that light when looking into the sun, and how much it takes on the colour of the fog.
const GLARE: f32 = 0.12;
const GLARE_TINT: f32 = 0.6;
// The most energy the sun may bring the brightest colour of the fog to.
const BRIGHTEST_FOG: f32 = 1.3;
// How bright what stands in the fog is taken to be, as the display shows it. What glows before it is added to that.
const HULL: f32 = 0.25;
// By which share of their distance two pixels may differ and still be taken for the same surface.
const SAME_SURFACE: f32 = 0.1;
// How much of what is behind it the fog may hide more at one sample of a pixel than at another, for them to be lit alike.
const SAME_THICKNESS: f32 = 0.02;

fn distance_of(depth: f32) -> f32 {
    let distance = fog.range.w / (depth - fog.range.z);
    return select(fog.range.y, min(distance, fog.range.y), distance > 0.0);
}

// Where the block of pixels of the world begins that a pixel of the light stands for.
fn block_at(coordinates: vec2<f32>, world: vec2<u32>) -> vec2<u32> {
    return min(vec2<u32>(coordinates * vec2<f32>(world) - 0.5), world - 2u);
}

// One pixel takes the farthest place of its block and the next one the nearest, so that beside an edge both sides are there to
// choose from.
fn chosen_distance(position: vec4<f32>, depths: vec4<f32>) -> vec4<f32> {
    let pixel = vec2<u32>(position.xy);
    let nearest = min(min(depths.x, depths.y), min(depths.z, depths.w));
    let farthest = max(max(depths.x, depths.y), max(depths.z, depths.w));
    let chosen = select(nearest, farthest, ((pixel.x + pixel.y) & 1u) == 0u);
    return vec4<f32>(distance_of(chosen), 0.0, 0.0, 1.0);
}

@fragment
fn fog_distance_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let block = block_at(input.coordinates, textureDimensions(world_depth));
    return chosen_distance(input.position, vec4<f32>(
        textureLoad(world_depth, block, 0),
        textureLoad(world_depth, block + vec2<u32>(1u, 0u), 0),
        textureLoad(world_depth, block + vec2<u32>(0u, 1u), 0),
        textureLoad(world_depth, block + vec2<u32>(1u, 1u), 0)));
}

@fragment
fn fog_distance_samples_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let block = block_at(input.coordinates, textureDimensions(world_depth_samples));
    return chosen_distance(input.position, vec4<f32>(
        textureLoad(world_depth_samples, block, 0),
        textureLoad(world_depth_samples, block + vec2<u32>(1u, 0u), 0),
        textureLoad(world_depth_samples, block + vec2<u32>(0u, 1u), 0),
        textureLoad(world_depth_samples, block + vec2<u32>(1u, 1u), 0)));
}

// How bright fog is from this side of the light, given as a cosine, relative to fog that scatters it to all sides alike. After
// Henyey and Greenstein; the average of all sides is 1.
fn scattered(toward_light: f32, onward: f32) -> f32 {
    let spread = 1.0 + onward * onward - 2.0 * onward * toward_light;
    return (1.0 - onward * onward) / (spread * sqrt(spread));
}

// The share of the brightest light around the sun that is left on this side of the light. There is none of it from beside.
fn glaring(toward_light: f32, onward: f32) -> f32 {
    let aside = scattered(0.0, onward);
    return max(scattered(toward_light, onward) - aside, 0.0) / (scattered(1.0, onward) - aside);
}

fn look_at(coordinates: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(coordinates * fog.direction.xy + fog.direction.zw, 1.0);
}

struct Glow {
    @builtin(position) position: vec4<f32>,
    // Its place before the camera, and at which distance half of its light is left.
    @location(0) @interpolate(flat) place: vec4<f32>,
    // Its energy, and how far it shines.
    @location(1) @interpolate(flat) energy: vec4<f32>,
};

// How far to both sides a ball is seen in one direction across the picture, as tangents.
fn seen_across(beside: f32, ahead: f32, radius: f32) -> vec2<f32> {
    const EVERYWHERE: vec2<f32> = vec2<f32>(-1e3, 1e3);
    let away = length(vec2<f32>(beside, ahead));
    if (away <= radius) {
        return EVERYWHERE;
    }
    let middle = atan2(beside, ahead);
    let half_angle = asin(radius / away);
    const BESIDE: f32 = 1.57;
    return vec2<f32>(tan(clamp(middle - half_angle, -BESIDE, BESIDE)), tan(clamp(middle + half_angle, -BESIDE, BESIDE)));
}

// One of the four corners around what is seen of the glow of a light.
@vertex
fn fog_glow_vertex_main(@builtin(vertex_index) corner: u32, @location(0) place: vec4<f32>, @location(1) energy: vec4<f32>) -> Glow {
    let across = seen_across(place.x, place.z, energy.a);
    let up = seen_across(place.y, place.z, energy.a);
    let look = vec2<f32>(select(across.x, across.y, (corner & 1u) != 0u), select(up.x, up.y, (corner & 2u) != 0u));
    let coordinates = clamp((look - fog.direction.zw) / fog.direction.xy, vec2<f32>(0.0), vec2<f32>(1.0));
    return Glow(vec4<f32>(coordinates * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), place, energy);
}

// The light that the fog along a look scatters toward the camera. A light loses energy with the square of the distance, but shines
// evenly close by, so that the sum over the way is an arc tangent.
@fragment
fn fog_glow_pixel_main(glow: Glow) -> @location(0) vec4<f32> {
    let look = look_at(glow.position.xy / vec2<f32>(textureDimensions(seen_distance)));
    let long = length(look);
    let seen = textureLoad(seen_distance, vec2<u32>(glow.position.xy), 0).r * long;
    // The nearest place to the light on the way.
    let nearest = dot(glow.place.xyz, look / long);
    let beside = dot(glow.place.xyz, glow.place.xyz) - nearest * nearest;
    let reach = glow.energy.a * glow.energy.a;
    if (beside >= reach) {
        discard;
    }
    let core = glow.place.w * glow.place.w;
    let width = sqrt(core + max(beside, 0.0));
    let half_way = sqrt(reach - max(beside, 0.0));
    let from_place = max(-nearest, -half_way);
    let to_place = min(seen - nearest, half_way);
    if (to_place <= from_place) {
        discard;
    }
    let sum = core / width * (atan(to_place / width) - atan(from_place / width));
    let fading = 1.0 - beside / reach;
    let density = 1.0 / (fog.range.y - fog.range.x);
    let shown = 1.0 - thickness_at(max(glow.place.z, 0.0));
    return vec4<f32>(glow.energy.rgb * (sum * fading * fading * density * shown), 0.0);
}

// How much of what is so far away the fog hides.
fn thickness_at(distance: f32) -> f32 {
    return saturate1((distance - fog.range.x) / (fog.range.y - fog.range.x));
}

fn brightest_of(energy: vec3<f32>) -> f32 {
    return max(energy.r, max(energy.g, energy.b));
}

// Fog that is bright already gets only a little brighter, and keeps its colour.
fn limited_fog(energy: vec3<f32>, before: vec3<f32>) -> vec3<f32> {
    let brightness = brightest_of(energy);
    let least = brightest_of(before);
    let over = brightness - least;
    if (over <= 0.0) {
        return energy;
    }
    let room = max(BRIGHTEST_FOG - least, 1e-3);
    return energy * ((least + room * (1.0 - exp(-over / room))) / brightness);
}

// What is added to a pixel whose fog is drawn already, and as alpha what it is multiplied with. Of what stands in the fog only the
// fog before it changes. Where there is nothing but fog, all changes, as clouds of other colours may lie on it.
fn fog_change(input: ScreenVertex, here: f32) -> vec4<f32> {
    let thickness = thickness_at(here);
    let size = vec2<i32>(textureDimensions(fog_glows));
    let place = input.coordinates * vec2<f32>(size) - 0.5;
    let corner = floor(place);
    let share = place - corner;
    var glow = vec3<f32>(0.0);
    var weights = 0.0;
    for (var index = 0; index < 4; index++) {
        let side = vec2<i32>(index & 1, index >> 1u);
        let pixel = clamp(vec2<i32>(corner) + side, vec2<i32>(0), size - 1);
        let beside = mix(1.0 - share, share, vec2<f32>(side));
        let apart = abs(textureLoad(seen_distance, pixel, 0).r - here) / (here * SAME_SURFACE + 1.0);
        let weight = (beside.x * beside.y + 1e-3) / (1e-2 + apart * apart);
        glow += textureLoad(fog_glows, pixel, 0).rgb * weight;
        weights += weight;
    }
    let sunlight = fog.colour.a * passing_planets(vec3<f32>(0.0), fog.way_to_sun.xyz, fog.way_to_sun.w);
    let facing = dot(normalize(look_at(input.coordinates)), fog.way_to_sun.xyz);
    let before = to_energy(fog.colour.rgb);
    let own = before * (1.0 + sunlight * MOST_SUNLIGHT * glaring(facing, ONWARD));
    let sun = fog.sunlight.rgb;
    let tint = mix(vec3<f32>(1.0), before / max(brightest_of(before), 1e-4), GLARE_TINT);
    let glare = sun / max(brightest_of(sun), 1e-3) * tint * (GLARE * sunlight * glaring(facing, GLARE_ONWARD));
    let lit = to_colour(limited_fog(own + glare, before));
    let own_lit = to_colour(limited_fog(own, before));

    let change = brightest_of(own_lit) / max(brightest_of(fog.colour.rgb), 1e-3) - 1.0;
    let only_fog = thickness * thickness * thickness * thickness;
    let added = fog.colour.rgb * ((1.0 - only_fog) * change) + max(lit - own_lit, vec3<f32>(0.0));
    let behind = mix(vec3<f32>(HULL), lit, thickness);
    let glowing = to_colour(to_energy(behind) + glow / weights) - behind;
    return vec4<f32>((added * thickness + glowing) * fog.amount, 1.0 + only_fog * fog.amount * change);
}

@fragment
fn fog_change_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let here = distance_of(textureLoad(world_depth, vec2<u32>(input.position.xy), 0));
    if (here <= fog.range.x) {
        discard;
    }
    return fog_change(input, here);
}

struct ChangedSamples {
    @location(0) change: vec4<f32>,
    @builtin(sample_mask) samples: u32,
};

// Whether this draw is for the samples that show another surface than the first one of their pixel, as on an edge. There are two
// draws, which is less work than one for every sample.
override OTHER_SURFACE: bool = false;

@fragment
fn fog_change_samples_pixel_main(input: ScreenVertex) -> ChangedSamples {
    let pixel = vec2<u32>(input.position.xy);
    let count = textureNumSamples(world_depth_samples);
    let first = distance_of(textureLoad(world_depth_samples, pixel, 0));
    var here = first;
    var samples = 0u;
    for (var index = 0u; index < count; index++) {
        let distance = distance_of(textureLoad(world_depth_samples, pixel, index));
        let differs = abs(thickness_at(distance) - thickness_at(first)) > SAME_THICKNESS;
        if (differs == OTHER_SURFACE) {
            samples |= 1u << index;
            here = distance;
        }
    }
    if (samples == 0u || here <= fog.range.x) {
        discard;
    }
    return ChangedSamples(fog_change(input, here), samples);
}
