// Spreads the light of what is brighter than white over its surroundings, as in an eye or a lens. The world is made
// smaller in steps, and the steps are added up again from the smallest: far around the light, only little arrives.

override world_scale: u32 = 1u;

const DISPLAY_GAMMA: f32 = 2.2;
// Light begins to spread from the first energy, and spreads in full from the second. The game's pictures end at white,
// so that a sun is painted hardly brighter than a hull in its light: what reaches white is taken for a source of light.
const START: f32 = 0.55;
const FULL: f32 = 1.1;
// An explosion does not spread more than this, or it would hide the fight behind it.
const LIMIT: f32 = 2.0;
// A single very bright pixel is not to flicker, so that the brighter ones of four count less.
const STEADINESS: f32 = 1.0;
// How much of a step is the smaller one below it.
const WIDTH: f32 = 0.62;

@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;
@group(0) @binding(0) var smaller: texture_2d<f32>;
@group(0) @binding(1) var result: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var same: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;

fn energy_of(colour: vec4<f32>) -> vec3<f32> {
    return pow(max(colour.rgb, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
}

fn brightness_of(energy: vec3<f32>) -> f32 {
    return max(energy.r, max(energy.g, energy.b));
}

fn world_pixel(place: vec2<u32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var y = 0u; y < world_scale; y++) {
        for (var x = 0u; x < world_scale; x++) {
            sum += energy_of(textureLoad(world, place * world_scale + vec2<u32>(x, y), 0));
        }
    }
    return sum / f32(world_scale * world_scale);
}

fn world_pixel_of_samples(place: vec2<u32>) -> vec3<f32> {
    let count = textureNumSamples(world_samples);
    var sum = vec3<f32>(0.0);
    for (var index = 0u; index < count; index++) {
        sum += energy_of(textureLoad(world_samples, place, index));
    }
    return sum / f32(count);
}

// What spreads of a pixel, and its weight.
fn spreading(energy: vec3<f32>) -> vec4<f32> {
    let brightness = brightness_of(energy);
    let share = smoothstep(START, FULL, brightness) * min(1.0, LIMIT / max(brightness, 1e-4));
    let weight = 1.0 / (1.0 + brightness * STEADINESS);
    return vec4<f32>(energy * share * weight, weight);
}

@compute @workgroup_size(8, 8)
fn first_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(result))) {
        return;
    }
    var sum = vec4<f32>(0.0);
    for (var corner = 0u; corner < 4u; corner++) {
        sum += spreading(world_pixel(id.xy * 2u + vec2<u32>(corner & 1u, corner >> 1u)));
    }
    textureStore(result, id.xy, vec4<f32>(sum.rgb / sum.a, 1.0));
}

@compute @workgroup_size(8, 8)
fn first_samples_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(result))) {
        return;
    }
    var sum = vec4<f32>(0.0);
    for (var corner = 0u; corner < 4u; corner++) {
        sum += spreading(world_pixel_of_samples(id.xy * 2u + vec2<u32>(corner & 1u, corner >> 1u)));
    }
    textureStore(result, id.xy, vec4<f32>(sum.rgb / sum.a, 1.0));
}

fn taken(from_texture: texture_2d<f32>, at: vec2<f32>, x: f32, y: f32) -> vec3<f32> {
    let pixel = 1.0 / vec2<f32>(textureDimensions(from_texture));
    return textureSampleLevel(from_texture, smooth_sampler, at + vec2<f32>(x, y) * pixel, 0.0).rgb;
}

// Half as large: thirteen places, weighted so that nothing jumps when a light moves by less than a pixel.
@compute @workgroup_size(8, 8)
fn down_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(result);
    if (any(id.xy >= size)) {
        return;
    }
    let at = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let middle = taken(same, at, 0.0, 0.0) * 0.125;
    let inner = (taken(same, at, -1.0, -1.0) + taken(same, at, 1.0, -1.0) + taken(same, at, -1.0, 1.0) + taken(same, at, 1.0, 1.0)) * 0.125;
    let sides = (taken(same, at, 0.0, -2.0) + taken(same, at, -2.0, 0.0) + taken(same, at, 2.0, 0.0) + taken(same, at, 0.0, 2.0)) * 0.0625;
    let corners = (taken(same, at, -2.0, -2.0) + taken(same, at, 2.0, -2.0) + taken(same, at, -2.0, 2.0) + taken(same, at, 2.0, 2.0)) * 0.03125;
    textureStore(result, id.xy, vec4<f32>(middle + inner + sides + corners, 1.0));
}

// A step together with the smaller ones, which are smoothed as they grow.
@compute @workgroup_size(8, 8)
fn up_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(result);
    if (any(id.xy >= size)) {
        return;
    }
    let at = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let middle = taken(smaller, at, 0.0, 0.0) * 0.25;
    let sides = (taken(smaller, at, 0.0, -1.0) + taken(smaller, at, -1.0, 0.0) + taken(smaller, at, 1.0, 0.0) + taken(smaller, at, 0.0, 1.0)) * 0.125;
    let corners = (taken(smaller, at, -1.0, -1.0) + taken(smaller, at, 1.0, -1.0) + taken(smaller, at, -1.0, 1.0) + taken(smaller, at, 1.0, 1.0)) * 0.0625;
    let own = textureLoad(same, id.xy, 0).rgb;
    textureStore(result, id.xy, vec4<f32>(mix(own, middle + sides + corners, WIDTH), 1.0));
}
