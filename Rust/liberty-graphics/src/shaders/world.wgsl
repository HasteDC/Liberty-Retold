
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;

override world_scale: u32 = 1u;
override tone_curve: bool = false;

struct Adaptation {
    // The binary logarithm of the energy of a grey as bright as the world.
    brightness: f32,
};

@group(0) @binding(1) var<uniform> adaptation: Adaptation;

const DISPLAY_GAMMA: f32 = 2.2;
// What is brighter than the world is on average gets brighter still, and what is darker gets darker, by this power.
const CONTRAST: f32 = 1.22;
// The average is taken to lie between these, so that a view of empty space or of snow does not go to extremes.
const DARKEST_AVERAGE: f32 = 0.005;
const BRIGHTEST_AVERAGE: f32 = 0.2;
// Brighter energies than this get closer and closer to white, red, green and blue each by itself, as they did when they
// were cut off there: fire turns yellow, and not pink.
const TONE_KNEE: f32 = 0.5;

fn toned(colour: vec3<f32>) -> vec3<f32> {
    let energy = pow(max(colour, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
    let brightness = max(dot(energy, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-6);
    let average = clamp(exp2(adaptation.brightness), DARKEST_AVERAGE, BRIGHTEST_AVERAGE);
    let contrasted = energy * pow(brightness / average, CONTRAST - 1.0);
    let room = 1.0 - TONE_KNEE;
    let over = max(contrasted - TONE_KNEE, vec3<f32>(0.0));
    return pow(min(contrasted, vec3<f32>(TONE_KNEE)) + room * over / (over + room), vec3<f32>(1.0 / DISPLAY_GAMMA));
}

// Each sample is brought into the range of the display before they are averaged, so that the edge of something
// brighter than white stays smooth.
fn displayed(colour: vec4<f32>) -> vec4<f32> {
    if (tone_curve) {
        return vec4<f32>(toned(colour.rgb), saturate(colour.a));
    }
    return saturate(colour);
}

@fragment
fn world_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let origin = vec2<u32>(input.position.xy) * world_scale;
    var sum = vec4<f32>(0.0);
    for (var y = 0u; y < world_scale; y++) {
        for (var x = 0u; x < world_scale; x++) {
            sum += displayed(textureLoad(world, origin + vec2<u32>(x, y), 0));
        }
    }
    return sum / f32(world_scale * world_scale);
}

@fragment
fn world_samples_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let position = vec2<u32>(input.position.xy);
    let count = textureNumSamples(world_samples);
    var sum = vec4<f32>(0.0);
    for (var index = 0u; index < count; index++) {
        sum += displayed(textureLoad(world_samples, position, index));
    }
    return sum / f32(count);
}
