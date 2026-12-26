
// What the scene shader reads from textures of the whole scene. A device that cannot bind that many textures at once
// uses scene_without_maps.wgsl instead.

override SKY_STEPS: f32;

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

// How many pixels of a map a place is taken to lie before its surface, or the surface would throw shadows on itself:
// the more, the flatter the light falls on it.
const SHADOW_OFFSET: f32 = 1.5;
const FLAT_SHADOW_OFFSET: f32 = 3.5;
// From this share of its radius on, a map passes into the next one.
const SHADOW_FADE: f32 = 0.9;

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
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let beside = vec2<f32>(f32(x), f32(y)) / size;
            sum += textureSampleCompareLevel(shadow_maps, shadow_sampler, at + beside, index, depth);
        }
    }
    return sum / 9.0;
}

fn sun_reaching(position: vec3<f32>, normal: vec3<f32>, facing: f32) -> f32 {
    let distance = length(position);
    for (var index = 0u; index < scene.shadows.count; index++) {
        let share = distance / scene.shadows.maps[index].w;
        if (share < 1.0) {
            let reaching = sun_reaching_by(index, position, normal, facing);
            let fade = saturate1((share - SHADOW_FADE) / (1.0 - SHADOW_FADE));
            if (fade == 0.0) {
                return reaching;
            }
            var next = 1.0;
            if (index + 1u < scene.shadows.count) {
                next = sun_reaching_by(index + 1u, position, normal, facing);
            }
            return mix(reaching, next, fade);
        }
    }
    return 1.0;
}
