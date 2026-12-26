// Draws a map of what stands in the light of the sun.

@group(0) @binding(0) var<uniform> map_from_sun: mat4x4<f32>;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;

struct Part {
    @location(0) position: vec3<f32>,
    // The rows of its turn and place, seen from the sun and relative to the player.
    @location(1) across: vec4<f32>,
    @location(2) up: vec4<f32>,
    @location(3) away: vec4<f32>,
};

struct HoledPoint {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
};

// What is nearer to the sun than the map begins is drawn at its beginning, for it throws its shadow all the same.
fn mapped(part: Part) -> vec4<f32> {
    let point = vec4<f32>(part.position, 1.0);
    let position = map_from_sun * vec4<f32>(dot(part.across, point), dot(part.up, point), dot(part.away, point), 1.0);
    return vec4<f32>(position.xy, max(position.z, 0.0), position.w);
}

@vertex
fn solid_main(part: Part) -> @builtin(position) vec4<f32> {
    return mapped(part);
}

@vertex
fn holed_main(part: Part, @location(4) place: vec2<f32>) -> HoledPoint {
    return HoledPoint(mapped(part), place);
}

@fragment
fn holed_pixel_main(point: HoledPoint) {
    if (textureSample(picture, picture_sampler, point.place).a < 0.5) {
        discard;
    }
}
