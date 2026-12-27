
// Draws clouds and the like, which are flat, so that they do not end in a line where they go through something: they fade out
// the nearer they are to what lies behind them. Compiled after fixed_function.wgsl.

@group(2) @binding(0) var world_depth: texture_depth_2d;
@group(2) @binding(0) var world_depth_samples: texture_depth_multisampled_2d;

// How many metres before the camera something of this depth is, or 0 at the far end, where nothing is.
fn distance_of(depth: f32) -> f32 {
    let range = draw.depth_range.y - draw.depth_range.x;
    let distance = transforms.projection[3].z / ((depth - draw.depth_range.x) / range - transforms.projection[2].z);
    return max(distance, 0.0);
}

// How much shows of a pixel of this depth before something of that depth.
fn shown_before(behind: f32, depth: f32) -> f32 {
    let distance = distance_of(behind);
    let apart = select(pixel.softness, distance - distance_of(depth), distance > 0.0);
    return smoothstep(0.0, 1.0, saturate1(apart / pixel.softness));
}

fn softened(color: vec4<f32>, shown: f32) -> vec4<f32> {
    if (pixel.softens_color != 0u) {
        return vec4<f32>(color.rgb * shown, color.a);
    }
    return vec4<f32>(color.rgb, color.a * shown);
}

@fragment
fn soft_pixel_main(input: PixelInput) -> @location(0) vec4<f32> {
    let color = drawn_pixel(input);
    let depth = textureLoad(world_depth, vec2<u32>(input.position.xy), 0);
    return softened(color, shown_before(depth, input.position.z));
}

@fragment
fn soft_samples_pixel_main(input: PixelInput) -> @location(0) vec4<f32> {
    let color = drawn_pixel(input);
    let count = textureNumSamples(world_depth_samples);
    var sum = 0.0;
    var seen = 0.0;
    // Samples of something nearer do not get any of it.
    for (var index = 0u; index < count; index++) {
        let depth = textureLoad(world_depth_samples, vec2<u32>(input.position.xy), index);
        if (depth >= input.position.z) {
            sum += shown_before(depth, input.position.z);
            seen += 1.0;
        }
    }
    return softened(color, sum / max(seen, 1.0));
}
