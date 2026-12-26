// Moves the particles of effects and makes the sprites they are drawn as. Three programs run over lists of particles:
// start_main puts new ones into the pool, step_main moves them, sprites_main writes four vertices for each.

struct Particle {
    position: vec3<f32>,
    age: f32,
    velocity: vec3<f32>,
    inverse_life_span: f32,
    // Which way a flat sprite was turned when it was last drawn.
    up: vec3<f32>,
    padding: u32,
};

struct Start {
    position: vec3<f32>,
    age: f32,
    velocity: vec3<f32>,
    inverse_life_span: f32,
    up: vec3<f32>,
    slot: u32,
};

struct Step {
    seconds: f32,
    first_force: u32,
    forces: u32,
    seed: u32,
};

struct Force {
    // A direction, a target velocity, a centre or a normal, by the kind of force.
    vector: vec3<f32>,
    kind: u32,
    // A point on the plane that particles bounce off.
    point: vec3<f32>,
    // How much of the way to the target velocity a particle goes, or how much speed it keeps when it bounces.
    share: f32,
    // For a bounce, the seconds of the movement to look back on.
    magnitude: f32,
    inverse_radius: f32,
    parameter: f32,
    // The strength of a radial force by distance.
    curve: u32,
};

struct Sprites {
    to_view: mat4x4<f32>,
    camera: vec3<f32>,
    kind: u32,
    flags: u32,
    parameter: f32,
    level: f32,
    // What to add to four times the number of an entry in its list for the first vertex of its sprite.
    vertex_offset: u32,
    first_frame: u32,
    // 0 if all particles show the same frame.
    frames: u32,
    color: u32,
    alpha: u32,
    frame: u32,
    // Size, rotation and aspect, or scale, length and width.
    size: u32,
    second: u32,
    third: u32,
};

// The part of a list a dispatch runs over.
struct Range {
    first: u32,
    count: u32,
    // How many entries of the same list came before.
    skipped: u32,
};

const FORCE_TOWARD: u32 = 0u;
const FORCE_PUSH: u32 = 1u;
const FORCE_BOUNCE: u32 = 2u;
const FORCE_RADIAL: u32 = 3u;
const FORCE_TURBULENCE: u32 = 4u;

const SPRITE_SQUARE: u32 = 0u;
const SPRITE_TRIANGLE: u32 = 1u;
const SPRITE_STREAK: u32 = 2u;
const SPRITE_FLAT: u32 = 3u;

const FLAG_MOTION_BLUR: u32 = 1u;
const FLAG_CENTERED: u32 = 2u;
const FLAG_ANGLE_FADE: u32 = 4u;
const FLAG_HALF_FRAME: u32 = 8u;

const EASING_STEP: u32 = 0u;
const EASING_IN: u32 = 2u;
const EASING_OUT: u32 = 3u;
const EASING_SMOOTH: u32 = 4u;
const EASING_IN_RISING: u32 = 5u;
const EASING_IN_FALLING: u32 = 6u;

const BLUR_TIME: f32 = 0.0333333;
// Sprites seen edge on fade out between these, from the sine or cosine of the angle.
const FADE_START: f32 = 0.8660254;
const FADE_END: f32 = 0.9848077;
const FADE_SCALE: f32 = 8.418759;

const VERTEX_WORDS: u32 = 6u;

@group(0) @binding(0) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(1) var<uniform> range: Range;

@group(1) @binding(0) var<storage, read> starts: array<Start>;

// A slot in the pool and the step or the sprites it belongs to.
@group(1) @binding(0) var<storage, read> entries: array<vec2<u32>>;
// Ramps and their curves. A ramp is its easing, the number of its curves, and for each a parameter and where it is.
// A curve is its easing, the number of its keys, and for each a time and a value.
@group(1) @binding(1) var<storage, read> curves: array<u32>;
@group(1) @binding(2) var<storage, read> steps: array<Step>;
@group(1) @binding(3) var<storage, read> forces: array<Force>;

@group(1) @binding(2) var<storage, read> draws: array<Sprites>;
@group(1) @binding(3) var<storage, read> frames: array<vec4<f32>>;
@group(1) @binding(4) var<storage, read_write> vertices: array<u32>;

fn direction_of(value: vec3<f32>, otherwise: vec3<f32>) -> vec3<f32> {
    let size = length(value);
    return select(value / size, otherwise, size <= 0.000001);
}

fn curve_time(curve: u32, key: u32) -> f32 {
    return bitcast<f32>(curves[curve + 2u + key * 2u]);
}

fn curve_word(curve: u32, key: u32) -> u32 {
    return curves[curve + 3u + key * 2u];
}

struct Place {
    key: u32,
    between: bool,
    fraction: f32,
};

// Where a time lies among the keys of a curve.
fn curve_place(curve: u32, time: f32) -> Place {
    let last = curves[curve + 1u] - 1u;
    if (time <= curve_time(curve, 0u)) {
        return Place(0u, false, 0.0);
    }
    if (time >= curve_time(curve, last)) {
        return Place(last, false, 0.0);
    }
    var key = 0u;
    while (key + 1u < last && curve_time(curve, key + 1u) < time) {
        key++;
    }
    let start = curve_time(curve, key);
    let size = curve_time(curve, key + 1u) - start;
    return Place(key, true, select((time - start) / size, 0.0, size == 0.0));
}

fn eased_out(fraction: f32) -> f32 {
    return 1.0 - (1.0 - fraction) * (1.0 - fraction);
}

fn eased(easing: u32, fraction: f32, rising: bool, falling: bool) -> f32 {
    switch easing {
        case EASING_IN: { return fraction * fraction; }
        case EASING_OUT: { return eased_out(fraction); }
        case EASING_SMOOTH: { return (fraction * -2.0 + 3.0) * fraction * fraction; }
        case EASING_IN_RISING: { return select(eased_out(fraction), fraction * fraction, rising); }
        case EASING_IN_FALLING: { return select(eased_out(fraction), fraction * fraction, falling); }
        default: { return fraction; }
    }
}

fn curve_number(curve: u32, time: f32) -> f32 {
    if (curves[curve + 1u] == 0u) {
        return 0.0;
    }
    let place = curve_place(curve, time);
    let start = bitcast<f32>(curve_word(curve, place.key));
    if (!place.between || curves[curve] == EASING_STEP) {
        return start;
    }
    let end = bitcast<f32>(curve_word(curve, place.key + 1u));
    return (end - start) * eased(curves[curve], place.fraction, start < end, end < start) + start;
}

fn channels(color: u32) -> vec3<i32> {
    return vec3<i32>((vec3<u32>(color) >> vec3<u32>(16u, 8u, 0u)) & vec3<u32>(255u));
}

fn packed(color: vec3<i32>) -> u32 {
    let bytes = vec3<u32>(color) & vec3<u32>(255u);
    return (bytes.r << 16u) | (bytes.g << 8u) | bytes.b;
}

fn mixed(start: u32, end: u32, fraction: f32) -> u32 {
    let low = channels(start);
    return packed(low + (((channels(end) - low) * i32(fraction * 255.0)) >> vec3<u32>(8u)));
}

fn mixed_smooth(start: u32, end: u32, fraction: f32) -> u32 {
    let weight = i32(round((fraction * -2.0 + 3.0) * fraction * fraction * 255.0));
    let sum = ((channels(end) * weight) >> vec3<u32>(8u)) + ((channels(start) * (255 - weight)) >> vec3<u32>(8u));
    return packed(min(sum, vec3<i32>(255)));
}

fn curve_color(curve: u32, time: f32) -> u32 {
    if (curves[curve + 1u] == 0u) {
        return 0u;
    }
    let place = curve_place(curve, time);
    let start = curve_word(curve, place.key);
    if (!place.between || curves[curve] == EASING_STEP) {
        return start;
    }
    let end = curve_word(curve, place.key + 1u);
    if (curves[curve] == EASING_SMOOTH) {
        return mixed_smooth(start, end, place.fraction);
    }
    return mixed(start, end, eased(curves[curve], place.fraction, start < end, end < start));
}

struct Rung {
    lower: u32,
    upper: u32,
    fraction: f32,
};

// The curves of a ramp a parameter lies between.
fn ramp_rung(ramp: u32, parameter: f32) -> Rung {
    let last = curves[ramp + 1u] - 1u;
    if (last == 0u || parameter <= curve_time(ramp, 0u)) {
        return Rung(curve_word(ramp, 0u), 0u, 0.0);
    }
    if (parameter >= curve_time(ramp, last)) {
        return Rung(curve_word(ramp, last), 0u, 0.0);
    }
    var key = 0u;
    while (key + 1u < last && parameter >= curve_time(ramp, key + 1u)) {
        key++;
    }
    let lower = curve_word(ramp, key);
    if (curves[ramp] == EASING_STEP) {
        return Rung(lower, 0u, 0.0);
    }
    let start = curve_time(ramp, key);
    return Rung(lower, curve_word(ramp, key + 1u), (parameter - start) / (curve_time(ramp, key + 1u) - start));
}

fn ramp_number(ramp: u32, parameter: f32, time: f32) -> f32 {
    if (curves[ramp + 1u] == 0u) {
        return 0.0;
    }
    let rung = ramp_rung(ramp, parameter);
    let lower = curve_number(rung.lower, time);
    if (rung.upper == 0u) {
        return lower;
    }
    let upper = curve_number(rung.upper, time);
    // Between curves, rising and falling are the other way around than between keys.
    let weight = eased(curves[ramp], rung.fraction, upper < lower, lower < upper);
    return upper * weight + lower * (1.0 - weight);
}

fn channel_sum(color: u32) -> i32 {
    let value = channels(color);
    return value.r + value.g + value.b;
}

fn ramp_color(ramp: u32, parameter: f32, time: f32) -> u32 {
    if (curves[ramp + 1u] == 0u) {
        return 0u;
    }
    let rung = ramp_rung(ramp, parameter);
    let lower = curve_color(rung.lower, time);
    if (rung.upper == 0u) {
        return lower;
    }
    let upper = curve_color(rung.upper, time);
    let rising = channel_sum(upper) < channel_sum(lower);
    let falling = channel_sum(lower) < channel_sum(upper);
    return mixed(lower, upper, eased(curves[ramp], rung.fraction, rising, falling));
}

@compute @workgroup_size(64)
fn start_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= range.count) {
        return;
    }
    let start = starts[range.first + id.x];
    particles[start.slot] = Particle(start.position, start.age, start.velocity, start.inverse_life_span, start.up, 0u);
}

// Four numbers from 0 to 1 that look random, the same for the same particle and step.
fn random4(slot: u32, seed: u32, force: u32) -> vec4<f32> {
    var value = vec4<u32>(slot, seed, force, slot ^ seed) * 1664525u + 1013904223u;
    value += value.yzxy * value.wxyz;
    value ^= value >> vec4<u32>(16u);
    value += value.yzxy * value.wxyz;
    return vec4<f32>(value >> vec4<u32>(8u)) / 16777215.0;
}

fn bounced(particle: Particle, force: Force, seconds: f32) -> Particle {
    var result = particle;
    let offset = force.vector * 5.0;
    let raised = particle.position + offset;
    let before = dot(raised - force.point, force.vector);
    let moved = particle.velocity * seconds;
    if (before < 0.0 || dot(moved, force.vector) > 0.0) {
        return result;
    }
    let lowered = moved - offset;
    let after = dot(raised + lowered - force.point, force.vector);
    if (after > 0.0) {
        return result;
    }
    let crossing = before / (before - after);
    result.position = lowered * crossing + raised;
    let speed = length(particle.velocity);
    if (speed > 0.001) {
        result.velocity = reflect(particle.velocity / speed, force.vector) * speed * force.share;
        result.position -= result.velocity * ((1.0 - crossing) * seconds);
    }
    return result;
}

@compute @workgroup_size(64)
fn step_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= range.count) {
        return;
    }
    let entry = entries[range.first + id.x];
    let step = steps[entry.y];
    var particle = particles[entry.x];
    for (var index = 0u; index < step.forces; index++) {
        let force = forces[step.first_force + index];
        switch force.kind {
            case FORCE_TOWARD: {
                particle.velocity = mix(particle.velocity, force.vector, force.share);
            }
            case FORCE_PUSH: {
                particle.velocity += force.vector;
            }
            case FORCE_BOUNCE: {
                particle = bounced(particle, force, force.magnitude);
            }
            case FORCE_RADIAL: {
                let offset = force.vector - particle.position;
                let distance = min(length(offset) * force.inverse_radius, 1.0);
                let strength = ramp_number(force.curve, force.parameter, distance) * force.magnitude;
                particle.velocity = mix(particle.velocity, offset * strength, force.share);
            }
            default: {
                let random = random4(entry.x, step.seed, index);
                let target_velocity = direction_of(random.xyz * 2.0 - 1.0, vec3<f32>(0.0)) * (random.w * force.magnitude);
                particle.velocity = mix(particle.velocity, target_velocity, force.share);
            }
        }
    }
    particle.age += step.seconds;
    particle.position += particle.velocity * step.seconds;
    particles[entry.x] = particle;
}

fn write_vertex(index: u32, position: vec3<f32>, color: u32, coordinates: vec2<f32>) {
    let word = index * VERTEX_WORDS;
    vertices[word] = bitcast<u32>(position.x);
    vertices[word + 1u] = bitcast<u32>(position.y);
    vertices[word + 2u] = bitcast<u32>(position.z);
    vertices[word + 3u] = color;
    vertices[word + 4u] = bitcast<u32>(coordinates.x);
    vertices[word + 5u] = bitcast<u32>(coordinates.y);
}

// Written out, because the compiler of DirectX gives up on arrays here.
struct Corners {
    first: vec3<f32>,
    second: vec3<f32>,
    third: vec3<f32>,
    fourth: vec3<f32>,
    alpha: f32,
};

fn nothing() -> Corners {
    return Corners(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), 0.0);
}

fn with_depth(position: vec3<f32>, depth: f32) -> vec3<f32> {
    return vec3<f32>(position.xy, depth);
}

fn square(draw: Sprites, particle: Particle, age: f32) -> Corners {
    let position = (draw.to_view * vec4<f32>(particle.position, 1.0)).xyz;
    let alpha = ramp_number(draw.alpha, draw.parameter, age);
    let size = ramp_number(draw.size, draw.parameter, age) * draw.level;
    if (position.z > 0.0 || alpha < 0.01) {
        return nothing();
    }
    let aspect = ramp_number(draw.third, draw.parameter, age);
    if ((draw.flags & FLAG_MOTION_BLUR) != 0u) {
        let velocity = (draw.to_view * vec4<f32>(particle.velocity, 0.0)).xyz;
        let across_view = cross(cross(position, velocity), position);
        let reach = length(across_view);
        if (reach == 0.0) {
            return nothing();
        }
        var along = across_view / reach;
        let tail = position - along * (dot(velocity, along) * BLUR_TIME);
        along *= size;
        let across = vec3<f32>(-along.y, along.x, 0.0) * aspect;
        return Corners(
            with_depth(position + across + along, position.z),
            with_depth(tail - along + across, position.z),
            with_depth(position + along - across, position.z),
            with_depth(tail - along - across, position.z), alpha);
    }
    let angle = ramp_number(draw.second, draw.parameter, age);
    let turned = vec2<f32>(cos(angle), sin(angle));
    let across = turned * (aspect * size);
    let along = turned * size;
    let first = vec3<f32>(along.y + across.x, along.x - across.y, 0.0);
    let second = vec3<f32>(along.y - across.x, along.x + across.y, 0.0);
    return Corners(position - first, position - second, position + second, position + first, alpha);
}

// The third corner is given twice, so that the second half of the sprite is empty.
fn triangle(draw: Sprites, particle: Particle, age: f32) -> Corners {
    let alpha = ramp_number(draw.alpha, draw.parameter, age);
    if (alpha < 0.01) {
        return nothing();
    }
    let position = (draw.to_view * vec4<f32>(particle.position, 1.0)).xyz;
    let size = ramp_number(draw.size, draw.parameter, age) * draw.level;
    let radius = size + size;
    let angle = ramp_number(draw.second, draw.parameter, age);
    let turned = vec2<f32>(cos(angle), sin(angle));
    let side = turned * (radius * 0.8660254);
    let center = turned * size;
    let first = position + vec3<f32>(side.x - center.y, -side.y - center.x, 0.0);
    let second = position + vec3<f32>(-side.x - center.y, side.y - center.x, 0.0);
    let third = position + vec3<f32>(turned.y * radius, turned.x * radius, 0.0);
    return Corners(third, second, first, first, alpha);
}

fn faded(alpha: f32, edge: f32) -> f32 {
    if (edge > FADE_END) {
        return 0.0;
    }
    if (edge > FADE_START) {
        let fade = (FADE_END - edge) * FADE_SCALE;
        return alpha * fade * fade;
    }
    return alpha;
}

fn streak(draw: Sprites, particle: Particle, age: f32) -> Corners {
    var alpha = ramp_number(draw.alpha, draw.parameter, age);
    let scale = ramp_number(draw.size, draw.parameter, age) * draw.level;
    let size = ramp_number(draw.second, draw.parameter, age) * scale;
    let half_width = ramp_number(draw.third, draw.parameter, age) * scale * 0.5;
    if (size <= 0.000001 || half_width <= 0.000001 || alpha <= 0.0001) {
        return nothing();
    }
    let speed = length(particle.velocity);
    let direction = direction_of(particle.velocity, vec3<f32>(0.0, 1.0, 0.0));
    var to_eye = particle.position - draw.camera;
    if ((draw.flags & FLAG_ANGLE_FADE) != 0u) {
        to_eye = direction_of(to_eye, vec3<f32>(0.0, 1.0, 0.0));
        alpha = faded(alpha, abs(dot(to_eye, direction)));
        if (alpha <= 0.0001) {
            return nothing();
        }
    }
    let reach = select(size, speed * BLUR_TIME + size, (draw.flags & FLAG_MOTION_BLUR) != 0u);
    let offset = select(vec3<f32>(0.0), direction * (reach * 0.5), (draw.flags & FLAG_CENTERED) != 0u);
    let start = particle.position - offset;
    let tip = start + direction * reach;
    let across = cross(direction, to_eye);
    let across_size = length(across);
    if (across_size <= 0.000001) {
        return nothing();
    }
    let side = across * (half_width / across_size);
    return Corners(start + side, start - side, tip + side, tip - side, alpha);
}

fn flat_sprite(draw: Sprites, slot: u32, particle: Particle, age: f32) -> Corners {
    var alpha = ramp_number(draw.alpha, draw.parameter, age);
    let half_size = ramp_number(draw.size, draw.parameter, age) * draw.level * 0.5;
    if (half_size <= 0.000001 || alpha <= 0.000001) {
        return nothing();
    }
    let still = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0),
        all(abs(particle.up - vec3<f32>(0.0, 1.0, 0.0)) <= vec3<f32>(0.0001)));
    let direction = direction_of(particle.velocity, still);
    if ((draw.flags & FLAG_ANGLE_FADE) != 0u) {
        let to_camera = direction_of(draw.camera - particle.position, vec3<f32>(0.0, 1.0, 0.0));
        alpha = faded(alpha, 1.0 - abs(dot(direction, to_camera)));
        if (alpha <= 0.000001) {
            return nothing();
        }
    }
    let across = normalize(cross(particle.up, direction));
    let up = cross(direction, across);
    particles[slot].up = up;
    let sum = (up + across) * half_size;
    let difference = (up - across) * half_size;
    let position = particle.position;
    return Corners(position - difference, position + sum, position - sum, position + difference, alpha);
}

// Takes corners from the space of the particles into that of the camera.
fn seen(draw: Sprites, corners: Corners) -> Corners {
    if (corners.alpha == 0.0) {
        return corners;
    }
    return Corners(
        (draw.to_view * vec4<f32>(corners.first, 1.0)).xyz,
        (draw.to_view * vec4<f32>(corners.second, 1.0)).xyz,
        (draw.to_view * vec4<f32>(corners.third, 1.0)).xyz,
        (draw.to_view * vec4<f32>(corners.fourth, 1.0)).xyz,
        corners.alpha);
}

@compute @workgroup_size(64)
fn sprites_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= range.count) {
        return;
    }
    let entry = entries[range.first + id.x];
    let draw = draws[entry.y];
    let particle = particles[entry.x];
    let age = particle.inverse_life_span * particle.age;
    var corners: Corners;
    switch draw.kind {
        case SPRITE_SQUARE: { corners = square(draw, particle, age); }
        case SPRITE_TRIANGLE: { corners = triangle(draw, particle, age); }
        case SPRITE_STREAK: { corners = seen(draw, streak(draw, particle, age)); }
        default: { corners = seen(draw, flat_sprite(draw, entry.x, particle, age)); }
    }

    var shown = 0u;
    if (draw.frames != 0u) {
        let position = f32(draw.frames - 1u) * ramp_number(draw.frame, draw.parameter, age);
        shown = u32(clamp(i32(position), 0, i32(draw.frames) - 1));
    }
    let frame = frames[draw.first_frame + shown];
    var first = frame.xw;
    var second = frame.zw;
    var third = frame.xy;
    var fourth = frame.zy;
    if (draw.kind == SPRITE_SQUARE && (draw.flags & FLAG_MOTION_BLUR) != 0u) {
        second = frame.xy;
        third = frame.zw;
    }
    if (draw.kind == SPRITE_TRIANGLE) {
        let half = (draw.flags & FLAG_HALF_FRAME) != 0u;
        let size = frame.zw - frame.xy;
        first = frame.xy + select(vec2<f32>(0.5, 0.0), vec2<f32>(0.0, 1.0), half) * size;
        second = frame.xy + select(vec2<f32>(0.0, 1.0), vec2<f32>(0.0, 0.0), half) * size;
        third = frame.zw;
        fourth = frame.zw;
    }
    let color = ramp_color(draw.color, draw.parameter, age) | (u32(i32(corners.alpha * 255.0)) << 24u);
    let vertex = draw.vertex_offset + (range.skipped + id.x) * 4u;
    write_vertex(vertex, corners.first, color, first);
    write_vertex(vertex + 1u, corners.second, color, second);
    write_vertex(vertex + 2u, corners.third, color, third);
    write_vertex(vertex + 3u, corners.fourth, color, fourth);
}
