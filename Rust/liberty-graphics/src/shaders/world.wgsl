
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;

override world_scale: u32 = 1u;

// Each sample is limited to what the display shows before they are averaged, so that the edge of something
// brighter than white stays smooth.
fn displayed(colour: vec4<f32>) -> vec4<f32> {
    return clamp(colour, vec4<f32>(0.0), vec4<f32>(1.0));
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
