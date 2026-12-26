
// What the scene shader reads from textures of the whole scene. A device that cannot bind that many textures at once
// uses scene_without_maps.wgsl instead.

override SKY_STEPS: f32;

// The sky around the scene, each step half as large as the one before.
@group(2) @binding(6) var sky_map: texture_cube<f32>;
@group(2) @binding(7) var sky_sampler: sampler;

// The colour of the sky that way. A rough surface sees it blurred.
fn sky_seen(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    return textureSampleLevel(sky_map, sky_sampler, direction, roughness * SKY_STEPS).rgb * sky_light[0].a;
}
