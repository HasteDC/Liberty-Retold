
// Lights the fog around the player by the sun and by the lights in it. The game gives all of it one colour. Here a share of its
// light comes from the sun: there is more of it when looking toward the sun, and none behind what stands in its light. Lamps,
// explosions and shots glow in the fog around them. Compiled after
// screen.wgsl and the files of the scene shader, whose maps of the sun's shadows it reads. Where the sun reaches is worked out
// for half the pixels each way and smoothed. The world, which has the fog itself already, is then changed by it.

struct FogData {
    // The colour of the fog, and how much of the light of the sun gets into it, from 0 to 1.
    colour: vec4<f32>,
    // What a place in the picture, from 0 to 1, is multiplied with, and what is added, for its direction from the camera.
    direction: vec4<f32>,
    // Where the fog begins, where nothing is seen through it any more, and what makes a depth a distance.
    range: vec4<f32>,
    // How much of the fog the player is in, from 0 to 1.
    amount: f32,
};

@group(3) @binding(0) var<uniform> fog: FogData;
@group(3) @binding(1) var world_depth: texture_depth_2d;
@group(3) @binding(1) var world_depth_samples: texture_depth_multisampled_2d;
// How far the player sees, up to the end of the fog, and the share of the fog up to there that the sun reaches.
@group(3) @binding(2) var seen_distance: texture_2d<f32>;
@group(3) @binding(3) var fog_sunlit: texture_2d<f32>;
// The energy that comes from the fog around lights.
@group(3) @binding(4) var fog_glows: texture_2d<f32>;

// How many places on the way of a look are asked for their light. Of 4 x 4 pixels each asks at others.
const FOG_STEPS: u32 = 16u;
const PATTERN: u32 = 4u;
// How far beside a shadow the light comes from that fog scatters into it, as a share of the distance from what throws the
// shadow. So it gets softer and thinner behind that, the sooner the smaller that is, and is gone in the end.
const SPREAD: f32 = 0.1;
// The most of its light that fog gets straight from the sun. The rest has been scattered often and comes from all sides, so that
// no shadow is black.
const MOST_SUNLIGHT: f32 = 0.75;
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

// The way from the camera to the sun, and how far that is.
fn way_to_sun() -> vec4<f32> {
    let turn = mat3x3<f32>(scene.shadows.sun_from_view[0].xyz, scene.shadows.sun_from_view[1].xyz, scene.shadows.sun_from_view[2].xyz);
    let from_sun = scene.shadows.sun_from_view[3].xyz;
    return vec4<f32>(-normalize(from_sun) * turn, length(from_sun));
}

fn look_at(coordinates: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(coordinates * fog.direction.xy + fog.direction.zw, 1.0);
}

// The number of the first map from this one on that holds a place, or how many there are.
fn map_around(position: vec3<f32>, first: u32) -> u32 {
    for (var index = first; index < scene.shadows.count; index++) {
        if (distance(position, vec3<f32>(0.0, 0.0, scene.shadows.distances[index].z)) < scene.shadows.maps[index].w) {
            return index;
        }
    }
    return scene.shadows.count;
}

// Where a place, seen from the sun, is in a map, and how deep.
fn place_in_map(place: vec3<f32>, index: u32) -> vec3<f32> {
    let map = scene.shadows.maps[index];
    let distances = scene.shadows.distances[index];
    let at = ((place.xy / place.z - map.xy) / map.z) * vec2<f32>(0.5, -0.5) + 0.5;
    return vec3<f32>(at, distances.y / (distances.y - distances.x) * (1.0 - distances.x / place.z));
}

// How much of the light of the sun reaches a place in the fog. It is given as the camera and as the sun see it, with the map
// around it and a place on a disc, always another one.
fn fog_reached(position: vec3<f32>, place: vec3<f32>, around: u32, beside: vec2<f32>) -> f32 {
    let at = place_in_map(place, around);
    let near = textureLoad(shadow_maps, vec2<i32>(at.xy * f32(textureDimensions(shadow_maps).x)), around, 0);
    if (near >= at.z) {
        return 1.0;
    }
    let distances = scene.shadows.distances[around];
    let away = place.z - distances.x / (1.0 - near * (distances.y - distances.x) / distances.y);
    let radius = away * SPREAD;
    // It is dark where neither of two opposite places beside it sees the sun: nowhere at the edge of a shadow, and everywhere as
    // deep inside as light is scattered.
    var wide = around;
    while (wide + 1u < scene.shadows.count && distance(position, vec3<f32>(0.0, 0.0, scene.shadows.distances[wide].z)) + radius > scene.shadows.maps[wide].w) {
        wide++;
    }
    let seen = place_in_map(place, wide);
    let offset = beside * radius / (2.0 * place.z * scene.shadows.maps[wide].z);
    let one = textureSampleCompareLevel(shadow_maps, shadow_sampler, seen.xy + offset, wide, seen.z);
    let other = textureSampleCompareLevel(shadow_maps, shadow_sampler, seen.xy - offset, wide, seen.z);
    return max(one, other);
}

// How much of a short shadow lies on a place, which is seen from the sun.
fn fog_short_shadow(place: vec3<f32>, around: u32) -> f32 {
    var layer = 0u;
    while (layer < 3u && SHORT_MAPS[layer] < around) {
        layer++;
    }
    if (layer == 3u || SHORT_MAPS[layer] >= scene.shadows.count) {
        return 0.0;
    }
    let index = SHORT_MAPS[layer];
    let distances = scene.shadows.distances[index];
    let at = place_in_map(place, index).xy * f32(textureDimensions(short_shadow_maps).x);
    let near = textureLoad(short_shadow_maps, vec2<i32>(at), layer, 0);
    let away = place.z - distances.x / (1.0 - near * (distances.y - distances.x) / distances.y);
    return select(0.0, saturate1(1.0 - away / scene.shadows.short.x), away > 0.0);
}

// The share of the fog between the camera and what a pixel shows that the sun reaches.
@fragment
fn fog_sunlit_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let pixel = vec2<u32>(input.position.xy);
    let look = look_at(input.coordinates);
    let seen = textureLoad(seen_distance, pixel, 0).r;
    let cell = pixel % PATTERN;
    let order = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let place_in_cell = order[cell.y * PATTERN + cell.x];
    let begin = (place_in_cell + 0.5) / f32(PATTERN * PATTERN);
    let step_length = max(seen - fog.range.x, 0.0) / f32(FOG_STEPS);
    // The same way as the sun sees it.
    let from_sun = scene.shadows.sun_from_view[3].xyz;
    let look_from_sun = (scene.shadows.sun_from_view * vec4<f32>(look, 0.0)).xyz;
    var around = 0u;
    var sum = 0.0;
    for (var step = 0u; step < FOG_STEPS; step++) {
        let away = fog.range.x + step_length * (f32(step) + begin);
        around = map_around(look * away, around);
        if (around == scene.shadows.count) {
            // No map reaches farther.
            sum += f32(FOG_STEPS - step);
            break;
        }
        let place = from_sun + look_from_sun * away;
        // Neither the steps of a look nor the pixels beside each other look at places on one side or in one distance.
        let ring = (u32(place_in_cell) + 5u * step) % (PATTERN * PATTERN);
        let turn = 6.28318 * fract(0.61803 * place_in_cell + 0.41421 * f32(step));
        let beside = sqrt((f32(ring) + 0.5) / f32(PATTERN * PATTERN)) * vec2<f32>(cos(turn), sin(turn));
        var reaching = fog_reached(look * away, place, around, beside);
        if (scene.shadows.short.y > 0.0 && reaching > 0.0) {
            reaching *= 1.0 - scene.shadows.short.y * fog_short_shadow(place, around);
        }
        sum += reaching;
    }
    let sun = way_to_sun();
    return vec4<f32>(sum / f32(FOG_STEPS) * passing_planets(vec3<f32>(0.0), sun.xyz, sun.w), 0.0, 0.0, 1.0);
}

// Evens out the pattern of 4 x 4 pixels, but not across edges.
@fragment
fn fog_smooth_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(input.position.xy);
    let last = vec2<i32>(textureDimensions(fog_sunlit)) - 1;
    let here = textureLoad(seen_distance, pixel, 0).r;
    var sum = textureLoad(fog_sunlit, pixel, 0).r * 1e-3;
    var weights = 1e-3;
    for (var index = 0; index < 16; index++) {
        let place = clamp(pixel + vec2<i32>(index & 3, index >> 2u) - 2, vec2<i32>(0), last);
        let apart = abs(textureLoad(seen_distance, place, 0).r - here) / (here * SAME_SURFACE + 1.0);
        let weight = saturate1(1.0 - apart);
        sum += textureLoad(fog_sunlit, place, 0).r * weight;
        weights += weight;
    }
    return vec4<f32>(sum / weights, 0.0, 0.0, 1.0);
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
    let before = to_energy(fog.colour.rgb);
    let tint = mix(vec3<f32>(1.0), before / max(brightest_of(before), 1e-4), GLARE_TINT);
    // Dark fog swallows most of the light.
    let scattering = sqrt(brightest_of(fog.colour.rgb));
    return vec4<f32>(glow.energy.rgb * tint * (sum * fading * fading * density * shown * scattering), 0.0);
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
    let size = vec2<i32>(textureDimensions(fog_sunlit));
    // Smoothing has moved the light by half a pixel.
    let place = input.coordinates * vec2<f32>(size);
    let corner = floor(place);
    let share = place - corner;
    var sum = 0.0;
    var glow = vec3<f32>(0.0);
    var weights = 0.0;
    for (var index = 0; index < 4; index++) {
        let side = vec2<i32>(index & 1, index >> 1u);
        let pixel = clamp(vec2<i32>(corner) + side, vec2<i32>(0), size - 1);
        let beside = mix(1.0 - share, share, vec2<f32>(side));
        let apart = abs(textureLoad(seen_distance, pixel, 0).r - here) / (here * SAME_SURFACE + 1.0);
        let weight = (beside.x * beside.y + 1e-3) / (1e-2 + apart * apart);
        sum += textureLoad(fog_sunlit, pixel, 0).r * weight;
        glow += textureLoad(fog_glows, pixel, 0).rgb * weight;
        weights += weight;
    }
    let reached = sum / weights;
    let facing = dot(normalize(look_at(input.coordinates)), way_to_sun().xyz);
    let sunlight = fog.colour.a * MOST_SUNLIGHT;
    let before = to_energy(fog.colour.rgb);
    let own = before * (1.0 - sunlight + sunlight * scattered(facing, ONWARD) * reached);
    // Nothing of the glare is left from the side.
    let aside = scattered(0.0, GLARE_ONWARD);
    let glaring = max(scattered(facing, GLARE_ONWARD) - aside, 0.0) / (scattered(1.0, GLARE_ONWARD) - aside);
    let sun = listed_lights[scene.shadows.sun].light.diffuse.rgb;
    let tint = mix(vec3<f32>(1.0), before / max(brightest_of(before), 1e-4), GLARE_TINT);
    let glare = sun / max(brightest_of(sun), 1e-3) * tint * (GLARE * fog.colour.a * glaring * reached);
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
