// The light of the sun that spills over what stands before it, known as god rays or light shafts. What is bright around the sun and
// has nothing before it is kept, and then smeared over the picture, away from the sun. So there is only more light, never less:
// where something hides part of the sun, it comes past its edges and through its gaps, and it is gone together with the sun.

// How many pixels of the world there are for each of the frame, across and down.
override world_scale: u32 = 1u;
// How far a pass looks, as a share of the way to the sun, and whether it is the last one.
override WAY: f32 = 1.0;
override IS_LAST: bool = false;

struct SunData {
    // The way to the sun from the camera, and how much of its light spills.
    way: vec4<f32>,
    // What a place in the picture, from 0 to 1, is multiplied with, and what is added, for its direction from the camera.
    looks: vec4<f32>,
    // The colour of its light, the strongest of the three as 1. The sun itself is painted white in every system.
    colour: vec4<f32>,
    // Where the sun is in the picture.
    place: vec2<f32>,
};

@group(0) @binding(0) var<uniform> sun: SunData;
@group(0) @binding(1) var world: texture_2d<f32>;
@group(0) @binding(1) var world_samples: texture_multisampled_2d<f32>;
@group(0) @binding(2) var world_depth: texture_depth_2d;
@group(0) @binding(2) var world_depth_samples: texture_depth_multisampled_2d;
@group(0) @binding(3) var result: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var before: texture_2d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;

const DISPLAY_GAMMA: f32 = 2.2;
// How far around the sun light is taken from, the less, the farther away, as one less the cosine of the angle: 6 degrees. The suns
// are painted with a wide glow, which would fill the whole picture.
const SUN_AROUND: f32 = 0.0055;
// How far away from the sun half of the light is left that the smearing leaves, given in the same way: 8 degrees.
const HALF_LEFT: f32 = 0.01;
// Only energy beyond the first spills, and no more than the second, or a small bright spot would flicker.
const THRESHOLD: f32 = 0.3;
const MOST_ENERGY: f32 = 4.0;
// How many places each pass looks at.
const LOOKS: u32 = 12u;

// How far a place in the picture is from the sun, as one less the cosine of the angle.
fn away_from_sun(at: vec2<f32>) -> f32 {
    return 1.0 - dot(normalize(vec3<f32>(at * sun.looks.xy + sun.looks.zw, 1.0)), sun.way.xyz);
}

fn place_of(id: vec3<u32>) -> vec2<f32> {
    return (vec2<f32>(id.xy) + 0.5) / vec2<f32>(textureDimensions(result));
}

// Nothing has been drawn into the depth where the sky is.
fn light_of(colour: vec4<f32>, depth: f32) -> vec3<f32> {
    let energy = pow(max(colour.rgb, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
    return select(vec3<f32>(0.0), energy, depth >= 1.0);
}

// How near to the sun it is, from 0 to 1. What is at 0 does not count and need not be read, which is most of the picture.
fn nearness(id: vec3<u32>) -> f32 {
    return saturate(1.0 - away_from_sun(place_of(id)) / SUN_AROUND);
}

fn kept(id: vec3<u32>, sum: vec3<f32>, near: f32) {
    let energy = sum / 16.0;
    let brightness = max(energy.r, max(energy.g, energy.b));
    let over = clamp(brightness - THRESHOLD, 0.0, MOST_ENERGY) / max(brightness, 1e-4);
    textureStore(result, id.xy, vec4<f32>(energy * sun.colour.rgb * (over * near * near), 1.0));
}

// The picture is a quarter as large as the frame. Of each of the 16 pixels it sees one sample, always another one.
@compute @workgroup_size(8, 8)
fn kept_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(result))) {
        return;
    }
    let near = nearness(id);
    if (near == 0.0) {
        textureStore(result, id.xy, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    var sum = vec3<f32>(0.0);
    for (var index = 0u; index < 16u; index++) {
        let pixel = (id.xy * 4u + vec2<u32>(index & 3u, index >> 2u)) * world_scale + (index % world_scale);
        sum += light_of(textureLoad(world, pixel, 0), textureLoad(world_depth, pixel, 0));
    }
    kept(id, sum, near);
}

@compute @workgroup_size(8, 8)
fn kept_samples_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(result))) {
        return;
    }
    let count = textureNumSamples(world_samples);
    let near = nearness(id);
    if (near == 0.0) {
        textureStore(result, id.xy, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    var sum = vec3<f32>(0.0);
    for (var index = 0u; index < 16u; index++) {
        let pixel = id.xy * 4u + vec2<u32>(index & 3u, index >> 2u);
        let sample = (index + (index >> 2u)) % count;
        sum += light_of(textureLoad(world_samples, pixel, sample), textureLoad(world_depth_samples, pixel, sample));
    }
    kept(id, sum, near);
}

// The mean of what lies on a part of the way to the sun, longer in each pass, so that few looks are as good as all of them
// multiplied.
@compute @workgroup_size(8, 8)
fn smeared_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(result))) {
        return;
    }
    let at = place_of(id);
    var sum = vec3<f32>(0.0);
    for (var look = 0u; look < LOOKS; look++) {
        let place = mix(at, sun.place, f32(look) / f32(LOOKS) * WAY);
        if (all(place >= vec2<f32>(0.0)) && all(place <= vec2<f32>(1.0))) {
            sum += textureSampleLevel(before, smooth_sampler, place, 0.0).rgb;
        }
    }
    let spilling = select(1.0, sun.way.w / (1.0 + away_from_sun(at) / HALF_LEFT), IS_LAST);
    textureStore(result, id.xy, vec4<f32>(sum / f32(LOOKS) * spilling, 1.0));
}
