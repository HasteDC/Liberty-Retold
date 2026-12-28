
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;

override world_scale: u32 = 1u;
override tone_curve: bool = false;

// The glow around bright light, a quarter as large as the frame.
@group(0) @binding(1) var glow: texture_2d<f32>;
@group(0) @binding(2) var glow_sampler: sampler;
// The light of the sun that spills over what stands before it, of the same size.
@group(0) @binding(3) var sun_rays: texture_2d<f32>;

const DISPLAY_GAMMA: f32 = 2.2;
// Energy is shown as it is up to here, and what is brighter gets closer and closer to white. Red, green and blue do so
// each by itself, as they did when they were cut off there: fire turns yellow, and not pink.
const TONE_KNEE: f32 = 0.8;

fn toned(colour: vec3<f32>, glowing: vec3<f32>) -> vec3<f32> {
    let energy = pow(max(colour, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA)) + glowing;
    let room = 1.0 - TONE_KNEE;
    let over = max(energy - TONE_KNEE, vec3<f32>(0.0));
    return pow(min(energy, vec3<f32>(TONE_KNEE)) + room * (1.0 - exp(-over / room)), vec3<f32>(1.0 / DISPLAY_GAMMA));
}

// Each sample is brought into the range of the display before they are averaged, so that the edge of something
// brighter than white stays smooth.
fn displayed(colour: vec4<f32>, glowing: vec3<f32>) -> vec4<f32> {
    if (tone_curve) {
        return vec4<f32>(toned(colour.rgb, glowing), saturate(colour.a));
    }
    return saturate(colour);
}

// The display has 256 steps of each colour, which show as lines in even fog. Pixels between two steps take one or the other, in
// a pattern too fine to be seen.
fn dithered(colour: vec4<f32>, position: vec4<f32>) -> vec4<f32> {
    if (!tone_curve) {
        return colour;
    }
    let place = floor(position.xy);
    let along = vec3<f32>(place.x, place.x + 47.0, place.x + 113.0) * 0.06711056 + place.y * 0.00583715;
    return vec4<f32>(colour.rgb + (fract(52.9829189 * fract(along)) - 0.5) / 255.0, colour.a);
}

fn glow_at(position: vec4<f32>, world_size: vec2<u32>) -> vec3<f32> {
    let place = position.xy / vec2<f32>(world_size);
    return textureSampleLevel(glow, glow_sampler, place, 0.0).rgb + textureSampleLevel(sun_rays, glow_sampler, place, 0.0).rgb;
}

@fragment
fn world_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let origin = vec2<u32>(input.position.xy) * world_scale;
    let glowing = glow_at(input.position, textureDimensions(world) / world_scale);
    var sum = vec4<f32>(0.0);
    for (var y = 0u; y < world_scale; y++) {
        for (var x = 0u; x < world_scale; x++) {
            sum += displayed(textureLoad(world, origin + vec2<u32>(x, y), 0), glowing);
        }
    }
    return dithered(sum / f32(world_scale * world_scale), input.position);
}

@fragment
fn world_samples_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let position = vec2<u32>(input.position.xy);
    let count = textureNumSamples(world_samples);
    let glowing = glow_at(input.position, textureDimensions(world_samples));
    var sum = vec4<f32>(0.0);
    for (var index = 0u; index < count; index++) {
        sum += displayed(textureLoad(world_samples, position, index), glowing);
    }
    return dithered(sum / f32(count), input.position);
}
