
// What the scene shader reads from textures of the whole scene. OpenGL uses scene_without_maps.wgsl instead.

override SKY_STEPS: f32;
// At how many places a map is read for the edge of a shadow, or 0 if it depends on what throws it, and whether there are short
// shadows, as ShadowDetail in sun_view.rs says.
override SHADOW_LOOKS: i32 = 0;
override SHORT_SHADOWS: bool = true;
// Which of the spheres have maps for short shadows.
override SHORT_MAP_1: u32 = 5u;
override SHORT_MAP_2: u32 = 7u;
override SHORT_MAP_3: u32 = 8u;

// The sky around the scene, each step half as large as the one before.
@group(2) @binding(6) var sky_map: texture_cube<f32>;
@group(2) @binding(7) var sky_sampler: sampler;

// The colour of the sky that way. A rough surface sees it blurred.
fn sky_seen(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    return textureSampleLevel(sky_map, sky_sampler, direction, roughness * SKY_STEPS).rgb * sky_light[0].a;
}

// How far the light of the sun gets, for each sphere around the player.
@group(2) @binding(8) var shadow_maps: texture_depth_2d_array;
@group(2) @binding(9) var shadow_sampler: sampler_comparison;
// The same for what throws a short shadow, for some of the spheres.
@group(2) @binding(10) var short_shadow_maps: texture_depth_2d_array;

// How many pixels of a map a place is taken to lie before its surface, or the surface would throw shadows on itself:
// the more, the flatter the light falls on it.
const SHADOW_OFFSET: f32 = 1.5;
const FLAT_SHADOW_OFFSET: f32 = 3.5;
// How large the sun looks: its radius as a share of its distance. A shadow is dark up to its outline and fades out beyond
// it, the more gently, the farther away that is which throws it.
const SUN_RADIUS: f32 = 0.035;
// How many pixels of a map the outline fades out over at least, so that they are not seen, and at most.
const LEAST_SOFTNESS: f32 = 2.0;
const MOST_SOFTNESS: f32 = 8.0;
// How many pixels an edge fades out over that is equally soft everywhere, for one look. Every look stands for as large a part of it.
const SOFTNESS_PER_LOOK: f32 = 0.75;
// How often a map is read to find what throws a shadow, and how often for its edge.
const NEAR_LOOKS: i32 = 16;
const EDGE_LOOKS: i32 = 32;
// From this share of its radius on, a map passes into the next one, and from this share of the way on that shadows are
// seen, they fade out.
const SHADOW_FADE: f32 = 0.9;

// One of so many places that lie evenly spread over a disc.
fn spread_place(look: i32, looks: i32) -> vec2<f32> {
    let turn = 2.39996 * f32(look);
    return sqrt((f32(look) + 0.5) / f32(looks)) * vec2<f32>(cos(turn), sin(turn));
}

// The share of the light of the sun that reaches a place, by one of the maps.
fn sun_reaching_by(index: u32, position: vec3<f32>, normal: vec3<f32>, facing: f32) -> f32 {
    let map = scene.shadows.maps[index];
    let turn = scene.shadows.sun_from_view;
    let size = f32(textureDimensions(shadow_maps).x);
    let pixel = 2.0 * map.z * turn[3].z / size;
    let place = (turn * vec4<f32>(position + normal * pixel * mix(FLAT_SHADOW_OFFSET, SHADOW_OFFSET, facing), 1.0)).xyz;
    let at = ((place.xy / place.z - map.xy) / map.z) * vec2<f32>(0.5, -0.5) + 0.5;
    let distances = scene.shadows.distances[index];
    let depth = distances.y / (distances.y - distances.x) * (1.0 - distances.x / place.z);
    var looks = SHADOW_LOOKS;
    var softness = SOFTNESS_PER_LOOK * sqrt(f32(SHADOW_LOOKS));
    if (SHADOW_LOOKS == 0) {
        // How far before the surface that lies which may throw a shadow on it.
        var before = 0.0;
        var found = 0.0;
        for (var look = 0; look < NEAR_LOOKS; look++) {
            let beside = spread_place(look, NEAR_LOOKS) * MOST_SOFTNESS;
            let near = textureLoad(shadow_maps, vec2<i32>(at * size + beside), index, 0);
            if (near < depth) {
                before += place.z - distances.x / (1.0 - near * (distances.y - distances.x) / distances.y);
                found += 1.0;
            }
        }
        if (found == 0.0) {
            return 1.0;
        }
        looks = EDGE_LOOKS;
        softness = clamp(before / found * SUN_RADIUS / pixel, LEAST_SOFTNESS, MOST_SOFTNESS);
    }
    var sum = 0.0;
    for (var look = 0; look < looks; look++) {
        let beside = spread_place(look, looks) * softness / size;
        sum += textureSampleCompareLevel(shadow_maps, shadow_sampler, at + beside, index, depth);
    }
    // On the outline half of the looks see the sun. What sees less of it is inside, or in a gap too narrow to be seen.
    return smoothstep(0.5, 1.0, sum / f32(looks));
}

fn sun_reaching(position: vec3<f32>, normal: vec3<f32>, facing: f32) -> f32 {
    let gone = saturate1((length(position) / scene.shadows.reach - SHADOW_FADE) / (1.0 - SHADOW_FADE));
    // What is left for the maps that reach farther.
    var left = 1.0 - gone;
    var sum = gone;
    for (var index = 0u; index < scene.shadows.count && left > 0.0; index++) {
        let middle = vec3<f32>(0.0, 0.0, scene.shadows.distances[index].z);
        let share = distance(position, middle) / scene.shadows.maps[index].w;
        if (share < 1.0) {
            let fade = saturate1((share - SHADOW_FADE) / (1.0 - SHADOW_FADE));
            sum += left * (1.0 - fade) * sun_reaching_by(index, position, normal, facing);
            left *= fade;
        }
    }
    return (sum + left) * (1.0 - scene.shadows.short.y * short_shadow(position, normal));
}

// How much of a short shadow lies on a place, by one of the maps. It fades with the distance from what throws it.
fn short_shadow_by(layer: u32, index: u32, position: vec3<f32>, normal: vec3<f32>) -> f32 {
    let map = scene.shadows.maps[index];
    let turn = scene.shadows.sun_from_view;
    let size = f32(textureDimensions(short_shadow_maps).x);
    let pixel = 2.0 * map.z * turn[3].z / size;
    let place = (turn * vec4<f32>(position + normal * pixel, 1.0)).xyz;
    let at = (((place.xy / place.z - map.xy) / map.z) * vec2<f32>(0.5, -0.5) + 0.5) * size;
    let distances = scene.shadows.distances[index];
    let depth = distances.y / (distances.y - distances.x) * (1.0 - distances.x / place.z);
    var softness = MOST_SOFTNESS;
    var sum = 0.0;
    // First how far away it is, and then its edge, which is softer the farther that is.
    for (var step = 0; step < 2; step++) {
        var before = 0.0;
        var found = 0.0;
        sum = 0.0;
        for (var look = 0; look < NEAR_LOOKS; look++) {
            let beside = spread_place(look, NEAR_LOOKS) * softness;
            let near = textureLoad(short_shadow_maps, vec2<i32>(at + beside), layer, 0);
            if (near < depth) {
                let away = place.z - distances.x / (1.0 - near * (distances.y - distances.x) / distances.y);
                if (away < scene.shadows.short.x) {
                    before += away;
                    found += 1.0;
                    sum += 1.0 - away / scene.shadows.short.x;
                }
            }
        }
        if (found == 0.0) {
            return 0.0;
        }
        softness = clamp(before / found * SUN_RADIUS / pixel, 1.0, MOST_SOFTNESS);
    }
    return sum / f32(NEAR_LOOKS);
}

fn short_shadow(position: vec3<f32>, normal: vec3<f32>) -> f32 {
    if (!SHORT_SHADOWS || scene.shadows.short.y <= 0.0) {
        return 0.0;
    }
    let maps = vec3<u32>(SHORT_MAP_1, SHORT_MAP_2, SHORT_MAP_3);
    var left = 1.0;
    var sum = 0.0;
    for (var layer = 0u; layer < 3u && left > 0.0; layer++) {
        let index = maps[layer];
        if (index >= scene.shadows.count) {
            break;
        }
        let middle = vec3<f32>(0.0, 0.0, scene.shadows.distances[index].z);
        let share = distance(position, middle) / scene.shadows.maps[index].w;
        if (share < 1.0) {
            let fade = saturate1((share - SHADOW_FADE) / (1.0 - SHADOW_FADE));
            sum += left * (1.0 - fade) * short_shadow_by(layer, index, position, normal);
            left *= fade;
        }
    }
    return sum;
}
