// Spreads the light of what is brighter than white over its surroundings, as in an eye or a lens. The world is made
// smaller in steps, what is bright in it is kept and made smaller too, and those steps are added up from the smallest.

override world_scale: u32 = 1u;
// How much of the light that spreads arrives, shared among the steps.
override STRENGTH: f32 = 0.0;

const DISPLAY_GAMMA: f32 = 2.2;
// Light spreads from this energy on, and begins to this far below it.
const THRESHOLD: f32 = 0.9;
const SOFTNESS: f32 = 0.45;

@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;
@group(0) @binding(0) var smaller: texture_2d<f32>;
@group(0) @binding(1) var result: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var larger: texture_2d<f32>;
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

// The brighter of four pixels count less, so that a single very bright one does not flicker.
fn steadied(energy: vec3<f32>) -> vec4<f32> {
    let weight = 1.0 / (1.0 + brightness_of(energy));
    return vec4<f32>(energy * weight, weight);
}

@compute @workgroup_size(8, 8)
fn first_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(result))) {
        return;
    }
    var sum = vec4<f32>(0.0);
    for (var corner = 0u; corner < 4u; corner++) {
        sum += steadied(world_pixel(id.xy * 2u + vec2<u32>(corner & 1u, corner >> 1u)));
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
        sum += steadied(world_pixel_of_samples(id.xy * 2u + vec2<u32>(corner & 1u, corner >> 1u)));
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
    let middle = taken(larger, at, 0.0, 0.0) * 0.125;
    let inner = (taken(larger, at, -1.0, -1.0) + taken(larger, at, 1.0, -1.0) + taken(larger, at, -1.0, 1.0) + taken(larger, at, 1.0, 1.0)) * 0.125;
    let sides = (taken(larger, at, 0.0, -2.0) + taken(larger, at, -2.0, 0.0) + taken(larger, at, 2.0, 0.0) + taken(larger, at, 0.0, 2.0)) * 0.0625;
    let corners = (taken(larger, at, -2.0, -2.0) + taken(larger, at, 2.0, -2.0) + taken(larger, at, -2.0, 2.0) + taken(larger, at, 2.0, 2.0)) * 0.03125;
    textureStore(result, id.xy, vec4<f32>(middle + inner + sides + corners, 1.0));
}

// What is bright enough to spread. A small light, as a shot, spreads less than an engine or a sun: by the share of
// its brightness that is left in a step whose pixels are as large as a light has to be.
@compute @workgroup_size(8, 8)
fn bright_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(result);
    if (any(id.xy >= size)) {
        return;
    }
    let energy = textureLoad(larger, id.xy, 0).rgb;
    let brightness = max(brightness_of(energy), 1e-4);
    let soft = clamp(brightness - THRESHOLD + SOFTNESS, 0.0, 2.0 * SOFTNESS);
    let over = max(soft * soft / (4.0 * SOFTNESS), brightness - THRESHOLD);
    let around = brightness_of(taken(smaller, (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size), 0.0, 0.0));
    let filled = saturate(pow(around / brightness, 1.0 / DISPLAY_GAMMA));
    textureStore(result, id.xy, vec4<f32>(energy * (over / brightness * filled * STRENGTH), 1.0));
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
    textureStore(result, id.xy, vec4<f32>(textureLoad(larger, id.xy, 0).rgb + middle + sides + corners, 1.0));
}
