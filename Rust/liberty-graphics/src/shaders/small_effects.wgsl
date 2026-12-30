// Effects are drawn into an image smaller than the world where that cannot be seen, and laid over the world from there.

// How many pixels of the world one pixel of the image is as wide as.
override PIXELS: u32 = 2u;

@group(0) @binding(0) var world_depth: texture_depth_2d;
@group(0) @binding(1) var world_depth_samples: texture_depth_multisampled_2d;
@group(0) @binding(2) var small_depth: texture_depth_2d;
// The light of the effects, and in its alpha how much is seen through them.
@group(0) @binding(3) var small: texture_2d<f32>;

@vertex
fn small_vertex_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

// Where something thin stands before something far away, one depth cannot stand for both. So the pixels take the nearest
// and the farthest in turns, as on a chessboard, and close to every pixel of the world there is one of its depth.
fn chosen(place: vec2<u32>, near: f32, far: f32) -> f32 {
    return select(far, near, ((place.x ^ place.y) & 1u) == 0u);
}

@fragment
fn shrunk_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    let place = vec2<u32>(position.xy);
    let last = textureDimensions(world_depth) - 1u;
    var near = 1.0;
    var far = 0.0;
    for (var index = 0u; index < PIXELS * PIXELS; index++) {
        let at = min(place * PIXELS + vec2<u32>(index % PIXELS, index / PIXELS), last);
        let depth = textureLoad(world_depth, at, 0);
        near = min(near, depth);
        far = max(far, depth);
    }
    return chosen(place, near, far);
}

@fragment
fn shrunk_samples_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    let place = vec2<u32>(position.xy);
    let last = textureDimensions(world_depth_samples) - 1u;
    var near = 1.0;
    var far = 0.0;
    for (var index = 0u; index < PIXELS * PIXELS; index++) {
        let at = min(place * PIXELS + vec2<u32>(index % PIXELS, index / PIXELS), last);
        let depth = textureLoad(world_depth_samples, at, 0);
        near = min(near, depth);
        far = max(far, depth);
    }
    return chosen(place, near, far);
}

// How much a difference in depth counts against being close by, as a share of the distance.
const ALIKE: f32 = 0.02;

// What a pixel of the world has over it: a mix of the four nearest pixels, the more of each the more alike its depth is.
fn laid(position: vec2<f32>, depth: f32) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(small)) - 1;
    let place = position / f32(PIXELS) - 0.5;
    let corner = floor(place);
    let share = place - corner;
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var index = 0; index < 4; index++) {
        let side = vec2<i32>(index & 1, index >> 1u);
        let at = clamp(vec2<i32>(corner) + side, vec2<i32>(0), last);
        let close = mix(1.0 - share, share, vec2<f32>(side));
        let apart = abs(textureLoad(small_depth, at, 0) - depth) / max(1.0 - depth, 1e-7);
        let weight = (close.x * close.y + 1e-3) / (ALIKE + apart);
        sum += textureLoad(small, at, 0) * weight;
        weights += weight;
    }
    return sum / weights;
}

// Most of the image is often empty, and nothing has to be laid there.
fn is_empty(position: vec2<f32>) -> bool {
    let last = vec2<i32>(textureDimensions(small)) - 1;
    let corner = vec2<i32>(floor(position / f32(PIXELS) - 0.5));
    for (var index = 0; index < 4; index++) {
        let at = clamp(corner + vec2<i32>(index & 1, index >> 1u), vec2<i32>(0), last);
        if (any(textureLoad(small, at, 0) != vec4<f32>(0.0, 0.0, 0.0, 1.0))) {
            return false;
        }
    }
    return true;
}

@fragment
fn laid_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    if (is_empty(position.xy)) {
        discard;
    }
    return laid(position.xy, textureLoad(world_depth, vec2<u32>(position.xy), 0));
}

@fragment
fn laid_samples_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    if (is_empty(position.xy)) {
        discard;
    }
    return laid(position.xy, textureLoad(world_depth_samples, vec2<u32>(position.xy), 0));
}
