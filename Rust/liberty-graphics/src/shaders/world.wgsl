
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;

override world_scale: u32 = 1u;
override tone_curve: bool = false;

const DISPLAY_GAMMA: f32 = 2.2;
// Colours up to this share of the display's energy are shown as they are. Brighter ones get closer and closer to white,
// red, green and blue each by itself, as they did when they were cut off there: fire turns yellow, and not pink.
const TONE_KNEE: f32 = 0.76;

fn toned(colour: vec3<f32>) -> vec3<f32> {
    let energy = pow(max(colour, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
    let room = 1.0 - TONE_KNEE;
    let over = max(energy - TONE_KNEE, vec3<f32>(0.0));
    return pow(min(energy, vec3<f32>(TONE_KNEE)) + room * over / (over + room), vec3<f32>(1.0 / DISPLAY_GAMMA));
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
