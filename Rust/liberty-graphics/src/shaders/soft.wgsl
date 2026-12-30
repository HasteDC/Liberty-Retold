
// Draws clouds, smoke and the like, which are flat, so that they do not end in a line where they go through something. Clouds fade
// out before it. The sprites of effects are as bright as ever before it, for many lie right on something, as smoke on a planet and
// sparks on a hull; they fade out a little way behind its surface. Compiled after fixed_function.wgsl.

@group(2) @binding(0) var world_depth: texture_depth_2d;
@group(2) @binding(0) var world_depth_samples: texture_depth_multisampled_2d;

struct SpriteVertex {
    @builtin(position) @invariant position: vec4<f32>,
    @location(0) diffuse: vec4<f32>,
    @location(1) specular: vec4<f32>,
    @location(2) texture0: vec4<f32>,
    @location(3) texture1: vec4<f32>,
    @location(4) texture2: vec4<f32>,
    @location(5) texture3: vec4<f32>,
    @location(6) fog: vec2<f32>,
    // Where on the sprite this is, from 0 to 1 each way.
    @location(7) place: vec2<f32>,
};

struct Sprite {
    @location(7) place: vec2<f32>,
};

// Sprites have four corners each, one after the other, of which the first and the last are opposite.
@vertex
fn sprite_vertex_main(input: VertexInput, @builtin(vertex_index) index: u32) -> SpriteVertex {
    let vertex = transformed_vertex(input, false);
    let place = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    return SpriteVertex(
        vertex.position, vertex.diffuse, vertex.specular,
        vertex.texture0, vertex.texture1, vertex.texture2, vertex.texture3,
        vertex.fog, place);
}

// How many metres before the camera something of this depth is, or 0 at the far end, where nothing is.
fn distance_of(depth: f32) -> f32 {
    let range = draw.depth_range.y - draw.depth_range.x;
    let distance = transforms.projection[3].z / ((depth - draw.depth_range.x) / range - transforms.projection[2].z);
    return max(distance, 0.0);
}

// Over how many metres a sprite fades out: a share of its smaller side, which is as many pixels long as its place takes to go from
// 0 to 1.
fn sprite_softness(place: vec2<f32>, depth: f32, height: u32) -> f32 {
    let along_x = dpdx(place);
    let along_y = dpdy(place);
    let turned = max(length(vec2<f32>(along_x.x, along_y.x)), length(vec2<f32>(along_x.y, along_y.y)));
    let pixel_size = distance_of(depth) * 2.0 / (transforms.projection[1].y * f32(height));
    return max(pixel.softness * pixel_size / max(turned, 1e-6), 1e-3);
}

// How far something of this depth is before something of that depth, or as far as it takes if nothing is there.
fn apart(behind: f32, depth: f32, softness: f32) -> f32 {
    let distance = distance_of(behind);
    return select(softness, distance - distance_of(depth), distance > 0.0);
}

fn faded(share: f32) -> f32 {
    return smoothstep(0.0, 1.0, saturate1(share));
}

fn softened(color: vec4<f32>, shown: f32) -> vec4<f32> {
    if (pixel.softens_color != 0u) {
        return vec4<f32>(color.rgb * shown, color.a);
    }
    return vec4<f32>(color.rgb, color.a * shown);
}

@fragment
fn soft_pixel_main(input: PixelInput) -> @location(0) vec4<f32> {
    let depth = textureLoad(world_depth, vec2<u32>(input.position.xy), 0);
    return softened(drawn_pixel(input), faded(apart(depth, input.position.z, pixel.softness) / pixel.softness));
}

@fragment
fn soft_samples_pixel_main(input: PixelInput) -> @location(0) vec4<f32> {
    let count = textureNumSamples(world_depth_samples);
    var sum = 0.0;
    var seen = 0.0;
    for (var index = 0u; index < count; index++) {
        let depth = textureLoad(world_depth_samples, vec2<u32>(input.position.xy), index);
        // Samples of something nearer do not get any of it.
        if (depth >= input.position.z) {
            sum += faded(apart(depth, input.position.z, pixel.softness) / pixel.softness);
            seen += 1.0;
        }
    }
    return softened(drawn_pixel(input), sum / max(seen, 1.0));
}

@fragment
fn soft_sprite_pixel_main(input: PixelInput, sprite: Sprite) -> @location(0) vec4<f32> {
    let softness = sprite_softness(sprite.place, input.position.z, textureDimensions(world_depth).y);
    let depth = textureLoad(world_depth, vec2<u32>(input.position.xy), 0);
    return softened(drawn_pixel(input), faded(1.0 + apart(depth, input.position.z, softness) / softness));
}

@fragment
fn soft_sprite_samples_pixel_main(input: PixelInput, sprite: Sprite) -> @location(0) vec4<f32> {
    let softness = sprite_softness(sprite.place, input.position.z, textureDimensions(world_depth_samples).y);
    let count = textureNumSamples(world_depth_samples);
    var sum = 0.0;
    for (var index = 0u; index < count; index++) {
        let depth = textureLoad(world_depth_samples, vec2<u32>(input.position.xy), index);
        sum += faded(1.0 + apart(depth, input.position.z, softness) / softness);
    }
    return softened(drawn_pixel(input), sum / f32(count));
}
