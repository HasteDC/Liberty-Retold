// Takes light from all sides away where it does not get to: in corners, joints and recesses. How closed in a place is, is worked out
// from the depth of the picture, for half the pixels each way, after "Practical Real-Time Strategies for Accurate Indirect
// Occlusion" by Jimenez and others (GTAO): in a few directions across the picture it is looked for how high the surroundings stand
// above the surface on both sides, and what is left of the sky between them. Compiled after screen.wgsl.

// How many pixels of the world there are for each of the frame, across and down.
override world_scale: u32 = 1u;

struct ViewData {
    // What a place in the picture, from 0 to 1, is multiplied with, and what is added, for its direction from the camera.
    looks: vec4<f32>,
    // What makes a depth a distance, and the size of the frame in pixels.
    range: vec2<f32>,
    size: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: ViewData;
@group(0) @binding(1) var world: texture_2d<f32>;
@group(0) @binding(1) var world_samples: texture_multisampled_2d<f32>;
@group(0) @binding(2) var world_depth: texture_depth_2d;
@group(0) @binding(2) var world_depth_samples: texture_depth_multisampled_2d;
@group(0) @binding(3) var result: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var distances: texture_2d<f32>;
// How much of the light from all sides gets to a place, from 0 to 1.
@group(0) @binding(5) var openness: texture_2d<f32>;
// What the world is multiplied with.
@group(0) @binding(6) var left: texture_2d<f32>;

const DISPLAY_GAMMA: f32 = 2.2;
const HALF_TURN: f32 = 3.14159265;
// How far away something may be to close in a place, in metres. Seen from close by it is less, or all of the picture would be looked
// at: at most this share of its height. If it is less than so many pixels, there is nothing to see.
const RADIUS: f32 = 30.0;
const MOST_RADIUS: f32 = 0.12;
const LEAST_RADIUS: f32 = 1.5;
// Over which share of the radius, up to its end, things count less and less.
const FALLOFF: f32 = 0.615;
// In how many directions it is looked, how often to each side, and how much closer together near the place than far from it.
const SLICES: u32 = 2u;
const STEPS: u32 = 4u;
const NEARNESS: f32 = 2.0;
// How much darker closed in places are made than they are by the calculation, and the least that is left there.
const POWER: f32 = 2.2;
const LEAST_LEFT: f32 = 0.03;
// How far away the sky is taken to be.
const SKY: f32 = 1e6;
// By which share of their distance two pixels may differ and still be taken for the same surface.
const SAME_SURFACE: f32 = 0.03;
const PATTERN: u32 = 4u;

fn distance_of(depth: f32) -> f32 {
    let distance = view.range.y / (depth - view.range.x);
    return select(SKY, distance, depth < 1.0 && distance > 0.0);
}

fn is_inside(id: vec3<u32>) -> bool {
    return all(id.xy < textureDimensions(result));
}

@compute @workgroup_size(8, 8)
fn distance_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (is_inside(id)) {
        let depth = textureLoad(world_depth, id.xy * 2u * world_scale, 0);
        textureStore(result, id.xy, vec4<f32>(distance_of(depth), 0.0, 0.0, 1.0));
    }
}

@compute @workgroup_size(8, 8)
fn distance_samples_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (is_inside(id)) {
        let depth = textureLoad(world_depth_samples, id.xy * 2u, 0);
        textureStore(result, id.xy, vec4<f32>(distance_of(depth), 0.0, 0.0, 1.0));
    }
}

// The place that a pixel shows, seen from the camera.
fn seen_at(pixel: vec2<i32>) -> vec3<f32> {
    let coordinates = (vec2<f32>(pixel) * 2.0 + 0.5) / view.size;
    return vec3<f32>(coordinates * view.looks.xy + view.looks.zw, 1.0) * textureLoad(distances, pixel, 0).r;
}

// The way to the next pixel on the same surface: of two sides the one that differs less in distance.
fn along_surface(before: vec3<f32>, here: vec3<f32>, after: vec3<f32>) -> vec3<f32> {
    return select(after - here, here - before, abs(here.z - before.z) < abs(after.z - here.z));
}

// How much of a slice is open above a surface, from the angles up to where it is closed in on one side.
fn open_up_to(horizon: f32, leaning: f32) -> f32 {
    return 0.25 * (cos(leaning) + 2.0 * horizon * sin(leaning) - cos(2.0 * horizon - leaning));
}

@compute @workgroup_size(8, 8)
fn openness_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!is_inside(id)) {
        return;
    }
    let pixel = vec2<i32>(id.xy);
    let last = vec2<i32>(textureDimensions(distances)) - 1;
    let place = seen_at(pixel);
    // A metre at this distance in pixels, of which there are half as many as in the frame.
    let metre = 0.5 * view.size.y / (abs(view.looks.y) * place.z);
    let radius = min(RADIUS * metre, MOST_RADIUS * f32(last.y));
    if (place.z >= SKY || radius < LEAST_RADIUS) {
        textureStore(result, id.xy, vec4<f32>(1.0));
        return;
    }
    let across = along_surface(seen_at(max(pixel - vec2<i32>(1, 0), vec2<i32>(0))), place, seen_at(min(pixel + vec2<i32>(1, 0), last)));
    let down = along_surface(seen_at(max(pixel - vec2<i32>(0, 1), vec2<i32>(0))), place, seen_at(min(pixel + vec2<i32>(0, 1), last)));
    let to_eye = normalize(-place);
    let crossed = cross(across, down);
    let normal = normalize(select(crossed, -crossed, dot(crossed, to_eye) < 0.0));
    let reach = radius / metre;

    // Each of 4 x 4 pixels looks in other directions and at other distances.
    let turned = f32((((id.x + id.y) & 3u) << 2u) + (id.x & 3u)) / f32(PATTERN * PATTERN);
    let moved = f32((id.y - id.x) & 3u) / f32(PATTERN) + 0.125;
    var open = 0.0;
    for (var slice = 0u; slice < SLICES; slice++) {
        let turn = (f32(slice) + turned) / f32(SLICES) * HALF_TURN;
        let way = vec2<f32>(cos(turn), sin(turn));
        let direction = normalize(vec3<f32>(way * view.looks.xy / view.size, 0.0));
        let beside = direction - to_eye * dot(direction, to_eye);
        let axis = normalize(cross(beside, to_eye));
        let in_slice = normal - axis * dot(normal, axis);
        let size = max(length(in_slice), 1e-4);
        let leaning = sign(dot(beside, in_slice)) * acos(clamp(dot(in_slice, to_eye) / size, 0.0, 1.0));
        // Below these the surface itself is in the way.
        let lowest = vec2<f32>(cos(leaning + HALF_TURN * 0.5), cos(leaning - HALF_TURN * 0.5));
        var highest = lowest;
        for (var step = 0u; step < STEPS; step++) {
            let share = (f32(step) + fract(moved + f32(step) * 0.618034)) / f32(STEPS);
            let offset = vec2<i32>(round(way * max(pow(share, NEARNESS) * radius, 1.0)));
            for (var side = 0; side < 2; side++) {
                let at = pixel + select(-offset, offset, side == 0);
                if (any(at < vec2<i32>(0)) || any(at > last)) {
                    continue;
                }
                let apart = seen_at(at) - place;
                let far = length(apart);
                let counts = clamp((reach - far) / (reach * FALLOFF), 0.0, 1.0);
                highest[side] = max(highest[side], mix(lowest[side], dot(apart, to_eye) / max(far, 1e-4), counts));
            }
        }
        open += size * (open_up_to(acos(clamp(highest.x, -1.0, 1.0)), leaning) + open_up_to(-acos(clamp(highest.y, -1.0, 1.0)), leaning));
    }
    // Things too small to be seen in the picture fade away with the distance.
    let shown = clamp(radius / LEAST_RADIUS - 1.0, 0.0, 1.0);
    let closed = max(pow(clamp(open / f32(SLICES), 0.0, 1.0), POWER), LEAST_LEFT);
    textureStore(result, id.xy, vec4<f32>(mix(1.0, closed, shown), 0.0, 0.0, 1.0));
}

// Evens out the pattern of 4 x 4 pixels, but not across edges.
@compute @workgroup_size(8, 8)
fn smooth_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!is_inside(id)) {
        return;
    }
    let pixel = vec2<i32>(id.xy);
    let last = vec2<i32>(textureDimensions(distances)) - 1;
    let here = textureLoad(distances, pixel, 0).r;
    var sum = textureLoad(openness, pixel, 0).r * 1e-3;
    var weights = 1e-3;
    for (var index = 0; index < 16; index++) {
        let place = clamp(pixel + vec2<i32>(index & 3, index >> 2u) - 2, vec2<i32>(0), last);
        let weight = max(1.0 - abs(textureLoad(distances, place, 0).r - here) / (here * SAME_SURFACE), 0.0);
        sum += textureLoad(openness, place, 0).r * weight;
        weights += weight;
    }
    textureStore(result, id.xy, vec4<f32>(sum / weights, 0.0, 0.0, 1.0));
}

// How open a pixel of the frame is that is so far away.
fn open_at(pixel: vec2<f32>, here: f32) -> f32 {
    let last = vec2<i32>(textureDimensions(distances)) - 1;
    // Smoothing has moved it by half a pixel.
    let place = floor(pixel) * 0.5 + 0.5;
    let corner = floor(place);
    let share = place - corner;
    var sum = 0.0;
    var weights = 0.0;
    for (var index = 0; index < 4; index++) {
        let side = vec2<i32>(index & 1, index >> 1u);
        let at = clamp(vec2<i32>(corner) + side, vec2<i32>(0), last);
        let beside = mix(1.0 - share, share, vec2<f32>(side));
        let apart = abs(textureLoad(distances, at, 0).r - here) / (here * SAME_SURFACE);
        let weight = (beside.x * beside.y + 1e-3) / (1e-2 + apart * apart);
        sum += textureLoad(openness, at, 0).r * weight;
        weights += weight;
    }
    return sum / weights;
}

// What is left of the brightness of a pixel, by the share of it that is light from all sides.
fn left_of(pixel: vec2<f32>, share: f32, here: f32) -> vec4<f32> {
    if (share <= 0.0) {
        return vec4<f32>(1.0);
    }
    return vec4<f32>(pow(1.0 - share * (1.0 - open_at(pixel, here)), 1.0 / DISPLAY_GAMMA), 0.0, 0.0, 1.0);
}

@fragment
fn left_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let origin = vec2<u32>(input.position.xy) * world_scale;
    var share = 0.0;
    var here = SKY;
    for (var index = 0u; index < world_scale * world_scale; index++) {
        let pixel = origin + vec2<u32>(index % world_scale, index / world_scale);
        let distance = distance_of(textureLoad(world_depth, pixel, 0));
        share += select(0.0, clamp(textureLoad(world, pixel, 0).a, 0.0, 1.0), distance < SKY);
        here = min(here, distance);
    }
    return left_of(input.position.xy, share / f32(world_scale * world_scale), here);
}

@fragment
fn left_samples_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let pixel = vec2<u32>(input.position.xy);
    let count = textureNumSamples(world_samples);
    var share = 0.0;
    var here = SKY;
    for (var index = 0u; index < count; index++) {
        let distance = distance_of(textureLoad(world_depth_samples, pixel, index));
        share += select(0.0, clamp(textureLoad(world_samples, pixel, index).a, 0.0, 1.0), distance < SKY);
        here = min(here, distance);
    }
    return left_of(input.position.xy, share / f32(count), here);
}

@fragment
fn darken_pixel_main(input: ScreenVertex) -> @location(0) vec4<f32> {
    let share = textureLoad(left, vec2<u32>(input.position.xy) / world_scale, 0).r;
    if (share > 0.998) {
        discard;
    }
    return vec4<f32>(share, share, share, 1.0);
}
